use crate::base::{Base, Labels};
use crate::error::{refuse, Res};
use crate::game::{Game, Move};
use crate::pick::Set;
use crate::py::{first_max, or_first, round};
use crate::run::{Resources, Run};
use crate::tables::hardcore::*;
use crate::teams::{Cat, Mon};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub type Chart = (u8, &'static [u8], &'static [u8], &'static [u8]);

pub const AI_SMART: u32 = 7;

#[derive(Deserialize, Clone, Default)]
struct StratSet(Vec<u16>, Vec<u16>, Vec<u16>, i32, u16, String);

#[derive(Deserialize)]
struct Strategies {
    sets: HashMap<String, Vec<StratSet>>,
    types: Vec<Vec<u8>>,
    items: HashMap<String, u16>,
    boost: Vec<u16>,
}

pub fn effect(generation: u8, attack: u8, defend: u8) -> f64 {
    let Some((_, good, weak, none)) = CHART.iter().find(|row| row.0 == attack) else {
        return 1.0;
    };
    if defend == 17 && generation < 6 {
        return 1.0;
    }
    if none.contains(&defend) {
        return 0.0;
    }
    if good.contains(&defend) {
        return 2.0;
    }
    let old_steel = generation < 6 && matches!(attack, 7 | 16) && defend == 8;
    if weak.contains(&defend) || old_steel {
        return 0.5;
    }
    1.0
}

pub fn team_size(cat: Cat, count: usize, level: u8) -> usize {
    let want = match (cat, level) {
        (Cat::Boss, ..=9) => count,
        (Cat::Boss, 10..=21) => (count + 1).min(4),
        (Cat::Boss, 22..=35) => 5,
        (Cat::Boss, _) => 6,
        (Cat::Important, 20..) if count < 5 => (count + 1).min(6),
        _ => count,
    };
    count.max(want.min(6))
}

pub fn trainer_iv(level: u8) -> u8 {
    round(f64::from((i32::from(level) - 3) * 31) / 47.0).clamp(0, 31) as u8
}

pub fn iv_byte(iv: u8) -> u16 {
    (u16::from(iv) * 255).div_ceil(31)
}

pub fn iv_byte6(old: u8, iv: u8) -> u8 {
    (old & 31).max(iv)
}

pub fn class_dvs(old: [u8; 2], level: u8) -> [u8; 2] {
    let dv = round(f64::from(u16::from(trainer_iv(level)) * 15) / 31.0) as u8;
    let [atk, mut def, spe, spc] =
        [old[0] >> 4, old[0] & 15, old[1] >> 4, old[1] & 15].map(|x| dv.max(x));
    if def == 10 && spe == 10 && spc == 10 && atk & 2 != 0 {
        def = 11;
    }
    [atk << 4 | def, spe << 4 | spc]
}

pub fn level_caps(steps: &[&[usize]], mut level_of: impl FnMut(usize) -> Res<u8>) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    let mut last = 1;
    for step in steps {
        for id in *step {
            last = last.max(level_of(*id)?);
        }
        out.push(last);
    }
    Ok(out)
}

pub fn boss_ids(steps: &[&[usize]]) -> BTreeSet<usize> {
    steps.iter().flat_map(|step| step.iter().copied()).collect()
}

#[derive(Default)]
pub struct Forms(Option<(Vec<(u16, u8)>, usize)>);

impl Forms {
    pub fn read(entries: &[&[u8]], limit: usize) -> Self {
        let row = |b: &&[u8]| match (b.get(0x1C), b.get(0x1D), b.get(0x20)) {
            (Some(lo), Some(hi), Some(count)) => (u16::from_le_bytes([*lo, *hi]), *count),
            _ => (0, 0),
        };
        Self(Some((entries.iter().map(row).collect(), limit)))
    }

    pub fn index(&self, s: u16, form: u16) -> u16 {
        let Some((rows, limit)) = &self.0 else {
            return s;
        };
        let Some((first, count)) = rows.get(usize::from(s)).filter(|_| form != 0) else {
            return s;
        };
        let at = first.saturating_add(form).saturating_sub(1);
        if *first != 0 && form < u16::from(*count) && usize::from(at) < *limit {
            at
        } else {
            s
        }
    }
}

pub struct BrainSetup {
    pub generation: u8,
    pub tms: BTreeMap<u32, u16>,
    pub weak_moves: Vec<u16>,
    pub vanilla: bool,
}

pub struct Brain {
    generation: u8,
    tms: BTreeMap<u32, u16>,
    kids: HashMap<u16, Vec<u16>>,
    data: Strategies,
    pub ability_names: HashMap<String, String>,
    vanilla: bool,
    banned: HashSet<u16>,
    never: HashSet<u16>,
    pub forms: Forms,
    common: Option<HashMap<u8, Vec<u16>>>,
}

struct Style<'a> {
    role: &'a str,
    types: Vec<u8>,
    atk: u8,
    spa: u8,
    bulk: u16,
}

pub struct Build {
    pub item: u16,
    pub nature: u8,
    pub ability: Option<u8>,
    pub moves: [u16; 4],
}

type Scores = BTreeMap<u16, f64>;

fn factor(m: u16) -> f64 {
    let found = FACTOR.iter().find(|(id, _)| *id == m);
    found.map_or(1.0, |(_, f)| *f)
}

fn fixed_power(m: u16) -> Option<u8> {
    FIXED.iter().find(|(id, _)| *id == m).map(|(_, p)| *p)
}

fn ranked(score: &Scores, keep: impl Fn(&u16) -> bool) -> Vec<u16> {
    let mut out: Vec<(u16, f64)> = score
        .iter()
        .map(|(m, v)| (*m, *v))
        .filter(|(m, _)| keep(m))
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out.into_iter().map(|(m, _)| m).collect()
}

fn add_new(moves: &mut Vec<u16>, more: Vec<u16>) {
    let room = 4_usize.saturating_sub(moves.len());
    let fresh: Vec<u16> = more.into_iter().filter(|m| !moves.contains(m)).collect();
    moves.extend(fresh.into_iter().take(room));
}

impl Brain {
    pub fn new(
        res: &Resources,
        setup: BrainSetup,
        run_pre: &indexmap::IndexMap<u16, u16>,
    ) -> Res<Self> {
        let path = res.data.join("strat_sets.json");
        let mut all: serde_json::Map<String, serde_json::Value> =
            match serde_json::from_slice(&std::fs::read(path)?) {
                Ok(map) => map,
                Err(error) => return refuse(format!("strat_sets.json : {error}")),
            };
        let mut section = |key: &str| all.remove(key).unwrap_or_default();
        let names = section("abilities");
        let data = section(&setup.generation.to_string());
        let (Ok(data), Ok(ability_names)) =
            (serde_json::from_value(data), serde_json::from_value(names))
        else {
            return refuse("strat_sets.json illisible");
        };
        let mut kids = HashMap::<u16, Vec<u16>>::new();
        for (child, parent) in run_pre {
            kids.entry(*parent).or_default().push(*child);
        }
        let weak = (setup.generation < 4).then_some(216);
        let banned = BANNED.iter().chain(&setup.weak_moves).copied().chain(weak);
        Ok(Self {
            generation: setup.generation,
            tms: setup.tms,
            kids,
            data,
            ability_names,
            vanilla: setup.vanilla,
            banned: banned.collect(),
            never: NEVER.iter().copied().chain(weak).collect(),
            forms: Forms::default(),
            common: None,
        })
    }

    fn sets(&self, g: &impl Game, s: u16, form: u16, idx: u16) -> Res<Vec<StratSet>> {
        let known = |x: u16| self.data.types.get(usize::from(x).wrapping_sub(1));
        let Some(first) = known(s).filter(|_| self.vanilla) else {
            return Ok(Vec::new());
        };
        let set = |types: &[u8]| types.iter().copied().collect::<BTreeSet<u8>>();
        let native = set(first);
        if form == 0 && set(&g.type_list(idx)?) != native {
            return Ok(Vec::new());
        }
        let key = if form != 0 {
            format!("{s}-{form}")
        } else {
            s.to_string()
        };
        if let Some(sets) = self.data.sets.get(&key) {
            return Ok(sets.clone());
        }
        if form != 0 {
            return Ok(Vec::new());
        }
        let kids = |x: u16| self.kids.get(&x).into_iter().flatten().copied();
        let mut seen = HashSet::from([s]);
        let mut todo: std::collections::VecDeque<u16> = kids(s).collect();
        while let Some(x) = todo.pop_front() {
            if seen.insert(x) {
                if let Some(sets) = self.data.sets.get(&x.to_string()) {
                    if known(x).is_some_and(|types| native.is_subset(&set(types))) {
                        return Ok(sets.clone());
                    }
                }
                todo.extend(kids(x));
            }
        }
        Ok(Vec::new())
    }

    fn legal(
        &self,
        g: &impl Game,
        pre: &indexmap::IndexMap<u16, u16>,
        s: u16,
        idx: u16,
    ) -> Res<BTreeSet<u16>> {
        let mut pool: BTreeSet<u16> = g.learnset(idx)?.into_iter().map(|e| e.0).collect();
        let mut line = vec![s];
        while let Some(parent) = line.last().and_then(|x| pre.get(x)) {
            if line.contains(parent) || line.len() >= 4 {
                break;
            }
            line.push(*parent);
            pool.extend(g.learnset(*parent)?.into_iter().map(|e| e.0));
        }
        let bits = g.tm_bits(idx)?;
        pool.extend(
            self.tms
                .iter()
                .filter(|(b, _)| bits >> *b & 1 != 0)
                .map(|(_, m)| *m),
        );
        let last = g.limits().moves;
        pool.retain(|m| (1..=last).contains(m) && !self.banned.contains(m));
        Ok(pool)
    }

    fn prepare_common(&mut self, g: &impl Game) -> Res<()> {
        if self.common.is_some() {
            return Ok(());
        }
        let limits = g.limits();
        let mut count = HashMap::<u16, u32>::new();
        for s in 1..=limits.species {
            for m in g.learnset(s)?.into_iter().map(|e| e.0).collect::<Set>() {
                *count.entry(m).or_default() += 1;
            }
        }
        let often = count.into_iter().filter(|(_, n)| *n >= 5).map(|(m, _)| m);
        let pool: BTreeSet<u16> = often.chain(self.tms.values().copied()).collect();
        let mut out = HashMap::<u8, Vec<u16>>::new();
        for m in pool {
            if (1..=limits.moves).contains(&m) && !self.banned.contains(&m) {
                let data = g.move_data(m)?;
                if data.cat != 0 {
                    out.entry(data.kind).or_default().push(m);
                }
            }
        }
        self.common = Some(out);
        Ok(())
    }

    fn own_type_moves(&self, g: &impl Game, legal: &BTreeSet<u16>, style: &Style) -> Res<Vec<u16>> {
        let mut out = Vec::new();
        for kind in &style.types {
            let mut covered = false;
            for m in legal {
                covered |= g.move_data(*m)?.kind == *kind && damage(g, *m, style)? > 0.0;
            }
            if covered {
                continue;
            }
            let mut known = Vec::new();
            for m in self.common.iter().filter_map(|c| c.get(kind)).flatten() {
                let power = f64::from(g.move_data(*m)?.power);
                let heavy = if factor(*m) >= 2.0 { factor(*m) } else { 1.0 };
                if power * heavy <= 100.0 {
                    known.push((*m, damage(g, *m, style)?));
                }
            }
            out.extend(first_max(&known, |k| k.1).map(|i| known[i].0));
        }
        Ok(out)
    }

    fn usable(&self, last: u16, moves: &[u16]) -> Vec<u16> {
        let fine = |m: &u16| (1..=last).contains(m) && !self.never.contains(m);
        moves.iter().copied().filter(fine).collect()
    }

    pub fn build(
        &mut self,
        g: &impl Game,
        run: &mut Run,
        mon: &Mon,
        used_items: Option<&mut HashSet<u16>>,
    ) -> Res<Build> {
        let (s, form) = (mon.s, mon.form);
        let idx = self.forms.index(s, form);
        let st = g.stats(idx)?;
        let [hp, atk, def, spe, spa] = std::array::from_fn(|i| st.get(i).copied().unwrap_or(0));
        let spd = st.get(5).copied().unwrap_or(spa);
        let sets = self.sets(g, s, form, idx)?;
        let StratSet(wanted, more, set_items, nature, ability, role) = if sets.is_empty() {
            StratSet(vec![], vec![], vec![], -1, 0, String::new())
        } else {
            run.picker.rng.choice(&sets).clone()
        };
        let mut out = Build {
            item: 0,
            nature: nature.max(0) as u8,
            ability: None,
            moves: [118, 0, 0, 0],
        };
        if run.opts.is("learnsets", "metronome") {
            return Ok(out);
        }
        let bulk = [def, spd, hp].map(u16::from).iter().sum();
        let style = Style {
            role: &role,
            types: g.type_list(idx)?,
            atk,
            spa,
            bulk,
        };
        let last = g.limits().moves;
        let mut moves = self.usable(last, &wanted);
        if !wanted.is_empty() {
            add_new(&mut moves, self.usable(last, &more));
        }
        if moves.len() < 4 {
            let pool: BTreeSet<u16> = self.usable(last, &more).into_iter().collect();
            if wanted.is_empty() && !pool.is_empty() {
                let chosen = self.choose(g, &pool, &moves, &style)?;
                moves.extend(chosen);
                add_new(&mut moves, self.usable(last, &more));
            }
            if moves.len() < 4 {
                let mut legal = self.legal(g, &run.family.pre, s, idx)?;
                self.prepare_common(g)?;
                legal.extend(self.own_type_moves(g, &legal, &style)?);
                let chosen = self.choose(g, &legal, &moves, &style)?;
                moves.extend(chosen);
            }
            if moves.len() < 4 {
                add_new(&mut moves, self.fallback(g, idx)?);
            }
        }
        if nature < 0 {
            let mut kinds = [0_u16; 3];
            for m in &moves {
                if let Some(slot) = kinds.get_mut(usize::from(g.move_data(*m)?.cat)) {
                    *slot += 1;
                }
            }
            let mixed = kinds[1] > 0 && kinds[2] > 0;
            let physical = if kinds[1] == kinds[2] {
                atk > spa
            } else {
                kinds[1] > kinds[2]
            };
            out.nature = pick_nature(&role, physical, mixed, def, spd, spe);
        }
        let known = or_first(moves.clone(), || vec![33]);
        out.moves = std::array::from_fn(|i| known.get(i).copied().unwrap_or(0));
        let slots = if ability != 0 {
            g.abilities(idx)?.to_vec()
        } else {
            Vec::new()
        };
        out.ability = slots.iter().position(|a| *a == ability).map(|i| i as u8);
        if let Some(used) = used_items {
            let active = if out.ability.is_some() { ability } else { 0 };
            out.item = self.item(g, &set_items, &moves, &style, s, used, active)?;
        }
        Ok(out)
    }

    fn choose(
        &self,
        g: &impl Game,
        legal: &BTreeSet<u16>,
        have: &[u16],
        style: &Style,
    ) -> Res<Vec<u16>> {
        let mut score = Scores::new();
        for m in legal {
            let value = damage(g, *m, style)?;
            if value > 0.0 && !have.contains(m) {
                score.insert(*m, value);
            }
        }
        let room = 4_usize.saturating_sub(have.len());
        let mut calm = false;
        for m in have {
            calm |= g.move_data(*m)?.cat == 0;
        }
        let mut status = Vec::new();
        if !calm {
            status = self.status(g, legal, style.role, style, &score)?;
            status.retain(|m| !have.contains(m));
            status.truncate(room);
        }
        let mut attacks = self.attacks(g, &score, style, room - status.len(), have)?;
        if let Some(first) = status.first().copied() {
            let (phys, spec) = (PHYS_BOOST.contains(&first), SPEC_BOOST.contains(&first));
            let mut kinds = HashSet::new();
            for m in have.iter().chain(&attacks) {
                kinds.insert(g.move_data(*m)?.cat);
            }
            if phys && !spec && !kinds.contains(&1) || spec && !phys && !kinds.contains(&2) {
                status.remove(0);
                attacks = self.attacks(g, &score, style, room - status.len(), have)?;
            }
        }
        let mut out = attacks;
        out.extend(status);
        if out.len() < room {
            let mut seen = HashSet::new();
            for m in have.iter().chain(&out) {
                let data = g.move_data(*m)?;
                if data.cat != 0 {
                    seen.insert(data.kind);
                }
            }
            let top = score.values().copied().fold(0.0, f64::max);
            let mut fresh = Scores::new();
            for (m, value) in &score {
                if !seen.contains(&g.move_data(*m)?.kind) && *value >= top * 0.4 {
                    fresh.insert(*m, *value);
                }
            }
            out.extend(ranked(&fresh, |_| true).into_iter().take(1));
            if out.len() < room {
                let calm = self.status(g, legal, "Staller", style, &score)?;
                let known = |m: &u16| have.contains(m) || out.contains(m);
                let next = calm.into_iter().find(|m| !known(m));
                out.extend(next);
            }
        }
        let rest = ranked(&score, |m| !out.contains(m));
        let left = room.saturating_sub(out.len());
        out.extend(rest.into_iter().take(left));
        Ok(out)
    }

    fn fallback(&self, g: &impl Game, idx: u16) -> Res<Vec<u16>> {
        let last = g.limits().moves;
        let mut seen = Vec::new();
        for (m, _) in g.learnset(idx)? {
            if !seen.contains(&m) && (1..=last).contains(&m) {
                seen.push(m);
            }
        }
        seen.reverse();
        seen.sort_by_key(|m| self.banned.contains(m));
        Ok(seen)
    }

    fn attacks(
        &self,
        g: &impl Game,
        score: &Scores,
        style: &Style,
        count: usize,
        have: &[u16],
    ) -> Res<Vec<u16>> {
        let range = if self.generation >= 6 { 18 } else { 17 };
        let weak: Vec<f64> = (0..range)
            .map(|t| {
                let hit = style.types.iter();
                let e = hit.fold(1.0, |e, mine| e * effect(self.generation, t, *mine));
                if e > 1.0 {
                    2.2
                } else {
                    1.0
                }
            })
            .collect();
        let mut best = vec![0.0_f64; weak.len()];
        let raise = |best: &mut Vec<f64>, value: f64, kind: u8| {
            for (x, slot) in (0_u8..).zip(best) {
                *slot = slot.max(value * effect(self.generation, kind, x));
            }
        };
        let (mut out, mut kinds) = (Vec::new(), HashSet::new());
        let top = score.values().copied().fold(0.0, f64::max);
        for m in have {
            let data = g.move_data(*m)?;
            if data.cat != 0 {
                kinds.insert(data.kind);
                raise(&mut best, top, data.kind);
            }
        }
        let mut entries = Vec::new();
        for (m, value) in score {
            entries.push((*m, *value, g.move_data(*m)?.kind));
        }
        while out.len() < count {
            let (mut gain, mut pick) = (0.0, None);
            for (m, value, kind) in &entries {
                if out.contains(m) || kinds.contains(kind) {
                    continue;
                }
                let first = out.is_empty() && kinds.is_empty() && style.types.contains(kind);
                let stab = if first { 1.25 } else { 1.0 };
                let mut sum = 0.0;
                for ((d, w), known) in (0_u8..).zip(&weak).zip(&best) {
                    sum += w * (value * effect(self.generation, *kind, d) - known).max(0.0);
                }
                if stab * sum > gain {
                    gain = stab * sum;
                    pick = Some((*m, *value, *kind));
                }
            }
            let Some((m, value, kind)) = pick else {
                break;
            };
            out.push(m);
            kinds.insert(kind);
            raise(&mut best, value, kind);
        }
        Ok(out)
    }

    fn status(
        &self,
        g: &impl Game,
        legal: &BTreeSet<u16>,
        role: &str,
        style: &Style,
        score: &Scores,
    ) -> Res<Vec<u16>> {
        let patient = matches!(
            role,
            "Staller" | "Bulky Support" | "Bulky Setup" | "Fast Support"
        );
        let slots = if score.is_empty() || patient {
            2
        } else {
            usize::from(!matches!(
                role,
                "Wallbreaker" | "Fast Attacker" | "AV Pivot"
            ))
        };
        let boost = if style.atk > style.spa {
            PHYS_BOOST
        } else {
            SPEC_BOOST
        };
        let ghost = style.types.contains(&7);
        let boost: Vec<u16> = boost
            .iter()
            .copied()
            .filter(|m| !(ghost && *m == 174))
            .collect();
        let (first, second) = if style.bulk >= 260 {
            (RECOVER, CRIPPLE)
        } else {
            (CRIPPLE, RECOVER)
        };
        let groups: [&[u16]; 5] = if matches!(role, "Staller" | "Bulky Support" | "Fast Support") {
            [first, second, FIELD, SLEEP, &boost]
        } else {
            [&boost, SLEEP, first, second, FIELD]
        };
        let mut out = Vec::new();
        for group in groups {
            if out.len() >= slots {
                break;
            }
            for m in group.iter().filter(|m| legal.contains(m)) {
                if g.move_data(*m)?.cat == 0 {
                    out.push(*m);
                    break;
                }
            }
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn item(
        &self,
        g: &impl Game,
        set_items: &[u16],
        moves: &[u16],
        style: &Style,
        s: u16,
        used: &mut HashSet<u16>,
        ability: u16,
    ) -> Res<u16> {
        let named = |name: &str| self.data.items.get(name).copied().unwrap_or(0);
        let mut attack: Vec<Move> = Vec::new();
        for m in moves.iter().filter(|m| **m != 0) {
            let data = g.move_data(*m)?;
            if data.cat != 0 {
                attack.push(data);
            }
        }
        let status = attack.len() < moves.len();
        let mut cands = set_items.to_vec();
        let main = attack.first().map(|m| usize::from(m.kind));
        let booster = main
            .and_then(|t| self.data.boost.get(t))
            .copied()
            .unwrap_or(0);
        let modern = self.generation >= 4;
        if modern && attack.len() == 4 {
            cands.extend([named("life-orb"), named("expert-belt")]);
        }
        if style.bulk >= 250 {
            cands.extend([named("leftovers"), booster]);
        } else {
            cands.extend([booster, named("leftovers")]);
        }
        cands.extend([named("lum-berry"), named("sitrus-berry")]);
        let not_all = |cat: u8| attack.iter().any(|m| m.cat != cat);
        let mut ok = Vec::new();
        for i in cands {
            if i == 0 || ok.contains(&i) {
                continue;
            }
            let old_band = self.generation == 3 && i == 186 && not_all(1);
            if ATTACK_ONLY.contains(&i) && (status || attack.len() < 4 || old_band) {
                continue;
            }
            let odd = i == 220 && not_all(1)
                || i == 297 && not_all(2)
                || i == 281 && !style.types.contains(&3)
                || i == 538 && !self.kids.contains_key(&s)
                || BAD_ITEMS.contains(&i) && !ORB_ABILITIES.contains(&ability);
            if modern && odd {
                continue;
            }
            ok.push(i);
        }
        let first = ok.first().copied().unwrap_or(0);
        let pick = if first != 0 && set_items.first() == Some(&first) {
            first
        } else {
            ok.iter()
                .copied()
                .find(|i| !used.contains(i))
                .unwrap_or(first)
        };
        used.insert(pick);
        Ok(pick)
    }
}

fn damage(g: &impl Game, m: u16, style: &Style) -> Res<f64> {
    let data = g.move_data(m)?;
    let fixed = fixed_power(m);
    if data.cat == 0 && fixed.is_none() {
        return Ok(0.0);
    }
    let power = if data.power > 1 {
        data.power
    } else {
        fixed.unwrap_or(0)
    };
    let acc = if (1..=100).contains(&data.acc) {
        usize::from(data.acc)
    } else {
        100
    };
    let flat = matches!(m, 69 | 101);
    let stab = if !flat && style.types.contains(&data.kind) {
        1.5
    } else {
        1.0
    };
    let stat = if data.cat == 1 { style.atk } else { style.spa };
    let share = if flat {
        0.9
    } else {
        f64::from(stat) / f64::from(style.atk.max(style.spa).max(1))
    };
    Ok(f64::from(power) * factor(m) * stab * ACC_POWER[acc] * share)
}

fn pick_nature(role: &str, physical: bool, mixed: bool, def: u8, spd: u8, spe: u8) -> u8 {
    if matches!(role, "Staller" | "Bulky Support") {
        return match (mixed, physical, def >= spd) {
            (true, _, true) => 7,
            (true, _, false) => 22,
            (_, true, true) => 8,
            (_, false, true) => 5,
            (_, true, false) => 23,
            (_, false, false) => 20,
        };
    }
    let slow = matches!(
        role,
        "Bulky Attacker" | "Bulky Setup" | "Wallbreaker" | "AV Pivot"
    );
    match (mixed, physical, spe >= 85 && !slow) {
        (true, true, true) => 14,
        (true, true, false) => 4,
        (true, false, true) => 11,
        (true, false, false) => 19,
        (false, true, true) => 13,
        (false, true, false) => 3,
        (false, false, true) => 10,
        (false, false, false) => 15,
    }
}

pub fn tm_map(tm_count: u32, labels: Option<&Labels>, base: &Base) -> BTreeMap<u32, u16> {
    let labels = match labels {
        Some(labels) if !labels.is_empty() => labels.clone(),
        _ => base.labels_first(),
    };
    let mut out = BTreeMap::new();
    for (label, m) in &labels {
        let (Some(kind), Some(digits)) = (label.get(..2), label.get(2..)) else {
            continue;
        };
        let start = match kind {
            "CT" => 0,
            "CS" => tm_count,
            _ => continue,
        };
        if let Ok(number @ 1..) = digits.parse::<u32>() {
            out.insert(number - 1 + start, *m);
        }
    }
    out
}

pub fn theme_pool(g: &impl Game, pool: &[u16], species: &[u16]) -> Res<Vec<u16>> {
    let mut shared: Option<Vec<u8>> = None;
    for s in species {
        let types = g.type_list(*s)?;
        shared = Some(match shared {
            None => types,
            Some(old) => old.into_iter().filter(|t| types.contains(t)).collect(),
        });
    }
    let shared = shared.unwrap_or_default();
    if shared.is_empty() || species.len() < 2 {
        return Ok(pool.to_vec());
    }
    let mut same = Vec::new();
    for x in pool {
        if g.type_list(*x)?.iter().any(|t| shared.contains(t)) {
            same.push(*x);
        }
    }
    Ok(if same.len() >= 8 { same } else { pool.to_vec() })
}

pub struct Hardcore {
    pub brain: Brain,
    pub trainers: usize,
    pub mons: usize,
    pub items: usize,
    pub added: usize,
    pub skipped: usize,
    lines: Vec<String>,
}

impl Hardcore {
    pub fn new(g: &impl Game, run: &Run, generation: u8, labels: Option<&Labels>) -> Res<Self> {
        let changed = |k: &&str| run.opts.on(k);
        let setup = BrainSetup {
            generation,
            tms: tm_map(g.tm_count(), labels, run.base),
            weak_moves: g.banned_moves().to_vec(),
            vanilla: !["movePower", "moveTypes", "moveCategory"]
                .iter()
                .any(changed),
        };
        Ok(Self {
            brain: Brain::new(run.res, setup, &run.family.pre)?,
            trainers: 0,
            mons: 0,
            items: 0,
            added: 0,
            skipped: 0,
            lines: Vec::new(),
        })
    }

    pub fn grow(
        &mut self,
        g: &impl Game,
        run: &mut Run,
        cat: Cat,
        mons: &mut Vec<Mon>,
        raw_of: impl Fn(u16) -> Res<u16>,
    ) -> Res<()> {
        let top = mons.iter().map(|m| m.level).max().unwrap_or(0);
        let want = team_size(cat, mons.len(), top);
        let last = g.limits().species;
        let known = mons.iter().map(|m| m.s).filter(|s| (1..=last).contains(s));
        let species: Vec<u16> = known.collect();
        if want <= mons.len() || species.is_empty() {
            return Ok(());
        }
        let pool = theme_pool(g, &run.pool, &species)?;
        while mons.len() < want {
            let old = *run.picker.rng.choice(&species);
            let avoid: Set = mons.iter().map(|m| m.s).collect();
            let s = run.picker.staged(&pool, old, true, &avoid);
            let mon = Mon {
                s,
                raw: raw_of(s)?,
                level: top.saturating_sub(1).max(1),
                ..Default::default()
            };
            mons.insert(mons.len().saturating_sub(1), mon);
            self.added += 1;
        }
        Ok(())
    }

    pub fn equip(
        &mut self,
        g: &impl Game,
        run: &mut Run,
        cat: Cat,
        mons: &mut [Mon],
        label: &str,
    ) -> Res<()> {
        let (mut used, mut text) = (HashSet::new(), Vec::new());
        let top = mons.iter().map(|m| m.level).max().unwrap_or(0);
        let ace = if cat == Cat::Boss {
            mons.iter().rposition(|m| m.level == top)
        } else {
            None
        };
        for (i, mon) in mons.iter_mut().enumerate() {
            mon.ivs = if ace == Some(i) {
                31
            } else {
                trainer_iv(mon.level)
            };
            if !(1..=g.limits().species).contains(&mon.s) {
                mon.moves = mon.moves.or(Some([33, 0, 0, 0]));
                continue;
            }
            let built = self.brain.build(g, run, mon, Some(&mut used))?;
            mon.moves = Some(built.moves);
            mon.nature = Some(built.nature);
            mon.ability = built.ability;
            if built.item != 0 {
                mon.item = built.item;
                self.items += 1;
            }
            self.mons += 1;
            text.push(self.describe(g, run.base, mon)?);
        }
        self.trainers += 1;
        if cat == Cat::Boss && !label.is_empty() {
            self.lines.push(format!("  {label}"));
            self.lines
                .extend(text.into_iter().map(|x| format!("    {x}")));
        }
        Ok(())
    }

    fn describe(&self, g: &impl Game, base: &Base, mon: &Mon) -> Res<String> {
        let shown = |m: &u16| match base.move_name(*m) {
            Some(name) => name.to_string(),
            None => format!("#{m}"),
        };
        let moves: Vec<String> = mon.four().iter().filter(|m| **m != 0).map(shown).collect();
        let mut extra = Vec::new();
        if self.brain.generation > 2 {
            extra.push(format!("IV {}", mon.ivs));
            let nature = NATURES.get(usize::from(mon.nature.unwrap_or(0)));
            extra.extend(nature.map(|n| n.to_string()));
        }
        if let Some(slot) = mon.ability {
            let ids = g.abilities(self.brain.forms.index(mon.s, mon.form))?;
            let id = ids.get(usize::from(slot)).copied().unwrap_or(0);
            extra.extend(self.brain.ability_names.get(&id.to_string()).cloned());
        }
        extra.retain(|x| !x.is_empty());
        let mut out = format!("{} Nv{}", base.species(mon.s), mon.level);
        if mon.item != 0 {
            out += &format!(" @ {}", base.item(mon.item));
        }
        if !extra.is_empty() {
            out += &format!(" ({})", extra.join(", "));
        }
        Ok(format!("{out} : {}", moves.join(", ")))
    }

    pub fn report(&self, log: &mut Vec<String>, notes: &[String]) -> Vec<String> {
        let mut text = format!(
            "Mode Hardcore : {} dresseurs, {} Pokémon aux IV progressifs, sets de stratégie selon les types, \
             IA renforcée, {} objets tenus, {} Pokémon en plus",
            self.trainers, self.mons, self.items, self.added
        );
        if self.skipped > 0 {
            text += &format!(
                ", {} dresseurs sans attaques choisies faute de place",
                self.skipped
            );
        }
        for note in notes {
            text += &format!(" ; {note}");
        }
        log.push(text);
        if self.lines.is_empty() {
            return Vec::new();
        }
        let head = "  Équipes du mode Hardcore".to_string();
        [head]
            .into_iter()
            .chain(self.lines.iter().cloned())
            .collect()
    }
}

pub fn apply_cap(log: &mut Vec<String>, patch: impl FnOnce(&mut Vec<String>) -> bool) -> bool {
    let mut lines = Vec::new();
    let done = patch(&mut lines);
    log.extend(
        lines
            .iter()
            .map(|x| x.replace("Level cap", "Niveau maximum")),
    );
    done
}

#[cfg(test)]
mod tests;

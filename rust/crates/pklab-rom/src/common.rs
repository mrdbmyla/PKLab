use crate::base::{Base, Labels};
use crate::bytes::{only, pack16};
use crate::error::{Res, RomError};
use crate::game::{Evo, Game, Move};
use crate::opts::Opts;
use crate::pick::Set;
use crate::py::{or_first, round};
use crate::run::Run;
use crate::tables::common::*;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub fn joined(parts: &[(&str, bool)]) -> String {
    let on: Vec<&str> = parts.iter().filter(|p| p.1).map(|p| p.0).collect();
    on.join(", ")
}

pub fn when(flag: bool, text: &str) -> &str {
    if flag {
        text
    } else {
        ""
    }
}

pub fn breaking(opts: &Opts) -> Set {
    let mut out: Set = if opts.on("noGameBreaking") {
        GAME_BREAKING_MOVES.iter().copied().collect()
    } else {
        Set::new()
    };
    out.insert(STRUGGLE);
    out
}

pub fn randomize_moves(g: &mut impl Game, run: &mut Run) -> Res<()> {
    let opts = if g.has_move_category() {
        run.opts.clone()
    } else {
        run.opts.with("moveCategory", Value::Bool(false))
    };
    let keys = [
        ("movePower", "puissance"),
        ("moveTypes", "type"),
        ("moveAccuracy", "précision"),
        ("movePP", "PP"),
        ("moveCategory", "catégorie"),
    ];
    let done: Vec<&str> = keys
        .iter()
        .filter(|(k, _)| opts.on(k))
        .map(|k| k.1)
        .collect();
    if done.is_empty() {
        return Ok(());
    }
    let limits = g.limits();
    let picker = &mut run.picker;
    for m in 1..=limits.moves {
        if m == STRUGGLE || g.banned_moves().contains(&m) {
            continue;
        }
        let mut data = g.move_data(m)?;
        let attacks = data.attacks();
        if opts.on("moveTypes") {
            data.kind = picker.number(limits.types);
        }
        if opts.on("movePower") && attacks {
            data.power = picker.rng.range(4, 31) as u8 * 5;
        }
        if opts.on("moveCategory") && attacks {
            data.cat = picker.one(&[1, 2])?;
        }
        if opts.on("moveAccuracy") && (1..=100).contains(&data.acc) && data.power != 1 {
            data.acc = picker.one(&[100, 100, 100, 95, 90, 90, 85, 80, 75, 70, 60, 50])?;
        }
        if opts.on("movePP") && data.pp != 0 {
            data.pp = picker.rng.range(1, 9) as u8 * 5;
        }
        g.set_move(m, data)?;
    }
    run.note(format!("Attaques : {} aléatoires", done.join(", ")));
    Ok(())
}

fn banned_abilities(opts: &Opts, more: &[u16]) -> HashSet<u16> {
    let always = ALWAYS_BANNED_ABILITIES.iter().chain(more);
    let mut banned: HashSet<u16> = always.copied().collect();
    if opts.on("banWonderGuard") {
        banned.insert(WONDER_GUARD);
    }
    for (key, group) in [
        ("banTrapping", TRAPPING_ABILITIES),
        ("banNegative", NEGATIVE_ABILITIES),
        ("banUseless", USELESS_ABILITIES),
    ] {
        if opts.on(key) {
            banned.extend(group);
        }
    }
    banned
}

fn draw_types(run: &mut Run, count: u8, parent: Option<(u8, u8)>) -> Res<(u8, u8)> {
    let picker = &mut run.picker;
    let (first, mut second) = match parent {
        Some((a, b)) => {
            let change = picker.rng.random() < 0.25;
            (a, if change { picker.number(count) } else { b })
        }
        None => {
            let first = picker.number(count);
            let two = picker.rng.random() < 0.5;
            (first, if two { picker.number(count) } else { first })
        }
    };
    if run.opts.on("dualTypes") && first == second {
        let others: Vec<u8> = (0..count).filter(|t| *t != first).collect();
        second = picker.one(&others)?;
    }
    Ok((first, second))
}

fn draw_abilities(run: &mut Run, pool: &[u16]) -> Res<[u16; 3]> {
    let without =
        |skip: &[u16]| -> Vec<u16> { pool.iter().copied().filter(|a| !skip.contains(a)).collect() };
    let picker = &mut run.picker;
    let first = picker.one(pool)?;
    let two = run.opts.on("twoAbilities") || picker.rng.random() < 0.6;
    let second = if two {
        picker.one(&without(&[first]))?
    } else {
        0
    };
    Ok([first, second, picker.one(&without(&[first, second]))?])
}

fn spread(run: &mut Run, total: i64, weights: &[f64]) -> Vec<u8> {
    let sum: f64 = weights.iter().fold(0.0, |a, b| a + b);
    let mut values: Vec<i64> = weights
        .iter()
        .map(|w| round(total as f64 * w / sum).clamp(10, 255))
        .collect();
    let rest = total - values.iter().sum::<i64>();
    let at = run.picker.rng.index(6);
    values[at] += rest;
    values.iter().map(|v| (*v).clamp(1, 255) as u8).collect()
}

fn fragile_stats(run: &mut Run, old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    if run.opts.is("stats", "shuffle") {
        let mut rest = old[1..].to_vec();
        run.picker.rng.shuffle(&mut rest);
        rest.insert(0, 1);
        return Some(rest);
    }
    if new[0] == 1 {
        return None;
    }
    let extra = usize::from(new[0]) - 1;
    let mut out = vec![1];
    for (i, v) in new[1..].iter().enumerate() {
        let more = extra / 5 + usize::from(i < extra % 5);
        out.push((usize::from(*v) + more).min(255) as u8);
    }
    Some(out)
}

pub fn randomize_personal(g: &mut impl Game, run: &mut Run) -> Res<()> {
    let limits = g.limits();
    let opts = run.opts.clone();
    let banned = banned_abilities(&opts, g.banned_abilities());
    let ability_pool: Vec<u16> = (1..=limits.abilities)
        .filter(|a| !banned.contains(a))
        .collect();
    let curve = EXP_CURVES
        .iter()
        .find(|(name, _)| opts.is("expCurve", name));
    let (mut new_types, mut new_abilities) = (HashMap::new(), HashMap::new());
    let (mut orders, mut weights) = (HashMap::new(), HashMap::<u16, Vec<f64>>::new());
    let n_tm = g.tm_count();
    let tm_mask = (1_u128 << n_tm) - 1;
    let hm_mask = ((1_u128 << g.hm_count()) - 1) << n_tm;
    let held = if opts.on("wildHeldItems") {
        Some(g.held_item_pool()?)
    } else {
        None
    };
    for s in run.family.order.clone() {
        let parent = run.family.pre.get(&s).copied();
        if opts.active("types") {
            let from = parent
                .and_then(|p| new_types.get(&p).copied())
                .filter(|_| opts.is("types", "random"));
            let types = draw_types(run, limits.types, from)?;
            new_types.insert(s, types);
            g.set_types(s, types)?;
        }
        if opts.active("abilities") {
            let from = parent
                .and_then(|p| new_abilities.get(&p).copied())
                .filter(|_| opts.is("abilities", "random"));
            let set = match from {
                Some(set) => set,
                None => draw_abilities(run, &ability_pool)?,
            };
            new_abilities.insert(s, set);
            g.set_abilities(s, set)?;
        }
        if opts.active("stats") {
            let old = g.stats(s)?;
            if opts.is("stats", "shuffle") {
                let order: Vec<usize> = match parent.and_then(|p| orders.get(&p).cloned()) {
                    Some(order) => order,
                    None => run.picker.rng.sample(&[0, 1, 2, 3, 4, 5], 6),
                };
                let new: Vec<u8> = order.iter().map(|i| old[*i]).collect();
                orders.insert(s, order);
                g.set_stats(s, &new)?;
            } else {
                let from = parent
                    .and_then(|p| weights.get(&p).cloned())
                    .filter(|_| opts.is("stats", "random"));
                let share = from.unwrap_or_else(|| {
                    (0..6)
                        .map(|_| run.picker.rng.random() + 0.2)
                        .collect::<Vec<f64>>()
                });
                let total = old.iter().copied().map(i64::from).sum();
                let new = spread(run, total, &share);
                weights.insert(s, share);
                g.set_stats(s, &new)?;
            }
            if old[0] == 1 {
                let now = g.stats(s)?;
                if let Some(new) = fragile_stats(run, &old, &now) {
                    g.set_stats(s, &new)?;
                }
            }
        }
        if opts.active("tms") && !opts.is("tms", "type") {
            let bits = g.tm_bits(s)?;
            let tms = if opts.is("tms", "all") {
                tm_mask
            } else {
                let count = (bits & tm_mask).count_ones() as usize;
                let all: Vec<u32> = (0..n_tm).collect();
                let picked = run.picker.rng.sample(&all, count);
                picked.iter().fold(0, |acc, i| acc | 1 << i)
            };
            g.set_tm_bits(s, tms | bits & hm_mask)?;
        }
        if let Some((_, value)) = curve {
            g.set_growth(s, *value)?;
        }
        if opts.on("minCatchRate") {
            g.raise_catch_rate(s, opts.int("minCatchRate").min(255) as u8)?;
        }
        if let Some(held) = &held {
            let mut items = [0; 3];
            for item in &mut items[..2] {
                if run.picker.rng.random() < 0.3 {
                    *item = run.picker.one(held)?;
                }
            }
            g.set_held_items(s, items)?;
        }
    }
    personal_notes(run, usize::from(limits.abilities), banned.len());
    Ok(())
}

fn personal_notes(run: &mut Run, abilities: usize, banned: usize) {
    let opts = run.opts.clone();
    if opts.active("types") {
        let how = if opts.is("types", "random") {
            "évolutions cohérentes"
        } else {
            "chaque espèce à part"
        };
        let two = when(opts.on("dualTypes"), ", toujours deux types");
        run.note(format!("Types : aléatoires ({how}){two}"));
    }
    if opts.active("abilities") {
        let left = abilities as i64 - banned as i64;
        let two = when(opts.on("twoAbilities"), ", toujours deux talents");
        run.note(format!(
            "Talents : aléatoires (évolutions cohérentes), {left} talents possibles{two}"
        ));
    }
    if opts.active("tms") && !opts.is("tms", "type") {
        let how = if opts.is("tms", "all") {
            "toutes les CT"
        } else {
            "aléatoire (même nombre)"
        };
        run.note(format!("Compatibilité CT : {how}"));
    }
    if opts.active("stats") {
        let how = match opts.text("stats").as_str() {
            "shuffle" => "mélangées",
            "random" => "aléatoires (même total, même répartition dans la famille)",
            _ => "aléatoires (même total, chacun la sienne)",
        };
        run.note(format!("Stats de base : {how}, Munja garde 1 PV"));
    }
    if EXP_CURVES.iter().any(|(name, _)| opts.is("expCurve", name)) {
        run.note(format!(
            "Courbe d'expérience : la même pour tous ({})",
            opts.text("expCurve")
        ));
    }
    if opts.on("minCatchRate") {
        run.note(format!(
            "Taux de capture minimum : {}",
            opts.int("minCatchRate")
        ));
    }
    if opts.on("wildHeldItems") {
        run.note("Objets tenus par les Pokémon sauvages : aléatoires (objets utiles en combat)");
    }
}

pub type EvoChange = (u16, u16, u16);

struct EvoGraph {
    kids: Vec<HashSet<u16>>,
    parents: Vec<HashSet<u16>>,
}

fn height(links: &[HashSet<u16>], x: u16, path: &mut Vec<u16>) -> u32 {
    let mut best = 0;
    for next in &links[usize::from(x)] {
        if !path.contains(next) {
            path.push(x);
            best = best.max(1 + height(links, *next, path));
            path.pop();
        }
    }
    best
}

impl EvoGraph {
    fn read(g: &impl Game, last: u16) -> Res<Self> {
        let size = usize::from(last) + 1;
        let mut graph = Self {
            kids: vec![HashSet::new(); size],
            parents: vec![HashSet::new(); size],
        };
        for s in 1..=last {
            for t in g.next_stages(s)? {
                graph.kids[usize::from(s)].insert(t);
                graph.parents[usize::from(t)].insert(s);
            }
        }
        Ok(graph)
    }

    fn below(&self, x: u16) -> u32 {
        height(&self.kids, x, &mut Vec::new())
    }

    fn above(&self, x: u16) -> u32 {
        height(&self.parents, x, &mut Vec::new())
    }

    fn reaching(&self, target: u16) -> HashSet<u16> {
        let (mut seen, mut todo) = (HashSet::from([target]), vec![target]);
        while let Some(x) = todo.pop() {
            for p in &self.parents[usize::from(x)] {
                if seen.insert(*p) {
                    todo.push(*p);
                }
            }
        }
        seen
    }

    fn replace(&mut self, s: u16, old: u16, new: u16) {
        self.kids[usize::from(s)].remove(&old);
        self.parents[usize::from(old)].remove(&s);
        self.kids[usize::from(s)].insert(new);
        self.parents[usize::from(new)].insert(s);
    }
}

pub fn randomize_evolutions(
    g: &mut impl Game,
    run: &mut Run,
    generation: Option<u8>,
) -> Res<Vec<EvoChange>> {
    let last = g.limits().species;
    let mut changes = Vec::new();
    if run.opts.is("evolutions", "everyLevel") {
        for s in 1..=last {
            let others: Vec<u16> = run.pool.iter().copied().filter(|x| *x != s).collect();
            let target = run.picker.one(&others)?;
            g.clear_evolutions(s)?;
            let (method, param) = (4, 1);
            g.set_evo(
                s,
                0,
                Evo {
                    method,
                    param,
                    target,
                },
            )?;
            changes.push((s, 0, target));
        }
        run.note("Évolutions : à chaque niveau, vers une espèce au hasard");
        return Ok(changes);
    }
    if run.opts.is("evolutions", "random") {
        changes = random_evolutions(g, run, last)?;
    }
    let opts = run.opts.clone();
    simplify_evolutions(g, &opts, last, generation, &mut run.log)?;
    Ok(changes)
}

fn random_evolutions(g: &mut impl Game, run: &mut Run, last: u16) -> Res<Vec<EvoChange>> {
    let similar = run.opts.on("evoSimilar");
    let same_type = run.opts.on("evoSameType");
    let types = (0..=last)
        .map(|s| if s == 0 { Ok(vec![]) } else { g.type_list(s) })
        .collect::<Res<Vec<_>>>()?;
    let mut graph = EvoGraph::read(g, last)?;
    let mut depth: Vec<u32> = (0..=last).map(|x| graph.below(x)).collect();
    let mut changes = Vec::new();
    for s in 1..=last {
        for (slot, evo) in g.evolutions(s)?.into_iter().enumerate() {
            let target = evo.target;
            if evo.method == 0 || !(1..=last).contains(&target) {
                continue;
            }
            let up = graph.above(s);
            let before = graph.reaching(s);
            let kids = &graph.kids[usize::from(s)];
            let fits = |x: &u16| {
                *x != s && *x != target && !kids.contains(x) && up + 1 + depth[usize::from(*x)] <= 2
            };
            let ok: Vec<u16> = run
                .pool
                .iter()
                .copied()
                .filter(|x| fits(x) && !before.contains(x))
                .collect();
            let floor = run.picker.bst.get(&s).copied().unwrap_or(0) as f64 * 0.95;
            let strong = |x: &u16| run.picker.bst.get(x).copied().unwrap_or(0) as f64 >= floor;
            let mut cands: Vec<u16> = ok
                .iter()
                .copied()
                .filter(|x| !similar || strong(x))
                .collect();
            if same_type {
                let mine = &types[usize::from(s)];
                let shares = |x: &u16| types[usize::from(*x)].iter().any(|t| mine.contains(t));
                let same = cands.iter().copied().filter(shares).collect();
                cands = or_first(same, || cands);
            }
            let cands = or_first(or_first(cands, || ok), || run.pool.clone());
            let new = run.picker.plain(&cands, target, similar, &Set::new());
            g.set_evo_target(s, slot, new)?;
            graph.replace(s, target, new);
            for x in graph.reaching(s) {
                depth[usize::from(x)] = graph.below(x);
            }
            changes.push((s, target, new));
        }
    }
    let count = changes.len();
    let strong = when(similar, "au moins aussi fortes, ");
    let shared = when(same_type, ", partageant un type");
    run.note(format!(
        "Évolutions : {count} évolutions vers des espèces aléatoires ({strong}3 stades maximum{shared})"
    ));
    Ok(changes)
}

pub fn simplify_evolutions(
    g: &mut impl Game,
    opts: &Opts,
    last: u16,
    generation: Option<u8>,
    log: &mut Vec<String>,
) -> Res<()> {
    let impossible = opts.on("evoImpossible");
    let mut fixed = 0;
    for s in 1..=last {
        let entries = g.evolutions(s)?;
        let mut free = (0..entries.len()).filter(|i| entries[*i].method == 0);
        for (slot, evo) in entries.iter().enumerate() {
            let mut new = *evo;
            if impossible && matches!(evo.method, 5 | 7) {
                (new.method, new.param) = (4, 37);
            } else if impossible && evo.method == 6 {
                (new.method, new.param) = match (generation, s, evo.param) {
                    (Some(2), 79, _) => (8, 24),
                    (Some(3), 79, _) => (8, 97),
                    (Some(3), 366, 192) => (8, 97),
                    (Some(3), 366, 193) => (8, 94),
                    (Some(2 | 3), ..) => (4, 37),
                    _ => {
                        if let Some(other) = free.next() {
                            g.set_evo(s, other, Evo { method: 20, ..*evo })?;
                        }
                        (19, evo.param)
                    }
                };
            }
            if opts.on("evoNoTime") {
                new.method = match new.method {
                    2 | 3 => 1,
                    32 | 33 => 4,
                    19 | 20 if !(impossible && evo.method == 6) => 8,
                    same => same,
                };
            }
            let by_level = matches!(new.method, 4 | 9..=15 | 23 | 24 | 32 | 33);
            if opts.on("evoEasier") && by_level && new.param > 40 {
                new.param = 40;
            }
            if new != *evo {
                g.set_evo(s, slot, new)?;
                fixed += 1;
            }
        }
    }
    if fixed > 0 {
        let what = joined(&[
            (
                "échanges remplacés (gain de niveau, objet tenu ou pierre)",
                impossible,
            ),
            ("sans condition d'heure", opts.on("evoNoTime")),
            ("niveaux plafonnés à 40", opts.on("evoEasier")),
        ]);
        log.push(format!(
            "Évolutions plus simples : {fixed} méthodes changées ({what})"
        ));
    }
    Ok(())
}

pub fn randomize_learnsets(g: &mut impl Game, run: &mut Run) -> Res<()> {
    let limits = g.limits();
    let opts = run.opts.clone();
    if opts.is("learnsets", "metronome") {
        for s in 1..=limits.species {
            let only: Vec<_> = g
                .learnset(s)?
                .into_iter()
                .map(|e| (METRONOME, e.1))
                .collect();
            g.set_learnset(s, &only)?;
        }
        run.note("Attaques par niveau : mode Métronome seulement");
        return Ok(());
    }
    let banned = breaking(&opts);
    let mut moves: HashMap<u16, Move> = HashMap::new();
    let mut all = Vec::new();
    for m in 1..=limits.moves {
        if !banned.contains(&m) && !g.banned_moves().contains(&m) {
            moves.insert(m, g.move_data(m)?);
            all.push(m);
        }
    }
    let damaging: Vec<u16> = all.iter().copied().filter(|m| moves[m].attacks()).collect();
    let good: Vec<u16> = damaging
        .iter()
        .copied()
        .filter(|m| moves[m].power >= 70 && moves[m].acc >= 85)
        .collect();
    let percent = opts.good_percent();
    let same = opts.is("learnsets", "type");
    for s in 1..=limits.species {
        let mut entries = g.learnset(s)?;
        if entries.is_empty() {
            continue;
        }
        if opts.active("learnsets") {
            let types = g.type_list(s)?;
            let typed = |list: &[u16]| -> Vec<u16> {
                let mine = |m: &u16| types.contains(&moves[m].kind);
                or_first(list.iter().copied().filter(mine).collect(), || {
                    list.to_vec()
                })
            };
            let mut used = Set::new();
            for (i, entry) in entries.iter_mut().enumerate() {
                let picker = &mut run.picker;
                let source = if i == 0 {
                    if same {
                        typed(&damaging)
                    } else {
                        damaging.clone()
                    }
                } else if picker.percent(percent) {
                    if same && picker.rng.random() < 0.5 {
                        typed(&good)
                    } else {
                        good.clone()
                    }
                } else if same && picker.rng.random() < 0.5 {
                    typed(&all)
                } else {
                    all.clone()
                };
                let fresh = source.iter().copied().filter(|m| !used.contains(m));
                let cands = or_first(fresh.collect(), || source.clone());
                entry.0 = picker.one(&cands)?;
                used.insert(entry.0);
            }
        }
        if opts.on("reorderDamaging") {
            let places: Vec<usize> = (0..entries.len())
                .filter(|i| damaging.contains(&entries[*i].0))
                .collect();
            let mut ordered: Vec<u16> = places.iter().map(|i| entries[*i].0).collect();
            ordered.sort_by_key(|m| moves[m].power);
            for (i, m) in places.into_iter().zip(ordered) {
                entries[i].0 = m;
            }
        }
        g.set_learnset(s, &entries)?;
    }
    if opts.active("learnsets") {
        let types = when(same, " (types du Pokémon privilégiés)");
        let strong = if percent != 0 {
            format!(", {percent} % d'attaques offensives fortes")
        } else {
            String::new()
        };
        let safe = when(
            opts.on("noGameBreaking"),
            ", sans attaques qui cassent le jeu",
        );
        run.note(format!(
            "Attaques par niveau : aléatoires{types}, 1re attaque toujours offensive{strong}{safe}"
        ));
    }
    if opts.on("reorderDamaging") {
        run.note("Attaques offensives rangées de la plus faible à la plus forte");
    }
    Ok(())
}

fn known_moves(g: &impl Game, species: u16, level: u8) -> Res<Vec<u16>> {
    let mut known = Vec::new();
    for (m, lv) in g.learnset(species)? {
        if lv <= u16::from(level) && !known.contains(&m) {
            known.push(m);
        }
    }
    Ok(known)
}

fn four(moves: &[u16]) -> [u16; 4] {
    std::array::from_fn(|i| moves.get(i).copied().unwrap_or(0))
}

pub fn moves_at_level(g: &impl Game, species: u16, level: u8) -> Res<[u16; 4]> {
    let known = known_moves(g, species, level)?;
    Ok(four(&known[known.len().saturating_sub(4)..]))
}

pub fn best_moves(g: &impl Game, species: u16, level: u8) -> Res<[u16; 4]> {
    let known = known_moves(g, species, level)?;
    let types = g.type_list(species)?;
    let mut attacks = Vec::new();
    let mut status = None;
    for m in known {
        let data = g.move_data(m)?;
        if data.attacks() {
            let bonus = if types.contains(&data.kind) { 1.5 } else { 1.0 };
            let score = f64::from(data.power) * bonus * data.accuracy() / 100.0;
            attacks.push((m, data.kind, score));
        } else if data.cat == 0 {
            status = Some(m);
        }
    }
    attacks.sort_by(|a, b| b.2.total_cmp(&a.2));
    let (mut out, mut seen) = (Vec::new(), Vec::new());
    for (m, kind, _) in &attacks {
        if !seen.contains(kind) && out.len() < 3 {
            out.push(*m);
            seen.push(*kind);
        }
    }
    out.extend(status);
    for (m, ..) in &attacks {
        if out.len() >= 4 {
            break;
        }
        if !out.contains(m) {
            out.push(*m);
        }
    }
    if out.is_empty() {
        return moves_at_level(g, species, level);
    }
    Ok(four(&out))
}

pub fn tm_compat_after(g: &mut impl Game, run: &mut Run, labels: Option<&Labels>) -> Res<()> {
    let opts = run.opts.clone();
    let typed = opts.is("tms", "type");
    if !typed && !opts.on("fullHM") && !opts.on("tmSanity") {
        return Ok(());
    }
    let labels = match labels {
        Some(labels) if !labels.is_empty() => labels.clone(),
        _ => run.base.labels_first(),
    };
    if labels.is_empty() {
        run.note("Compatibilité CT : NON modifiée (liste des CT inconnue)");
        return Ok(());
    }
    let limits = g.limits();
    let n_tm = g.tm_count();
    let tms: Vec<(u32, u16)> = labels
        .iter()
        .filter_map(|(label, m)| {
            let bit: u32 = label.strip_prefix("CT")?.parse().ok()?;
            Some((bit.checked_sub(1)?, *m))
        })
        .filter(|(bit, _)| *bit < n_tm)
        .collect();
    let mut kinds = HashMap::new();
    let mut by_move = HashMap::new();
    for (bit, m) in &tms {
        by_move.entry(*m).or_insert(*bit);
        if (1..=limits.moves).contains(m) {
            kinds.insert(*m, g.move_data(*m)?.kind);
        }
    }
    let slots: Vec<u32> = tms.iter().map(|t| t.0).collect();
    let tm_mask = (1_u128 << n_tm) - 1;
    let hm_mask = ((1_u128 << g.hm_count()) - 1) << n_tm;
    for s in 1..=limits.species {
        let mut bits = g.tm_bits(s)?;
        if typed {
            let types = g.type_list(s)?;
            let weight = |m: &u16| {
                let mine = kinds.get(m).is_some_and(|k| types.contains(k));
                if mine {
                    4.0
                } else {
                    1.0
                }
            };
            let weights = tms.iter().map(|t| weight(&t.1)).collect();
            let count = (bits & tm_mask).count_ones();
            bits = bits & hm_mask | run.picker.weighted_subset(&slots, weights, count);
        }
        if opts.on("fullHM") {
            bits |= hm_mask;
        }
        if opts.on("tmSanity") {
            for (m, _) in g.learnset(s)? {
                if let Some(bit) = by_move.get(&m) {
                    bits |= 1 << bit;
                }
            }
        }
        g.set_tm_bits(s, bits)?;
    }
    let what = joined(&[
        (
            "aléatoire, types du Pokémon privilégiés (même nombre)",
            typed,
        ),
        ("toutes les CS pour tous", opts.on("fullHM")),
        (
            "les attaques apprises par niveau qui sont des CT sont compatibles",
            opts.on("tmSanity"),
        ),
    ]);
    run.note(format!("Compatibilité CT : {what}"));
    Ok(())
}

pub fn tutors_wanted(opts: &Opts) -> bool {
    opts.active("tutorMoves") || opts.active("tutorCompat") || opts.on("tutorSanity")
}

pub fn tutor_bits(
    g: &impl Game,
    run: &mut Run,
    s: u16,
    old: u128,
    moves: &[u16],
    kinds: &HashMap<u16, u8>,
) -> Res<u128> {
    let full = (1_u128 << moves.len()) - 1;
    let mut bits = old;
    if run.opts.is("tutorCompat", "all") {
        bits = full;
    } else if run.opts.is("tutorCompat", "random") || run.opts.is("tutorCompat", "type") {
        let typed = run.opts.is("tutorCompat", "type");
        let types = g.type_list(s)?;
        let weight = |m: &u16| {
            if typed && kinds.get(m).is_some_and(|k| types.contains(k)) {
                4.0
            } else {
                1.0
            }
        };
        let weights = moves.iter().map(weight).collect();
        let slots: Vec<u32> = (0..moves.len() as u32).collect();
        let count = (bits & full).count_ones();
        bits = run.picker.weighted_subset(&slots, weights, count);
    }
    Ok(bits)
}

pub fn move_kinds(g: &impl Game, moves: &[u16]) -> Res<HashMap<u16, u8>> {
    moves
        .iter()
        .map(|m| Ok((*m, g.move_data(*m)?.kind)))
        .collect()
}

pub fn tutor_note(run: &mut Run, count: usize) {
    let compat = match run.opts.text("tutorCompat").as_str() {
        "random" => "compatibilité aléatoire (même nombre)",
        "type" => "compatibilité aléatoire, types du Pokémon privilégiés",
        "all" => "tous compatibles",
        _ => "",
    };
    let what = joined(&[
        (
            "attaques aléatoires (les dialogues citent encore les anciennes)",
            run.opts.is("tutorMoves", "random"),
        ),
        (compat, run.opts.active("tutorCompat")),
        (
            "attaques apprises par niveau compatibles",
            run.opts.on("tutorSanity"),
        ),
    ]);
    run.note(format!("Tuteurs ({count}) : {what}"));
}

pub fn starter_map(old: &[u16], chosen: &[u16]) -> Vec<(u16, u16)> {
    old.iter().copied().zip(chosen.iter().copied()).collect()
}

pub fn mapped(map: &[(u16, u16)], old: u16) -> Option<u16> {
    map.iter().find(|(o, _)| *o == old).map(|(_, n)| *n)
}

pub fn tm_table(code: &[u8], base: &Base) -> Res<Option<usize>> {
    let labels = base.labels_last();
    let first = (1..=5).map(|i| labels.get(&format!("CT0{i}")).copied());
    let first = first.collect::<Option<Vec<u16>>>();
    let first = first.ok_or_else(|| RomError::Missing("CT01".into()))?;
    Ok(only(code, &pack16(&first)))
}

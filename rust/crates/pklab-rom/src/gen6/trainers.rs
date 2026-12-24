use super::rom::Rom6;
use crate::bytes::{clip, pack16, put, put32, put_words, u16_at, u32_at, u8_at, words_at};
use crate::ctr::code::Record;
use crate::ctr::garc::Changes;
use crate::ctr::teams::{
    category, extras, extras_note, has_any, rival_lines, starter_species, theme_text, touched,
    trainer_level,
};
use crate::error::{Res, RomError};
use crate::hardcore::{apply_cap, boss_ids, iv_byte6, level_caps, Hardcore, AI_SMART};
use crate::pick::Set;
use crate::py::first_max;
use crate::run::Run;
use crate::tables::ctr::BOSS_WORDS6;
use crate::teams::{extras_wanted, mon_text, trainers_note, Cat, DrawnMon, Mon, TeamDraw};
use crate::{level_cap_ctr, nature_ctr};

const NO_LIMIT: usize = 1 << 30;

fn mon_size(format: u8) -> usize {
    8 + item_size(format) + if format & 1 != 0 { 8 } else { 0 }
}

fn item_size(format: u8) -> usize {
    if format & 2 != 0 {
        2
    } else {
        0
    }
}

fn team<'a>(g: &'a Rom6, teams: &'a Changes, i: usize) -> &'a [u8] {
    teams
        .get(&i)
        .map_or_else(|| g.tr_poke.get(i), Vec::as_slice)
}

fn known(g: &Rom6, i: usize, more: usize) -> Option<&[u8]> {
    let data = g.tr_data.get(i);
    let need = g.p.tr_count.max(g.p.tr_class).max(more);
    (data.len() > need && i < g.tr_poke.len()).then_some(data)
}

pub fn randomize_trainers(
    g: &Rom6,
    run: &mut Run,
    starters: Option<&[(u16, u16)]>,
) -> Res<(Changes, Vec<String>)> {
    let opts = run.opts.clone();
    if !touched(&opts, starters) {
        return Ok(Default::default());
    }
    let line = rival_lines(&g.d, &opts, starters)?;
    let mut order = Vec::new();
    for i in 1..g.tr_data.len() {
        if let Some(data) = known(g, i, 0) {
            let name = g.class_of(data);
            let important = has_any(name, BOSS_WORDS6) || name == "Maître";
            let count = usize::from(u8_at(data, g.p.tr_count)?);
            order.push((i, data[0], count, name, important));
        }
    }
    if opts.on("e4Unique") {
        order.sort_by_key(|x| !x.4);
    }
    let mut draw = TeamDraw::open(&g.d, run.pool.clone())?;
    let (mut teams, mut lines) = (Changes::new(), Vec::new());
    let (mut count, mut rivals) = (0, 0);
    for (i, format, size, name, important) in order {
        let mut blob = g.tr_poke.get(i).to_vec();
        if size * mon_size(format) > blob.len() {
            continue;
        }
        let (source, theme) = draw.source(run, 18, important);
        let (mut shown, mut used, mut rival) = (Vec::new(), Set::new(), false);
        for at in (0..size).map(|k| k * mon_size(format)) {
            let old = u16_at(&blob, at + 4)?;
            let level = trainer_level(&opts, u8_at(&blob, at + 2)?);
            let follow = line.get(&old).copied().filter(|_| name == "Dresseur");
            rival |= follow.is_some();
            let mon = DrawnMon {
                old,
                level,
                follow,
                settled: false,
            };
            let new = draw.species(&g.d, run, &source, &used, mon)?;
            draw.record(new, important, &mut used);
            put_words(&mut blob, at + 2, &[u16::from(level), new])?;
            if new != old {
                put_words(&mut blob, at + 6, &[0])?;
            }
            let fresh = new != old || opts.on("betterMovesets") || opts.on("trainerLevels");
            if format & 1 != 0 && fresh {
                let moves = g.d.moves_at(new, level)?;
                put_words(&mut blob, at + 8 + item_size(format), &moves)?;
            }
            shown.push(mon_text(run, old, new, level));
        }
        teams.insert(i, blob);
        count += 1;
        rivals += usize::from(rival);
        if important || rival {
            let name = if name.is_empty() { "Dresseur" } else { name };
            let (theme, shown) = (theme_text(theme), shown.join(", "));
            lines.push(format!("  {name} n°{i}{theme} : {shown}"));
        }
    }
    let tail = if line.is_empty() {
        String::new()
    } else {
        format!(", lignée des starters suivie par les rivaux ({rivals} équipes)")
    };
    run.note(trainers_note(&opts, &format!("{count} équipes"), &tail));
    Ok((teams, lines))
}

fn read_team(blob: &[u8], format: u8, count: usize) -> Res<(Vec<Mon>, Vec<u8>)> {
    let size = mon_size(format);
    let mut out = Vec::new();
    for at in (0..count).map(|k| k * size) {
        let mut mon = Mon {
            iv: u16::from(u8_at(blob, at)?),
            flags: u8_at(blob, at + 1)?,
            level: u8_at(blob, at + 2)?,
            extra: u16::from(u8_at(blob, at + 3)?),
            s: u16_at(blob, at + 4)?,
            form: u16_at(blob, at + 6)?,
            ..Default::default()
        };
        if format & 2 != 0 {
            mon.item = u16_at(blob, at + 8)?;
        }
        if format & 1 != 0 {
            let moves = words_at(blob, at + 8 + item_size(format), 4)?;
            mon.moves = moves.try_into().ok();
        }
        out.push(mon);
    }
    Ok((out, clip(blob, count * size, blob.len()).to_vec()))
}

struct Plan {
    id: usize,
    cat: Cat,
    first: u8,
    format: u8,
    mons: Vec<Mon>,
    base: Vec<Mon>,
    tail: Vec<u8>,
    added: usize,
    items: usize,
    double: bool,
}

impl Plan {
    fn blob(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for mon in &self.mons {
            out.extend([mon.iv as u8, mon.flags, mon.level, mon.extra as u8]);
            out.extend(pack16(&[mon.s, mon.form]));
            if self.format & 2 != 0 {
                out.extend(mon.item.to_le_bytes());
            }
            if self.format & 1 != 0 {
                out.extend(pack16(&mon.four()));
            }
        }
        out.extend(&self.tail);
        out
    }

    fn usual_moves(&self, g: &Rom6, mons: &[Mon]) -> Res<bool> {
        for mon in mons {
            if mon.moves != Some(g.d.moves_at(mon.s, mon.level)?) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn harden(g: &Rom6, run: &mut Run, hc: &mut Hardcore, plan: &mut Plan, label: &str) -> Res<()> {
    hc.grow(&g.d, run, plan.cat, &mut plan.mons, Ok)?;
    hc.equip(&g.d, run, plan.cat, &mut plan.mons, label)?;
    plan.format |= 3;
    for mon in &mut plan.mons {
        let iv = iv_byte6(mon.iv as u8, mon.ivs);
        let mut head = [iv, mon.flags, mon.level, mon.extra as u8];
        nature_ctr::write6(&mut head, mon.nature, mon.ability)?;
        mon.iv = u16::from(head[0]);
        mon.flags = head[1];
        mon.extra = u16::from(head[3]);
    }
    Ok(())
}

fn enlarge(g: &Rom6, run: &mut Run, plan: &mut Plan, extra: i64) -> Res<()> {
    for _ in 0..extra.min(6 - plan.mons.len() as i64).max(0) {
        let Some(top) = first_max(&plan.mons, |m| m.level) else {
            break;
        };
        let model = plan.mons[top].clone();
        let used: Set = plan.mons.iter().map(|m| m.s).collect();
        let old = if run.picker.bst.contains_key(&model.s) {
            model.s
        } else {
            run.picker.one(&run.pool)?
        };
        let s = run.picker.plain(&run.pool, old, true, &used);
        let moves = if plan.first & 1 != 0 {
            Some(g.d.moves_at(s, model.level)?)
        } else {
            None
        };
        plan.mons.push(Mon {
            s,
            level: model.level,
            iv: model.iv,
            extra: model.extra,
            moves,
            ..Default::default()
        });
        plan.added += 1;
    }
    Ok(())
}

fn aligned(blob: &[u8]) -> usize {
    blob.len().next_multiple_of(4)
}

fn shrink(
    g: &Rom6,
    run: &mut Run,
    plans: &mut [Plan],
    teams: &mut Changes,
    room: usize,
) -> Res<usize> {
    let mut size = g.tr_poke.build(teams)?.len();
    let mut replace = |plan: &Plan, size: &mut usize| {
        let new = plan.blob();
        let old = teams.get(&plan.id).map_or(0, |x| aligned(x));
        *size = *size + aligned(&new) - old;
        teams.insert(plan.id, new);
    };
    let mut order: Vec<usize> = (0..plans.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(plans[*i].mons.len()));
    for i in order {
        if size <= room {
            break;
        }
        let plan = &mut plans[i];
        if plan.format & 1 != 0 && plan.usual_moves(g, &plan.mons)? {
            plan.format &= !1;
            replace(plan, &mut size);
        }
    }
    let mut order: Vec<(usize, f64, usize)> = Vec::new();
    for (i, plan) in plans.iter().enumerate() {
        order.push((plan.cat as usize, run.picker.rng.random(), i));
    }
    order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut skipped = 0;
    for (_, _, i) in order {
        if size <= room {
            break;
        }
        let plan = &mut plans[i];
        if plan.added == 0 && plan.items == 0 {
            continue;
        }
        plan.mons = plan.base.clone();
        (plan.added, plan.items) = (0, 0);
        plan.format = plan.first;
        if plan.first & 1 != 0 && plan.usual_moves(g, &plan.base)? {
            plan.format &= !1;
        }
        plan.double &= plan.base.len() >= 2;
        replace(plan, &mut size);
        skipped += 1;
    }
    Ok(skipped)
}

pub fn randomize_extras(
    g: &Rom6,
    run: &mut Run,
    teams: &mut Changes,
    room: usize,
    mut hc: Option<&mut Hardcore>,
) -> Res<Changes> {
    let opts = run.opts.clone();
    let doubles = opts.on("doubleBattles");
    let wanted = extras_wanted(&opts) || doubles;
    if !wanted && hc.is_none() {
        return Ok(Changes::new());
    }
    let starters = starter_species(&g.d, g.p.starters)?;
    let leaders = boss_ids(g.d.shared.steps);
    let (mut trainers, mut plans, mut extras) = (Changes::new(), Vec::new(), extras());
    for i in 1..g.tr_data.len().min(g.tr_poke.len()) {
        let Some(data) = known(g, i, g.p.battle_type) else {
            continue;
        };
        let (format, count) = (data[0], usize::from(u8_at(data, g.p.tr_count)?));
        let need = count * mon_size(format);
        if count == 0 || need > team(g, teams, i).len() || need > g.tr_poke.get(i).len() {
            continue;
        }
        let name = g.class_of(data);
        let first = read_team(g.tr_poke.get(i), format, count)?.0;
        let first: Vec<u16> = first.iter().map(|m| m.s).collect();
        let cat = if hc.is_some() && leaders.contains(&i) {
            Cat::Boss
        } else {
            category(name, &first, &starters)
        };
        let (mons, tail) = read_team(team(g, teams, i), format, count)?;
        let double = doubles && u8_at(data, g.p.battle_type)? == 0;
        let mut plan = Plan {
            id: i,
            cat,
            first: format,
            format,
            base: mons.clone(),
            mons,
            tail,
            added: 0,
            items: 0,
            double,
        };
        let mut extra = opts.int(&cat.key("extra"));
        if double && count as i64 + extra < 2 {
            extra = 2 - count as i64;
        }
        enlarge(g, run, &mut plan, extra)?;
        if opts.on(&cat.key("items")) {
            plan.format |= 2;
            extras.items = 0;
            extras.give_items(run, &mut plan.mons, opts.on("itemsConsumable"))?;
            plan.items = extras.items;
        }
        let mut data = data.to_vec();
        if let Some(hc) = hc.as_deref_mut() {
            harden(g, run, hc, &mut plan, &format!("{name} n°{i}"))?;
            let at = g.p.tr_count + 9;
            if let Ok(flags) = u32_at(&data, at) {
                put32(&mut data, at, flags | AI_SMART)?;
            }
        }
        plan.double &= plan.mons.len() >= 2;
        trainers.insert(i, data);
        plans.push(plan);
    }
    for plan in &plans {
        teams.insert(plan.id, plan.blob());
    }
    let room = if hc.is_some() { NO_LIMIT } else { room };
    let skipped = shrink(g, run, &mut plans, teams, room)?;
    let mut pairs = 0;
    (extras.added, extras.items) = (0, 0);
    for plan in &plans {
        let data = trainers.get_mut(&plan.id).ok_or(RomError::Truncated)?;
        put(data, 0, &[plan.format])?;
        put(data, g.p.tr_count, &[plan.mons.len() as u8])?;
        if plan.double {
            put(data, g.p.battle_type, &[1])?;
            pairs += 1;
        }
        extras.added += plan.added;
        extras.items += plan.items;
    }
    if wanted {
        extras_note(run, &extras, pairs, skipped);
    }
    Ok(trainers)
}

pub fn level_cap(
    g: &Rom6,
    code: &[u8],
    run: &mut Run,
    teams: &Changes,
    trainers: &Changes,
) -> Res<Vec<Record>> {
    let caps = level_caps(g.d.shared.steps, |i| {
        let data = trainers
            .get(&i)
            .map_or_else(|| g.tr_data.get(i), Vec::as_slice);
        let count = usize::from(u8_at(data, g.p.tr_count)?);
        let mons = read_team(team(g, teams, i), data[0], count)?.0;
        Ok(mons.iter().map(|m| m.level).max().unwrap_or(0))
    })?;
    let mut out = Vec::new();
    apply_cap(&mut run.log, |log| {
        out = level_cap_ctr::patch(code, g.d.family, &caps, log);
        !out.is_empty()
    });
    Ok(out)
}

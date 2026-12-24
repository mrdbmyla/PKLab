use super::rom::Rom7;
use crate::bytes::{clip, put, put16, put32, put_words, u16_at, u32_at, u8_at, words_at};
use crate::ctr::code::Record;
use crate::ctr::garc::Changes;
use crate::ctr::teams::{
    category, extras, extras_note, has_any, rival_lines, starter_species, theme_text, touched,
    trainer_level,
};
use crate::error::{Res, RomError};
use crate::hardcore::{apply_cap, boss_ids, level_caps, Hardcore};
use crate::pick::Set;
use crate::py::first_max;
use crate::run::Run;
use crate::tables::ctr::{BOSS_WORDS7, STARTERS7};
use crate::teams::{extras_wanted, mon_text, trainers_note, Cat, DrawnMon, Mon, TeamDraw};
use crate::{level_cap_ctr, nature_ctr};
use std::collections::BTreeMap;

const SIZE: usize = 0x20;
const LEVEL: usize = 0xE;
const SPECIES: usize = 0x10;
const ITEM: usize = 0x14;
const MOVES: usize = 0x18;

pub type Counts = BTreeMap<usize, u8>;

fn known(g: &Rom7, i: usize) -> Option<(&[u8], usize)> {
    let data = g.tr_data.get(i);
    let count = usize::from(*data.get(3)?);
    (count * SIZE <= g.teams.get(i)?.len()).then_some((data, count))
}

pub fn randomize_trainers(
    g: &Rom7,
    run: &mut Run,
    starters: Option<&[(u16, u16)]>,
) -> Res<(Changes, Vec<String>)> {
    let opts = run.opts.clone();
    if !touched(&opts, starters) {
        return Ok(Default::default());
    }
    let line = rival_lines(&g.d, &opts, starters)?;
    let mut order = Vec::new();
    for i in 1..g.tr_data.len().min(g.teams.len()) {
        if let Some((data, count)) = known(g, i) {
            let name = g.class_of(data);
            order.push((i, count, name, has_any(name, BOSS_WORDS7)));
        }
    }
    if opts.on("e4Unique") {
        order.sort_by_key(|x| !x.3);
    }
    let mut draw = TeamDraw::open(&g.d, run.pool.clone())?;
    let (mut teams, mut lines) = (Changes::new(), Vec::new());
    let (mut count, mut rivals) = (0, 0);
    for (i, size, name, important) in order {
        let mut blob = g.teams[i].clone();
        let (source, theme) = draw.source(run, 18, important);
        let (mut shown, mut used, mut rival) = (Vec::new(), Set::new(), false);
        for at in (0..size).map(|k| k * SIZE) {
            let old = u16_at(&blob, at + SPECIES)?;
            let level = trainer_level(&opts, u8_at(&blob, at + LEVEL)?);
            let follow = line.get(&old).copied();
            let follow = follow.filter(|_| name.starts_with("Dresseur"));
            rival |= follow.is_some();
            let mon = DrawnMon {
                old,
                level,
                follow,
                settled: false,
            };
            let new = draw.species(&g.d, run, &source, &used, mon)?;
            draw.record(new, important, &mut used);
            put_words(&mut blob, at + LEVEL, &[u16::from(level), new])?;
            if new != old {
                put16(&mut blob, at + SPECIES + 2, 0)?;
            }
            let had = words_at(&blob, at + MOVES, 4)?.iter().any(|m| *m != 0);
            let better = opts.on("betterMovesets");
            if better || had && (new != old || opts.on("trainerLevels")) {
                put_words(&mut blob, at + MOVES, &g.d.moves_at(new, level)?)?;
            }
            shown.push(mon_text(run, old, new, level));
        }
        if blob != g.teams[i] {
            teams.insert(i, blob);
        }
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
    let note = trainers_note(&opts, &format!("{count} équipes"), &tail);
    run.note(note.replace(
        "Champions / Conseil 4 / Maître :",
        "Capitaines / Doyens / Conseil 4 :",
    ));
    Ok((teams, lines))
}

fn enlarge(g: &Rom7, run: &mut Run, blob: &mut Vec<u8>, count: usize, extra: i64) -> Res<usize> {
    let extra = extra.clamp(0, (6 - count as i64).max(0)) as usize;
    if extra == 0 {
        return Ok(0);
    }
    let word = |blob: &[u8], k: usize, at: usize| u16_at(blob, k * SIZE + at);
    let mut levels = Vec::new();
    let mut used = Set::new();
    for k in 0..count {
        levels.push(word(blob, k, LEVEL)?);
        used.insert(word(blob, k, SPECIES)?);
    }
    let top = first_max(&levels, |x| *x).ok_or(RomError::Truncated)?;
    let model = clip(blob, top * SIZE, (top + 1) * SIZE).to_vec();
    let (level, first) = (u8_at(&model, LEVEL)?, u16_at(&model, SPECIES)?);
    for _ in 0..extra {
        let old = if run.picker.bst.contains_key(&first) {
            first
        } else {
            run.picker.one(&run.pool)?
        };
        let s = run.picker.plain(&run.pool, old, true, &used);
        used.insert(s);
        let mut mon = model.clone();
        put_words(&mut mon, SPECIES, &[s, 0, 0])?;
        put_words(&mut mon, MOVES, &g.d.moves_at(s, level)?)?;
        blob.extend(mon);
    }
    Ok(extra)
}

fn harden(
    g: &Rom7,
    run: &mut Run,
    hc: &mut Hardcore,
    cat: Cat,
    blob: &[u8],
    label: &str,
) -> Res<Vec<u8>> {
    let (mut mons, mut rows) = (Vec::new(), Vec::new());
    for (k, row) in blob.as_chunks::<SIZE>().0.iter().enumerate() {
        mons.push(Mon {
            raw: k as u16,
            level: u8_at(row, LEVEL)?,
            s: u16_at(row, SPECIES)?,
            form: u16_at(row, SPECIES + 2)?,
            item: u16_at(row, ITEM)?,
            moves: words_at(row, MOVES, 4)?.try_into().ok(),
            ..Default::default()
        });
        rows.push(row.to_vec());
    }
    let ace = first_max(&mons, |m| m.level).ok_or(RomError::Truncated)?;
    let mut fresh = rows[ace].clone();
    fresh[0] = 0;
    fresh[8..12].fill(0);
    let extra = rows.len() as u16;
    rows.push(fresh);
    hc.grow(&g.d, run, cat, &mut mons, |_| Ok(extra))?;
    hc.equip(&g.d, run, cat, &mut mons, label)?;
    let mut out = Vec::new();
    for mon in &mons {
        let mut row = rows[usize::from(mon.raw)].clone();
        let mut head = [row[0], row[1]];
        nature_ctr::write7(&mut head, mon.nature, mon.ability)?;
        put(&mut row, 0, &head)?;
        let old = u32_at(&row, 8)?;
        let mut ivs = old & !0x3FFF_FFFF;
        for k in 0..6 {
            ivs |= (old >> (5 * k) & 31).max(u32::from(mon.ivs)) << (5 * k);
        }
        put32(&mut row, 8, ivs)?;
        let words = [u16::from(mon.level), mon.s, mon.form, mon.item];
        put_words(&mut row, LEVEL, &words)?;
        put_words(&mut row, MOVES, &mon.four())?;
        out.extend(row);
    }
    Ok(out)
}

pub fn randomize_extras(
    g: &Rom7,
    run: &mut Run,
    teams: &mut Changes,
    mut hc: Option<&mut Hardcore>,
) -> Res<Counts> {
    let mut counts = Counts::new();
    let opts = run.opts.clone();
    let wanted = extras_wanted(&opts) || opts.on("doubleBattles");
    if !wanted && hc.is_none() {
        return Ok(counts);
    }
    let starters = starter_species(&g.d, STARTERS7)?;
    let leaders = boss_ids(g.d.shared.steps);
    let mut extras = extras();
    for i in 1..g.tr_data.len().min(g.teams.len()) {
        let Some((data, count)) = known(g, i).filter(|k| k.1 > 0) else {
            continue;
        };
        let (name, old) = (g.class_of(data), &g.teams[i]);
        let team = (0..count).map(|k| u16_at(old, k * SIZE + SPECIES));
        let team = team.collect::<Res<Vec<u16>>>()?;
        let cat = if hc.is_some() && leaders.contains(&i) {
            Cat::Boss
        } else {
            category(name, &team, &starters)
        };
        let now = teams.get(&i).unwrap_or(old);
        let mut blob = clip(now, 0, count * SIZE).to_vec();
        let tail = clip(now, count * SIZE, now.len()).to_vec();
        extras.added += enlarge(g, run, &mut blob, count, opts.int(&cat.key("extra")))?;
        if opts.on(&cat.key("items")) {
            let mut mons = Vec::new();
            for row in blob.as_chunks::<SIZE>().0 {
                let level = u8_at(row, LEVEL)?;
                mons.push(Mon {
                    level,
                    ..Default::default()
                });
            }
            extras.give_items(run, &mut mons, opts.on("itemsConsumable"))?;
            for (k, mon) in mons.iter().enumerate().filter(|(_, m)| m.item != 0) {
                put16(&mut blob, k * SIZE + ITEM, mon.item)?;
            }
        }
        if let Some(hc) = hc.as_deref_mut() {
            blob = harden(g, run, hc, cat, &blob, &format!("{name} n°{i}"))?;
        }
        let size = blob.len() / SIZE;
        blob.extend(tail);
        if blob != *old {
            teams.insert(i, blob);
        }
        if size != count {
            counts.insert(i, size as u8);
        }
    }
    if wanted {
        extras_note(run, &extras, 0, 0);
    }
    Ok(counts)
}

pub fn level_cap(
    g: &Rom7,
    code: &[u8],
    run: &mut Run,
    teams: &Changes,
    counts: &Counts,
) -> Res<Vec<Record>> {
    let caps = level_caps(g.d.shared.steps, |i| {
        let first = g.teams.get(i).ok_or(RomError::Truncated)?;
        let blob = teams.get(&i).unwrap_or(first);
        let count = match counts.get(&i) {
            Some(count) => *count,
            None => u8_at(g.tr_data.get(i), 3)?,
        };
        let levels = (0..usize::from(count)).map(|k| u8_at(blob, k * SIZE + LEVEL));
        let levels = levels.collect::<Res<Vec<u8>>>()?;
        Ok(levels.into_iter().max().unwrap_or(0))
    })?;
    let mut out = Vec::new();
    apply_cap(&mut run.log, |log| {
        out = level_cap_ctr::patch(code, g.d.family, &caps, log);
        !out.is_empty()
    });
    Ok(out)
}

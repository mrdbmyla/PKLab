use super::rom::Rom4;
use crate::bytes::{put16, put32, put8, u16_at, u32_at, u8_at};
use crate::error::Res;
use crate::game::Game;
use crate::nds::narc::spans;
use crate::py::scaled_level;
use crate::run::Run;
use crate::wild::{change_lines, theme_for, wild_note, wild_wanted, WildDraw};
use std::collections::{HashMap, HashSet};

struct Slot {
    table: usize,
    at: usize,
    levels: Vec<usize>,
    water: bool,
}

fn sinnoh_slots(table: usize, start: usize) -> Vec<Slot> {
    let slot = |at: usize, levels: Vec<usize>, water: bool| Slot {
        table,
        at: start + at,
        levels: levels.into_iter().map(|l| start + l).collect(),
        water,
    };
    let mut out: Vec<Slot> = (0..12)
        .map(|i| slot(8 + 8 * i, vec![4 + 8 * i], false))
        .collect();
    out.extend((100..180).step_by(4).map(|at| slot(at, vec![], false)));
    for base in [204, 292, 336, 380] {
        for at in (0..5).map(|i| base + 4 + 8 * i) {
            out.push(slot(at + 4, vec![at, at + 1], true));
        }
    }
    out
}

fn johto_slots(table: usize, start: usize) -> Vec<Slot> {
    let slot = |at: usize, levels: Vec<usize>, water: bool| Slot {
        table,
        at: start + at,
        levels: levels.into_iter().map(|l| start + l).collect(),
        water,
    };
    let mut out = Vec::new();
    for base in [20, 44, 68] {
        out.extend((0..12).map(|i| slot(base + 2 * i, vec![8 + i], false)));
    }
    out.extend((0..4).map(|i| slot(92 + 2 * i, vec![], false)));
    for (base, count, water) in [
        (100, 5, true),
        (120, 2, false),
        (128, 5, true),
        (148, 5, true),
        (168, 5, true),
    ] {
        for at in (0..count).map(|i| base + 4 * i) {
            out.push(slot(at + 2, vec![at, at + 1], water));
        }
    }
    out.extend((0..4).map(|i| slot(188 + 2 * i, vec![], i > 0)));
    out
}

fn slots(g: &Rom4) -> Res<Vec<Slot>> {
    let mut out = Vec::new();
    for (table, (start, end)) in spans(&g.rom, g.p.enc)?.into_iter().enumerate() {
        let size = end.saturating_sub(start);
        if g.is_johto() && size >= 196 {
            out.extend(johto_slots(table, start));
        } else if !g.is_johto() && size >= 424 {
            out.extend(sinnoh_slots(table, start));
        }
    }
    Ok(out)
}

fn scale_levels(g: &mut Rom4, slot: &Slot, percent: i64) -> Res<()> {
    for at in &slot.levels {
        if g.is_johto() || slot.water {
            let level = i64::from(u8_at(&g.rom, *at)?);
            put8(&mut g.rom, *at, scaled_level(level, percent))?;
        } else {
            let level = i64::from(u32_at(&g.rom, *at)? as i32);
            put32(&mut g.rom, *at, u32::from(scaled_level(level, percent)))?;
        }
    }
    Ok(())
}

pub fn randomize_wild(g: &mut Rom4, run: &mut Run) -> Res<Vec<String>> {
    if !wild_wanted(run) {
        return Ok(Vec::new());
    }
    let limits = g.limits();
    let percent = run.opts.int("wildLevels");
    let mut draw = WildDraw::<usize>::new(g, run)?;
    let (mut themes, mut done) = (HashMap::new(), HashSet::new());
    for mut slot in slots(g)? {
        let old = if g.is_johto() {
            u32::from(u16_at(&g.rom, slot.at)? & 0x3FF)
        } else {
            u32_at(&g.rom, slot.at)?
        };
        if !(1..=u32::from(limits.species)).contains(&old) {
            continue;
        }
        let old = old as u16;
        let theme = theme_for(run, limits.types, &mut themes, &slot.table);
        let new = draw.pick(run, &slot.table, old, slot.water, theme);
        if run.opts.active("wild") {
            if g.is_johto() {
                put16(&mut g.rom, slot.at, new)?;
            } else {
                put32(&mut g.rom, slot.at, u32::from(new))?;
            }
        }
        if percent != 0 {
            slot.levels.retain(|at| done.insert(*at));
            scale_levels(g, &slot, percent)?;
        }
        draw.record(&slot.table, old, new);
    }
    let places = format!("{} emplacements", draw.count);
    run.note(wild_note(run, &places, ", Eau en surf/pêche", ""));
    let mut lines = Vec::new();
    for (table, changes) in &draw.changes {
        lines.push(format!("  Table {table}"));
        lines.extend(change_lines(run, changes));
    }
    Ok(lines)
}

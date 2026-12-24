use super::rom::Rom3;
use super::scan::encounter_slots;
use crate::bytes::{put8, u8_at};
use crate::error::Res;
use crate::game::Game;
use crate::py::scaled_level;
use crate::run::Run;
use crate::wild::{change_lines, theme_for, wild_note, wild_wanted, WildDraw};
use std::collections::{HashMap, HashSet};

pub fn randomize_wild(g: &mut Rom3, run: &mut Run) -> Res<Vec<String>> {
    if !wild_wanted(run) {
        return Ok(Vec::new());
    }
    let types = g.limits().types;
    let percent = run.opts.int("wildLevels");
    let mut draw = WildDraw::<usize>::new(g, run)?;
    let (mut themes, mut done) = (HashMap::new(), HashSet::new());
    for slot in encounter_slots(&g.rom, &g.dex) {
        let old = g.species_at(slot.species)?;
        if old == 0 {
            continue;
        }
        let theme = theme_for(run, types, &mut themes, &slot.table);
        let new = draw.pick(run, &slot.table, old, slot.water, theme);
        if run.opts.active("wild") {
            g.put_species(slot.species, new)?;
        }
        if percent != 0 {
            for at in slot.levels {
                if done.insert(at) {
                    let level = i64::from(u8_at(&g.rom, at)?);
                    put8(&mut g.rom, at, scaled_level(level, percent))?;
                }
            }
            let [low, high] = slot.levels;
            let top = u8_at(&g.rom, high)?;
            if u8_at(&g.rom, low)? > top {
                put8(&mut g.rom, low, top)?;
            }
        }
        draw.record(&slot.table, old, new);
    }
    let places = format!("{} emplacements", draw.count);
    run.note(wild_note(run, &places, ", Eau en surf/pêche", ""));
    let mut lines = Vec::new();
    for (table, changes) in &draw.changes {
        lines.push(format!("  Zone {table}"));
        lines.extend(change_lines(run, changes));
    }
    Ok(lines)
}

use super::maps::{entries, zone_names, Zone, GRASS, WATER};
use super::rom::Rom2;
use crate::bytes::{put8, u8_at};
use crate::error::Res;
use crate::game::Game;
use crate::py::round;
use crate::run::Run;
use crate::wild::{change_lines, theme_for, wild_note, wild_wanted, WildDraw};
use std::collections::HashMap;

pub fn scaled(level: u8, percent: i64) -> u8 {
    round(f64::from(level) * (1.0 + percent as f64 / 100.0)).clamp(2, 100) as u8
}

fn sites(rom: &[u8]) -> Res<Vec<(Zone, usize, bool)>> {
    let mut out = Vec::new();
    for (size, head, count, water) in [(GRASS, 5, 21, false), (WATER, 3, 3, true)] {
        for at in entries(rom, size) {
            let zone = (u8_at(rom, at)?, u8_at(rom, at + 1)?);
            out.extend((0..count).map(|j| (zone, at + head + 2 * j, water)));
        }
    }
    Ok(out)
}

pub fn randomize_wild(g: &mut Rom2, run: &mut Run) -> Res<Vec<String>> {
    if !wild_wanted(run) {
        return Ok(Vec::new());
    }
    let types = g.limits().types;
    let percent = run.opts.int("wildLevels");
    let source = g.rom.clone();
    let sites = sites(&source)?;
    let names = zone_names(&g.rom)?;
    let mut draw = WildDraw::<Zone>::new(g, run)?;
    let mut themes = HashMap::new();
    for (zone, at, water) in sites {
        let old = u16::from(u8_at(&g.rom, at + 1)?);
        let theme = theme_for(run, types, &mut themes, &zone);
        let new = draw.pick(run, &zone, old, water, theme);
        put8(&mut g.rom, at + 1, new as u8)?;
        if percent != 0 {
            let level = scaled(u8_at(&source, at)?, percent);
            put8(&mut g.rom, at, level)?;
        }
        draw.record(&zone, old, new);
    }
    let places = format!("{} emplacements (herbes et surf)", draw.count);
    let note = wild_note(run, &places, ", Eau en surf", "");
    run.note(format!("{note} ; pêche, arbres et rochers inchangés"));
    let mut lines = Vec::new();
    for (zone, changes) in &draw.changes {
        let changes = change_lines(run, changes);
        if !changes.is_empty() {
            let name = names.get(zone).filter(|n| !n.is_empty()).cloned();
            let name = name.unwrap_or_else(|| format!("Zone {}-{}", zone.0, zone.1));
            lines.push(format!("  {name}"));
            lines.extend(changes);
        }
    }
    Ok(lines)
}

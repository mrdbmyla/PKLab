use super::rom::Rom5;
use crate::bytes::{put16, u16_at, u8_at};
use crate::error::Res;
use crate::game::Game;
use crate::nds::narc::{spans, Narc};
use crate::nds::text::names5;
use crate::py::scaled_level;
use crate::run::Run;
use crate::tables::gen5::{SEASON_SIZE, SLOT_GROUPS};
use crate::wild::{change_lines, wild_note, wild_wanted, WildDraw};
use std::collections::HashMap;

type Places = HashMap<usize, Vec<String>>;

fn places(g: &Rom5) -> Res<Places> {
    let zones = Narc::open(&g.rom, g.p.zones)?;
    let text = Narc::open(&g.rom, g.p.text)?;
    let names = names5(text.member(g.p.names_bank)?)?;
    let mut out = Places::new();
    for (z, zone) in zones.member(0)?.as_chunks::<48>().0.iter().enumerate() {
        let table = usize::from(u16_at(zone, 20)? & 0x1FFF);
        if table == 0x1FFF {
            continue;
        }
        let name = match names.get(usize::from(zone[26])) {
            Some(name) => name.clone(),
            None => format!("zone {z}"),
        };
        let known = out.entry(table).or_default();
        if !known.contains(&name) {
            known.push(name);
        }
    }
    Ok(out)
}

pub fn randomize_wild(g: &mut Rom5, run: &mut Run) -> Res<Vec<String>> {
    if !wild_wanted(run) {
        return Ok(Vec::new());
    }
    let places = places(g).unwrap_or_default();
    let limits = g.limits();
    let levels = run.opts.int("wildLevels");
    let mut draw = WildDraw::<usize>::new(g, run)?;
    for (table, (start, end)) in spans(&g.rom, g.p.enc)?.into_iter().enumerate() {
        let size = end.saturating_sub(start);
        if size % SEASON_SIZE != 0 {
            continue;
        }
        let themed = run.opts.on("wildTheme");
        let theme = themed.then(|| run.picker.number(limits.types));
        for season in (start..end).step_by(SEASON_SIZE) {
            for (first, count, water) in SLOT_GROUPS {
                for at in (0..*count).map(|i| season + first + 4 * i) {
                    let old = u16_at(&g.rom, at)? & 0x7FF;
                    if old == 0 || u8_at(&g.rom, at + 2)? == 0 || old > limits.species {
                        continue;
                    }
                    let new = draw.pick(run, &table, old, *water, theme);
                    if run.opts.active("wild") {
                        put16(&mut g.rom, at, new)?;
                    }
                    if levels != 0 {
                        for level in crate::bytes::part_mut(&mut g.rom, at + 2, 2)? {
                            *level = scaled_level(i64::from(*level), levels);
                        }
                    }
                    draw.record(&table, old, new);
                }
            }
        }
    }
    let extra = if run.opts.on("catchEmAll") {
        let seen = draw.seen.len();
        format!(", attrapez-les tous ({seen} espèces différentes)")
    } else {
        String::new()
    };
    let slots = format!("{} emplacements", draw.count);
    run.note(wild_note(run, &slots, ", Eau en surf/pêche", &extra));
    let mut lines = Vec::new();
    for (table, changes) in &draw.changes {
        let shown = places.get(table).map(|p| p.join(", "));
        let shown = shown.filter(|p| !p.is_empty());
        let shown = shown.unwrap_or_else(|| "lieu inconnu".into());
        lines.push(format!("  Table {table} ({shown})"));
        lines.extend(change_lines(run, changes));
    }
    Ok(lines)
}

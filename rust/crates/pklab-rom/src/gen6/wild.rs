use super::rom::{Rom6, LAST};
use crate::bytes::{off_at, put, u16_at, u8_at};
use crate::ctr::garc::Changes;
use crate::ctr::{lz11, teams::scaled};
use crate::error::Res;
use crate::run::Run;
use crate::wild::{change_lines, theme_for, wild_note, wild_wanted, WildDraw};
use std::collections::{BTreeMap, HashMap};

struct Site {
    zone: usize,
    at: usize,
    water: bool,
}

type Zones = BTreeMap<usize, Vec<u8>>;

fn sites(g: &Rom6) -> Res<(Zones, Vec<Site>)> {
    let (mut zones, mut out) = (BTreeMap::new(), Vec::new());
    for zone in 0..g.zone_names.len() {
        let data = lz11::unpack(g.zones.get(zone))?;
        if !data.starts_with(b"ZO") || u16_at(&data, 2)? < 4 {
            continue;
        }
        let (start, end) = (off_at(&data, 16)?, off_at(&data, 20)?);
        if end.saturating_sub(start) < g.p.zone_start + 4 {
            continue;
        }
        let mut at = start + g.p.zone_start;
        for (count, water) in g.p.slots {
            for _ in 0..*count {
                if at + 4 > end {
                    break;
                }
                if u16_at(&data, at)? & 0x7FF != 0 && u8_at(&data, at + 2)? != 0 {
                    out.push(Site {
                        zone,
                        at,
                        water: *water,
                    });
                }
                at += 4;
            }
        }
        zones.insert(zone, data);
    }
    Ok((zones, out))
}

pub fn randomize_wild(g: &Rom6, run: &mut Run) -> Res<(Changes, Vec<String>)> {
    if !wild_wanted(run) {
        return Ok(Default::default());
    }
    let (mut zones, sites) = sites(g)?;
    let before = zones.clone();
    let mut draw = WildDraw::<usize>::new(&g.d, run)?;
    let mut themes = HashMap::new();
    let percent = run.opts.int("wildLevels");
    for Site { zone, at, water } in &sites {
        let Some(data) = zones.get_mut(zone) else {
            continue;
        };
        let mut word = u16_at(data, *at)?;
        let (mut low, mut high) = (u8_at(data, at + 2)?, u8_at(data, at + 3)?);
        let old = word & 0x7FF;
        let mut new = old;
        if run.opts.active("wild") && (1..=LAST).contains(&old) {
            let theme = theme_for(run, 18, &mut themes, zone);
            new = draw.pick(run, zone, old, *water, theme);
            if new != old {
                word = new;
            }
        }
        if percent != 0 {
            low = scaled(low, percent, 2);
            high = scaled(high, percent, i64::from(low));
        }
        let [a, b] = word.to_le_bytes();
        put(data, *at, &[a, b, low, high])?;
        draw.record(zone, old, new);
    }
    let changed = zones.iter().filter(|(zone, data)| before[zone] != **data);
    let changes = changed.map(|(zone, data)| (*zone, lz11::pack(data)));
    let places = format!(
        "{} emplacements (herbes, fleurs, surf, pêche, Éclate-Roc, hordes)",
        sites.len()
    );
    run.note(wild_note(run, &places, ", Eau en surf et pêche", ""));
    let mut lines = Vec::new();
    for (zone, pairs) in &draw.changes {
        let changed = change_lines(run, pairs);
        if !changed.is_empty() {
            let name = g.zone_names.get(*zone).filter(|n| !n.is_empty());
            let name = name.map_or("Zone", String::as_str);
            lines.push(format!("  {name} ({zone})"));
            lines.extend(changed);
        }
    }
    Ok((changes.collect(), lines))
}

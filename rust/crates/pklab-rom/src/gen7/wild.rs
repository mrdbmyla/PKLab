use super::rom::{tables, Rom7, Table, AREA_FIRST, AREA_STEP};
use crate::bytes::{put, put16, put32, u16_at, u32_at, u8_at};
use crate::ctr::garc::Changes;
use crate::ctr::items::{event_sites, ground_note, item_lines, no_ground, Ground};
use crate::ctr::{lz11, teams::scaled, Cart};
use crate::error::{refuse, Res};
use crate::run::Run;
use crate::wild::{change_lines, theme_for, wild_note, wild_wanted, WildDraw};
use std::collections::{BTreeMap, BTreeSet, HashMap};

type Pairs = BTreeSet<(u16, u16)>;

fn one_per_species(data: &mut [u8], old: &[u8], tables: &[Table], last: u16) -> Res<Pairs> {
    let (mut chosen, mut pairs) = (HashMap::new(), Pairs::new());
    for table in tables {
        for at in table.spots() {
            let species = (u32_at(old, at)? & 0x7FF) as u16;
            if !(1..=last).contains(&species) {
                continue;
            }
            let word = u32_at(data, at)?;
            let key = (species, table.water);
            let new = *chosen.entry(key).or_insert((word & 0x7FF) as u16);
            put32(data, at, word & !0xFFFF | u32::from(new))?;
            pairs.insert((species, new));
        }
    }
    Ok(pairs)
}

fn draw_area(
    data: &mut [u8],
    area: usize,
    tables: &[Table],
    last: u16,
    draw: &mut WildDraw<usize>,
    themes: &mut HashMap<usize, u8>,
    run: &mut Run,
) -> Res<()> {
    let percent = run.opts.int("wildLevels");
    for table in tables {
        if percent != 0 {
            let (low, high) = (u8_at(data, table.at)?, u8_at(data, table.at + 1)?);
            let new_low = if low > 0 { scaled(low, percent, 2) } else { 0 };
            let new_high = if high > 0 {
                scaled(high, percent, i64::from(new_low))
            } else {
                0
            };
            put(data, table.at, &[new_low, new_high])?;
        }
        if !run.opts.active("wild") {
            continue;
        }
        for at in table.spots() {
            let word = u32_at(data, at)?;
            let old = (word & 0x7FF) as u16;
            if !(1..=last).contains(&old) {
                continue;
            }
            let theme = theme_for(run, 18, themes, &area);
            let new = draw.pick(run, &area, old, table.water, theme);
            if new != old {
                put32(data, at, word & !0xFFFF | u32::from(new))?;
            }
            draw.record(&area, old, new);
        }
    }
    Ok(())
}

pub fn randomize_wild(g: &Rom7, run: &mut Run) -> Res<(Changes, Vec<String>)> {
    if !wild_wanted(run) {
        return Ok(Default::default());
    }
    let mut draw = WildDraw::<usize>::new(&g.d, run)?;
    let mut themes = HashMap::new();
    let (mut changes, mut simpler) = (Changes::new(), 0);
    let mut lighter = BTreeMap::new();
    for (area, raw) in &g.area_raw {
        let old = lz11::unpack(raw)?;
        let tables = tables(&old)?;
        let mut data = old.clone();
        draw_area(
            &mut data,
            *area,
            &tables,
            g.d.max,
            &mut draw,
            &mut themes,
            run,
        )?;
        if data == old {
            continue;
        }
        let mut packed = lz11::pack(&data);
        let room = g.areas.room(*area);
        if run.opts.active("wild") && room.is_some_and(|room| packed.len() > room) {
            lighter.insert(*area, one_per_species(&mut data, &old, &tables, g.d.max)?);
            packed = lz11::pack(&data);
            simpler += 1;
        }
        changes.insert(*area, packed);
    }
    draw.changes.extend(lighter);
    let places = format!(
        "{} emplacements (herbes, fleurs, grottes, sable, surf, pêche, renforts SOS)",
        draw.count
    );
    let mut note = wild_note(run, &places, ", Eau en surf et pêche", "");
    if simpler > 0 {
        note += &format!(", {simpler} zones avec un seul remplaçant par espèce faute de place");
    }
    run.note(note);
    let mut lines = Vec::new();
    for (area, pairs) in &draw.changes {
        let changed = change_lines(run, pairs);
        if !changed.is_empty() {
            let name = g.area_names.get(area).filter(|n| !n.is_empty());
            let name = name.map_or("Zone", String::as_str);
            lines.push(format!("  {name} ({})", (area - AREA_FIRST) / AREA_STEP));
            lines.extend(changed);
        }
    }
    Ok((changes, lines))
}

pub fn randomize_ground(g: &Rom7, cart: &Cart, run: &mut Run) -> Res<(Changes, Vec<String>)> {
    if !run.opts.active("fieldItems") {
        return Ok(Default::default());
    }
    let last = g.d.shared.max_item;
    let mut files = Vec::new();
    for i in (0..g.areas.len()).step_by(AREA_STEP) {
        let raw = g.areas.read(&cart.disk, i)?.unwrap_or_default();
        if raw.first() == Some(&0x11) {
            let data = lz11::unpack(&raw)?;
            let sites = event_sites(&data, last)?;
            if !sites.is_empty() {
                files.push((i, data, sites));
            }
        }
    }
    if files.is_empty() {
        no_ground(run);
        return Ok(Default::default());
    }
    let mut old = Vec::new();
    for (_, data, sites) in &files {
        for at in sites {
            old.push(u16_at(data, *at)?);
        }
    }
    let ground = Ground::load(run, cart.family)?;
    let drawn = ground.draw(&[old], run, false)?;
    let (mut changes, mut lines, mut total) = (Changes::new(), Vec::new(), 0);
    let mut items = drawn.into_iter().flatten();
    for (i, data, sites) in files {
        let mut fresh = data.clone();
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for (at, item) in sites.iter().zip(&mut items) {
            before.push(u16_at(&data, *at)?);
            after.push(item);
            put16(&mut fresh, *at, item)?;
        }
        total += before.len();
        let packed = lz11::pack(&fresh);
        if lz11::unpack(&packed)? != fresh {
            return refuse("objets au sol : compression incorrecte");
        }
        if g.areas.room(i).is_some_and(|room| packed.len() > room) {
            continue;
        }
        lines.extend(item_lines(run, &before, &after));
        if fresh != data {
            changes.insert(i, packed);
        }
    }
    ground_note(run, total, lines.len());
    Ok((changes, lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wild_zone_too_big_keeps_one_replacement_per_species() {
        let tables = [false, true].map(|water| Table {
            at: if water { 0x164 } else { 0 },
            water,
        });
        let spot = |i: usize| tables[usize::from(i > 4)].at + 0xC + 4 * i;
        let fill = |words: [u32; 6]| {
            let mut out = vec![0; 0x2C8];
            for (i, word) in words.into_iter().enumerate() {
                put32(&mut out, spot(i), word).expect("place");
            }
            out
        };
        let before = fill([10, 10, 11, 0, 11, 10]);
        let mut data = fill([50 | 1 << 16, 51, 52, 0, 53, 54]);
        let pairs = one_per_species(&mut data, &before, &tables, 807).expect("zone");
        assert_eq!(data, fill([50 | 1 << 16, 50, 52, 0, 52, 54]));
        assert_eq!(pairs, Pairs::from([(10, 50), (11, 52), (10, 54)]));
        assert_eq!(lz11::unpack(&lz11::pack(&data)).expect("lz11"), data);
    }
}

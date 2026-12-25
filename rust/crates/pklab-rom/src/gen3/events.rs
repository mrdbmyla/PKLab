use super::items;
use super::rom::{Rom3, LAST_SPECIES};
use crate::bytes::{clip, find_all, u16_at};
use crate::error::Res;
use crate::pick::Set;
use crate::run::Run;
use crate::tables::common::LEGENDARIES;
use crate::tables::gen3::FOSSILS3;
use indexmap::IndexMap;
use std::collections::BTreeMap;

type Sites = BTreeMap<usize, u16>;
pub type Zone = Option<(usize, usize)>;

const NEAR: usize = 0x200;

pub fn inside(zone: Zone, at: usize) -> bool {
    zone.is_none_or(|(low, high)| (low..=high).contains(&at))
}

fn script_sites(g: &Rom3, op: u8, pairs: &[(u16, u8)]) -> Res<Sites> {
    let mut out = Sites::new();
    for (s, level) in pairs {
        let [lo, hi] = g.dex.internal(*s)?.to_le_bytes();
        let hits = find_all(&g.rom, &[op, lo, hi, *level]);
        out.extend(hits.into_iter().map(|at| (at + 1, *s)));
    }
    Ok(out)
}

fn trade_table(g: &Rom3) -> Res<Option<usize>> {
    let (given, asked, count) = g.t.trade;
    let asked = g.dex.internal(asked)?;
    let hits = find_all(&g.rom, &g.dex.internal(given)?.to_le_bytes());
    let real = |at: usize| g.species_at(at).is_ok_and(|s| s != 0);
    let fits = |base: &usize| {
        u16_at(&g.rom, base + 0x38).is_ok_and(|v| v == asked)
            && (0..count).all(|k| real(base + 60 * k + 12) && real(base + 60 * k + 0x38))
    };
    let mut bases = hits.into_iter().filter_map(|o| o.checked_sub(12));
    Ok(bases.find(fits))
}

fn replace_near(g: &mut Rom3, at: usize, old: u16, new: u16) -> Res<()> {
    let first = at.saturating_sub(NEAR);
    let near = clip(&g.rom, first, at + NEAR).to_vec();
    let [lo, hi] = g.dex.internal(old)?.to_le_bytes();
    for o in find_all(&near, &[0xA1, lo, hi]) {
        g.put_species(first + o + 1, new)?;
    }
    for (o, w) in near.windows(5).enumerate() {
        if w[0] == 0x16 && matches!(w[2], 0x40 | 0x80) && w[3..] == [lo, hi] {
            g.put_species(first + o + 3, new)?;
        }
    }
    Ok(())
}

fn statics(g: &mut Rom3, run: &mut Run, lines: &mut Vec<String>) -> Res<()> {
    let mut sites = script_sites(g, 0xB6, g.t.statics)?;
    for (s, level) in g.t.events {
        let [lo, hi] = g.dex.internal(*s)?.to_le_bytes();
        let hits = find_all(
            &g.rom,
            &[0x16, 0x04, 0x80, lo, hi, 0x16, 0x05, 0x80, *level, 0],
        );
        sites.extend(hits.into_iter().map(|at| (at + 3, *s)));
    }
    let swap = run.opts.is("statics", "swap");
    let rare = |s: &u16| LEGENDARIES.contains(s);
    let legends: Vec<u16> = (1..=LAST_SPECIES).filter(rare).collect();
    let common: Vec<u16> = run.pool.iter().copied().filter(|s| !rare(s)).collect();
    let mut mapping = IndexMap::<u16, u16>::new();
    for (at, s) in &sites {
        let new = match mapping.get(s) {
            Some(new) => *new,
            None => {
                let mut used: Set = mapping.values().copied().collect();
                let source = if swap && rare(s) {
                    used.insert(*s);
                    &legends
                } else if common.is_empty() {
                    &run.pool
                } else {
                    &common
                };
                let new = run.picker.plain(source, *s, true, &used);
                mapping.insert(*s, new);
                new
            }
        };
        g.put_species(*at, new)?;
        replace_near(g, *at, *s, new)?;
    }
    run.note(format!(
        "Pokémon fixes : {} combats, {} espèces ({})",
        sites.len(),
        mapping.len(),
        if swap {
            "légendaires ↔ légendaires"
        } else {
            "force similaire"
        }
    ));
    let changes = mapping.iter().map(|(a, b)| run.change(*a, *b));
    lines.extend(changes.map(|c| format!("  {c}")));
    Ok(())
}

fn gifts(g: &mut Rom3, run: &mut Run, lines: &mut Vec<String>) -> Res<()> {
    let mut mapping = IndexMap::<u16, u16>::new();
    for (at, s) in script_sites(g, 0x79, g.t.gifts)? {
        let (wanted, similar) = if FOSSILS3.contains(&s) {
            ("fossils", "fossilSimilar")
        } else {
            ("gifts", "giftSimilar")
        };
        if !run.opts.active(wanted) {
            continue;
        }
        if !mapping.contains_key(&s) {
            let used: Set = mapping.values().copied().collect();
            let similar = run.opts.on(similar);
            let new = run.picker.plain(&run.pool, s, similar, &used);
            mapping.insert(s, new);
        }
        g.put_species(at, mapping[&s])?;
    }
    run.note(format!(
        "Pokémon offerts / fossiles : {} espèces changées (les dialogues citent encore les anciennes)",
        mapping.len()
    ));
    let changes = mapping.iter().map(|(a, b)| run.change(*a, *b));
    lines.extend(changes.map(|c| format!("  {c} (offert)")));
    Ok(())
}

fn eggs(g: &mut Rom3, run: &mut Run, zone: Zone, lines: &mut Vec<String>) -> Res<()> {
    let basics = run.basics();
    let mut done = 0;
    let rom = g.rom.clone();
    for s in g.t.eggs {
        let [lo, hi] = g.dex.internal(*s)?.to_le_bytes();
        let mut hits = find_all(&rom, &[0x7A, lo, hi]);
        hits.retain(|at| inside(zone, *at));
        if let [at] = hits[..] {
            let new = run.picker.one(&basics)?;
            g.put_species(at + 1, new)?;
            lines.push(format!("  œuf {}", run.change(*s, new)));
            done += 1;
        }
    }
    run.note(format!("Œufs offerts : {done} changé(s) (Pokémon de base)"));
    Ok(())
}

fn trades(g: &mut Rom3, run: &mut Run, lines: &mut Vec<String>) -> Res<()> {
    let Some(base) = trade_table(g)? else {
        run.note("Échanges : NON modifiés (table introuvable)");
        return Ok(());
    };
    let both = run.opts.is("trades", "both");
    let count = g.t.trade.2;
    for at in (0..count).map(|k| base + 60 * k) {
        let (got, asked) = (g.species_at(at + 12)?, g.species_at(at + 0x38)?);
        let new_got = run.picker.plain(&run.pool, got, false, &Set::new());
        g.put_species(at + 12, new_got)?;
        let mut new_asked = asked;
        if both {
            new_asked = run
                .picker
                .plain(&run.pool, asked, false, &Set::from([new_got]));
            g.put_species(at + 0x38, new_asked)?;
        }
        lines.push(format!(
            "  échange : {} contre {}",
            run.change(asked, new_asked),
            run.change(got, new_got)
        ));
    }
    run.note(format!(
        "Échanges en jeu : {count} {}",
        if both {
            "(Pokémon reçus et demandés)"
        } else {
            "(Pokémon reçus)"
        }
    ));
    Ok(())
}

pub fn randomize_events(g: &mut Rom3, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    let ground = items::ground_sites(&g.rom);
    let gift_sites = script_sites(g, 0x79, g.t.gifts)?;
    let static_sites = script_sites(g, 0xB6, g.t.statics)?;
    let known = ground.iter().chain(gift_sites.keys());
    let known: Vec<usize> = known.chain(static_sites.keys()).copied().collect();
    let zone = match (known.iter().min(), known.iter().max()) {
        (Some(low), Some(high)) => Some((low.saturating_sub(0x4_0000), high + 0x4_0000)),
        _ => None,
    };
    if run.opts.active("statics") {
        statics(g, run, &mut lines)?;
    }
    if run.opts.active("gifts") || run.opts.active("fossils") {
        gifts(g, run, &mut lines)?;
    }
    if run.opts.active("eggs") {
        eggs(g, run, zone, &mut lines)?;
    }
    if run.opts.active("trades") {
        trades(g, run, &mut lines)?;
    }
    if run.opts.active("fieldItems") && !ground.is_empty() {
        items::randomize_field_items(g, run, ground, zone)?;
    }
    if run.opts.active("shops") {
        items::randomize_shops(g, run, zone)?;
    }
    Ok(lines)
}

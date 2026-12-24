use super::rom::{Rom5, Script};
use crate::bytes::{put16, put32, put_words, u16_at, u32_at};
use crate::common::when;
use crate::error::Res;
use crate::game::Game;
use crate::nds::narc::spans;
use crate::pick::Set;
use crate::py::or_first;
use crate::run::Run;
use crate::tables::common::LEGENDARIES;
use crate::tables::gen5::{FOSSILS, MONKEYS};
use indexmap::IndexMap;

type Mapping = IndexMap<u16, u16>;

pub fn randomize_trades(g: &mut Rom5, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("trades") {
        return Ok(lines);
    }
    let both = run.opts.is("trades", "both");
    let last = g.limits().species;
    let real = |s: u32| u16::try_from(s).ok().filter(|s| (1..=last).contains(s));
    for (i, (start, end)) in spans(&g.rom, g.p.trades)?.into_iter().enumerate() {
        if end < start + 108 {
            continue;
        }
        let asked = u32_at(&g.rom, start + 96)?;
        let Some(got) = real(u32_at(&g.rom, start + 4)?) else {
            continue;
        };
        let new_got = run.picker.plain(&run.pool, got, false, &Set::new());
        put32(&mut g.rom, start + 4, u32::from(new_got))?;
        put32(&mut g.rom, start + 8, 0)?;
        let mut new_asked = asked as u16;
        if let Some(asked) = real(asked).filter(|_| both) {
            new_asked = run
                .picker
                .plain(&run.pool, asked, false, &Set::from([new_got]));
            put32(&mut g.rom, start + 96, u32::from(new_asked))?;
        }
        lines.push(format!(
            "  Échange {i} : donne {}→{}, reçoit {}→{}",
            run.name(asked as u16),
            run.name(new_asked),
            run.name(got),
            run.name(new_got)
        ));
    }
    run.note(format!(
        "Échanges en jeu : {} échanges ({})",
        lines.len(),
        if both {
            "Pokémon reçus et demandés"
        } else {
            "Pokémon reçus"
        }
    ));
    Ok(lines)
}

fn rename_shown(rom: &mut [u8], script: &Script, mapping: &Mapping) -> Res<()> {
    for o in script.places(0, 5) {
        if script.is(o, &[0xAB, 0]) && script.word(o + 4) == 0 {
            if let Some(new) = mapping.get(&script.word(o + 2)) {
                put16(rom, script.start + o + 2, *new)?;
            }
        }
    }
    Ok(())
}

pub fn randomize_statics(g: &mut Rom5, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("statics") {
        return Ok(lines);
    }
    let swap = run.opts.is("statics", "swap");
    let last = g.limits().species;
    let op = g.p.static_op.to_le_bytes();
    let legend = |s: &u16| LEGENDARIES.contains(s);
    let common: Vec<u16> = run.pool.iter().copied().filter(|s| !legend(s)).collect();
    for (id, script) in g.scripts.iter().enumerate() {
        let mut sites = Vec::new();
        for o in script.places(0, 5).filter(|o| script.is(*o, &op)) {
            let (s, level) = (script.word(o + 2), script.word(o + 4));
            if (1..=last).contains(&s) && (5..=100).contains(&level) {
                sites.push((o + 2, s, level));
            }
        }
        if sites.is_empty() {
            continue;
        }
        let mut mapping = Mapping::new();
        for (o, s, _) in &sites {
            let new = match mapping.get(s) {
                Some(new) => *new,
                None => {
                    let mut used: Set = mapping.values().copied().collect();
                    let source = match (swap, legend(s)) {
                        (true, true) => {
                            used.insert(*s);
                            LEGENDARIES
                        }
                        (true, false) if !common.is_empty() => &common,
                        _ => &run.pool,
                    };
                    let new = run.picker.plain(source, *s, true, &used);
                    mapping.insert(*s, new);
                    new
                }
            };
            put16(&mut g.rom, script.start + o, new)?;
        }
        rename_shown(&mut g.rom, script, &mapping)?;
        for (old, new) in &mapping {
            let level = sites.iter().find(|x| x.1 == *old).map_or(0, |x| x.2);
            lines.push(format!(
                "  {} Nv{level} -> {} (script {id})",
                run.name(*old),
                run.name(*new)
            ));
        }
    }
    run.note(format!(
        "Pokémon fixes (légendaires, statues...) : {} remplacés ({})",
        lines.len(),
        if swap {
            "légendaires ↔ légendaires"
        } else {
            "force similaire"
        }
    ));
    Ok(lines)
}

struct Gift {
    at: usize,
    form: Option<usize>,
    species: u16,
}

fn gift_sites(g: &Rom5, id: usize, script: &Script) -> Vec<Gift> {
    let last = g.limits().species;
    let mut out = Vec::new();
    for o in script.places(0, 9) {
        let (species, a, b) = (script.word(o + 4), script.word(o + 6), script.word(o + 8));
        let real = (1..=last).contains(&species) && script.code[o + 3] == 0x80;
        let level = |lv: u16| (1..=100).contains(&lv);
        if script.is(o, &[0x0E, 0x01]) && real && a < 32 && level(b) {
            out.push(Gift {
                at: o + 4,
                form: Some(o + 6),
                species,
            });
        } else if script.is(o, &[0xEA, 0x02]) && real && level(a) && g.is_sequel() {
            out.push(Gift {
                at: o + 4,
                form: None,
                species,
            });
        }
    }
    if g.p.monkey_script == Some(id) {
        for o in script.places(3, 1) {
            let species = script.word(o);
            if script.is(o - 3, &[0x57, 0, 1]) && MONKEYS.contains(&species) {
                out.push(Gift {
                    at: o,
                    form: None,
                    species,
                });
            }
        }
    }
    out
}

pub fn randomize_gifts(g: &mut Rom5, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if !run.opts.active("gifts") {
        return Ok(lines);
    }
    let similar = run.opts.on("giftSimilar");
    let all: Vec<Vec<Gift>> = g
        .scripts
        .iter()
        .enumerate()
        .map(|(id, script)| gift_sites(g, id, script))
        .collect();
    for (id, (script, gifts)) in g.scripts.iter().zip(all).enumerate() {
        if gifts.is_empty() {
            continue;
        }
        let mut mapping = Mapping::new();
        for gift in &gifts {
            if !mapping.contains_key(&gift.species) {
                let used: Set = mapping.values().copied().collect();
                let new = run.picker.plain(&run.pool, gift.species, similar, &used);
                mapping.insert(gift.species, new);
            }
            put16(&mut g.rom, script.start + gift.at, mapping[&gift.species])?;
            if let Some(form) = gift.form {
                put16(&mut g.rom, script.start + form, 0)?;
            }
        }
        rename_shown(&mut g.rom, script, &mapping)?;
        for (old, new) in &mapping {
            lines.push(format!("  {} (script {id})", run.change(*old, *new)));
        }
    }
    run.note(format!(
        "Pokémon offerts : {} remplacés{} ; fossiles et œufs non concernés",
        lines.len(),
        when(similar, " (force similaire)")
    ));
    Ok(lines)
}

pub fn randomize_fossils_eggs(g: &mut Rom5, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    let (fossils, eggs) = (run.opts.active("fossils"), run.opts.active("eggs"));
    let title = match (fossils, eggs) {
        (true, true) => "Fossiles et œufs",
        (true, false) => "Fossiles",
        (false, true) => "Œufs",
        (false, false) => return Ok(lines),
    };
    let similar = run.opts.on("fossilSimilar");
    let last = g.limits().species;
    let basics = run.basics();
    for (id, script) in g.scripts.iter().enumerate() {
        let known = |o: &usize| {
            script.is(*o, &[0x28, 0, 0x23, 0x80]) && FOSSILS.contains(&script.word(o + 4))
        };
        let sites: Vec<usize> = script.places(0, 6).filter(known).collect();
        if fossils && sites.len() >= 7 {
            let mut used = Set::new();
            for o in sites {
                let old = script.word(o + 4);
                let new = run.picker.plain(&run.pool, old, similar, &used);
                used.insert(new);
                put16(&mut g.rom, script.start + o + 4, new)?;
                lines.push(format!("  Fossile : {}", run.change(old, new)));
            }
        }
        if !eggs {
            continue;
        }
        for o in script.places(0, 8) {
            let old = script.word(o + 4);
            let hit = script.is(o, &[0x0F, 0x01]) && script.code[o + 3] == 0x80;
            if hit && (1..=last).contains(&old) {
                let others = basics.iter().copied().filter(|x| *x != old).collect();
                let new = run.picker.one(&or_first(others, || run.pool.clone()))?;
                put16(&mut g.rom, script.start + o + 4, new)?;
                let shown = run.change(old, new);
                lines.push(format!("  Œuf : {shown} (script {id})"));
            }
        }
    }
    run.note(format!(
        "{title} : {} remplacés (œufs : Pokémon de base)",
        lines.len()
    ));
    Ok(lines)
}

pub fn read_words(rom: &[u8], places: &[usize]) -> Res<Vec<u16>> {
    places.iter().map(|at| u16_at(rom, *at)).collect()
}

pub fn write_words(rom: &mut [u8], places: &[usize], values: &[u16]) -> Res<()> {
    for (at, value) in places.iter().zip(values) {
        put_words(rom, *at, &[*value])?;
    }
    Ok(())
}

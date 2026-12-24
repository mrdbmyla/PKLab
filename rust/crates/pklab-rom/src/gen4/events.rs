use super::rom::{place, Rom4};
use crate::bytes::{count, find, find_all, pack16, put16, put32, u32_at, words_at};
use crate::common::when;
use crate::error::{Res, RomError};
use crate::game::Game;
use crate::nds::narc::spans;
use crate::nds::{code, file_span};
use crate::pick::Set;
use crate::py::or_first;
use crate::run::Run;
use crate::tables::common::LEGENDARIES;
use crate::tables::gen4::{FOSSIL_TABLE4, LANG_DIRS4};
use indexmap::IndexMap;
use std::collections::BTreeMap;

type Sites = BTreeMap<usize, u16>;

struct Ops {
    gift: u16,
    egg: u16,
    wild: &'static [u16],
}

const SINNOH: Ops = Ops {
    gift: 0x96,
    egg: 0x97,
    wild: &[0x124, 0x2BD],
};
const JOHTO: Ops = Ops {
    gift: 0x89,
    egg: 0x8A,
    wild: &[0x24D],
};

fn ops(g: &Rom4) -> &'static Ops {
    if g.is_johto() {
        &JOHTO
    } else {
        &SINNOH
    }
}

fn sites(g: &Rom4, patterns: &[(Vec<u16>, u16)]) -> Res<Sites> {
    let mut out = Sites::new();
    for (start, file) in g.script_files()? {
        for (words, s) in patterns {
            let back = 2 * words.iter().rposition(|w| w == s).unwrap_or(0);
            let hits = find_all(&file, &pack16(words)).into_iter();
            out.extend(hits.map(|o| (start + o + back, *s)));
        }
    }
    Ok(out)
}

fn statics(g: &mut Rom4, run: &mut Run, lines: &mut Vec<String>) -> Res<()> {
    let mut patterns = Vec::new();
    for op in ops(g).wild {
        patterns.extend(g.p.statics.iter().map(|(s, lv)| (vec![*op, *s, *lv], *s)));
    }
    if g.is_johto() {
        patterns.extend([249, 250].map(|s| (vec![0x29, 0x400A, s], s)));
    }
    let found = sites(g, &patterns)?;
    let swap = run.opts.is("statics", "swap");
    let rare = |s: &u16| LEGENDARIES.contains(s);
    let legends: Vec<u16> = (1..=g.limits().species).filter(rare).collect();
    let common = run.pool.iter().copied().filter(|s| !rare(s)).collect();
    let common = or_first(common, || run.pool.clone());
    let mut mapping = IndexMap::<u16, u16>::new();
    for (at, s) in &found {
        if !mapping.contains_key(s) {
            let mut used: Set = mapping.values().copied().collect();
            let source = if swap && rare(s) {
                used.insert(*s);
                &legends
            } else {
                &common
            };
            let new = run.picker.plain(source, *s, true, &used);
            mapping.insert(*s, new);
        }
        put16(&mut g.rom, *at, mapping[s])?;
    }
    let how = if swap {
        "légendaires ↔ légendaires"
    } else {
        "force similaire"
    };
    run.note(format!(
        "Pokémon fixes : {} combats, {} espèces ({how}) ; le Pokémon visible sur la carte garde son apparence",
        found.len(),
        mapping.len()
    ));
    let changes = mapping.iter().map(|(a, b)| run.change(*a, *b));
    lines.extend(changes.map(|c| format!("  {c}")));
    Ok(())
}

fn gifts(g: &mut Rom4, run: &mut Run, lines: &mut Vec<String>) -> Res<()> {
    let op = ops(g).gift;
    let pairs = g.p.gifts.iter();
    let patterns: Vec<_> = pairs.map(|(s, lv)| (vec![op, *s, *lv], *s)).collect();
    let similar = run.opts.on("giftSimilar");
    let mut mapping = IndexMap::<u16, u16>::new();
    for (at, s) in sites(g, &patterns)? {
        if !mapping.contains_key(&s) {
            let used: Set = mapping.values().copied().collect();
            let new = run.picker.plain(&run.pool, s, similar, &used);
            mapping.insert(s, new);
        }
        put16(&mut g.rom, at, mapping[&s])?;
    }
    run.note(format!(
        "Pokémon offerts : {} espèces changées (les dialogues citent encore les anciennes)",
        mapping.len()
    ));
    let changes = mapping.iter().map(|(a, b)| run.change(*a, *b));
    lines.extend(changes.map(|c| format!("  {c} (offert)")));
    Ok(())
}

fn eggs(g: &mut Rom4, run: &mut Run, lines: &mut Vec<String>) -> Res<()> {
    let op = ops(g).egg;
    let patterns: Vec<_> = g.p.eggs.iter().map(|s| (vec![op, *s], *s)).collect();
    let basics = run.basics();
    let found = sites(g, &patterns)?;
    for (at, s) in &found {
        let new = run.picker.one(&basics)?;
        put16(&mut g.rom, *at, new)?;
        lines.push(format!("  œuf {}", run.change(*s, new)));
    }
    run.note(format!(
        "Œufs offerts : {} changé(s) (Pokémon de base)",
        found.len()
    ));
    Ok(())
}

fn fossils(g: &mut Rom4, run: &mut Run, lines: &mut Vec<String>) -> Res<()> {
    let place = place(g.is_johto().then_some(21));
    let code = code::read(&g.rom, place)?;
    let at = find(&code, FOSSIL_TABLE4).filter(|_| count(&code, FOSSIL_TABLE4) == 1);
    let Some(at) = at else {
        run.note("Fossiles : NON modifiés (table introuvable)");
        return Ok(());
    };
    let mut pairs = words_at(&code, at, 14)?;
    let similar = run.opts.on("fossilSimilar");
    let mut used = Set::new();
    for slot in pairs.iter_mut().skip(1).step_by(2) {
        let old = *slot;
        *slot = run.picker.plain(&run.pool, old, similar, &used);
        used.insert(*slot);
        lines.push(format!("  fossile {}", run.change(old, *slot)));
    }
    code::set_bytes(&mut g.rom, place, at, &pack16(&pairs))?;
    let similar = when(similar, " (force similaire)");
    run.note(format!(
        "Fossiles : 7 Pokémon ressuscités aléatoires{similar}"
    ));
    Ok(())
}

pub fn trade_path(g: &Rom4) -> String {
    let path = g.p.trades;
    if !path.contains("/fra/") {
        return path.to_string();
    }
    let langs = LANG_DIRS4.iter();
    let mut paths = langs.map(|lang| path.replace("/fra/", &format!("/{lang}/")));
    let found = paths.find(|p| file_span(&g.rom, p).is_ok());
    found.unwrap_or_else(|| path.to_string())
}

fn trades(g: &mut Rom4, run: &mut Run, lines: &mut Vec<String>) -> Res<()> {
    let files = match spans(&g.rom, &trade_path(g)) {
        Err(RomError::Missing(_)) => {
            run.note("Échanges : NON modifiés (fichier introuvable)");
            Vec::new()
        }
        files => files?,
    };
    let real = 1..=u32::from(g.limits().species);
    let both = run.opts.is("trades", "both");
    let mut done = 0;
    for (start, end) in files {
        if end < start + 0x50 {
            continue;
        }
        let (got, asked) = (u32_at(&g.rom, start)?, u32_at(&g.rom, start + 0x4C)?);
        if !real.contains(&got) || !real.contains(&asked) {
            continue;
        }
        let (got, asked) = (got as u16, asked as u16);
        let new_got = run.picker.plain(&run.pool, got, false, &Set::new());
        put32(&mut g.rom, start, u32::from(new_got))?;
        let mut new_asked = asked;
        if both {
            let avoid = Set::from([new_got]);
            new_asked = run.picker.plain(&run.pool, asked, false, &avoid);
            put32(&mut g.rom, start + 0x4C, u32::from(new_asked))?;
        }
        lines.push(format!(
            "  échange : {} contre {}",
            run.change(asked, new_asked),
            run.change(got, new_got)
        ));
        done += 1;
    }
    let how = if both {
        "(Pokémon reçus et demandés)"
    } else {
        "(Pokémon reçus)"
    };
    run.note(format!("Échanges en jeu : {done} {how}"));
    Ok(())
}

pub fn randomize_events(g: &mut Rom4, run: &mut Run) -> Res<Vec<String>> {
    let mut lines = Vec::new();
    if run.opts.active("statics") {
        statics(g, run, &mut lines)?;
    }
    if run.opts.active("gifts") {
        gifts(g, run, &mut lines)?;
    }
    if run.opts.active("eggs") {
        eggs(g, run, &mut lines)?;
    }
    if run.opts.active("fossils") {
        fossils(g, run, &mut lines)?;
    }
    if run.opts.active("trades") {
        trades(g, run, &mut lines)?;
    }
    if run.opts.active("fieldItems") {
        super::items::randomize_field_items(g, run)?;
    }
    if run.opts.active("shops") {
        super::items::randomize_shops(g, run)?;
    }
    Ok(lines)
}

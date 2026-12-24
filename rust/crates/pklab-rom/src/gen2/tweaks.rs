use super::data::END;
use super::rom::Rom2;
use crate::bytes::{clip, find_all, part, put, put8};
use crate::error::Res;
use crate::run::Run;
use crate::tables::gen2::{CLASS_CHARS, CLASS_FIRST};

fn class_names(rom: &[u8], first: usize, count: usize) -> Option<Vec<&[u8]>> {
    let (mut out, mut at) = (Vec::new(), first);
    for _ in 0..count {
        let raw = clip(rom, at, at + 14);
        let size = raw.iter().position(|b| *b == END)?;
        let name = &raw[..size];
        if name.is_empty() || !name.iter().all(|c| CLASS_CHARS.contains(c)) {
            return None;
        }
        out.push(&raw[..=size]);
        at += size + 1;
    }
    Some(out)
}

pub fn shuffle_classes(g: &mut Rom2, run: &mut Run) -> Res<()> {
    if !run.opts.on("shuffleClassNames") {
        return Ok(());
    }
    let count = g.trainers.starts.len();
    let places = CLASS_FIRST.iter().flat_map(|word| find_all(&g.rom, word));
    let mut tables = places.filter_map(|at| Some((at, class_names(&g.rom, at, count)?)));
    let Some((at, mut names)) = tables.next() else {
        run.note("Noms de classes : NON mélangés (table introuvable)");
        return Ok(());
    };
    run.picker.rng.shuffle(&mut names);
    let blob = names.concat();
    drop(tables);
    put(&mut g.rom, at, &blob)?;
    run.note(format!(
        "Noms mélangés : classes de dresseurs ({count} noms)"
    ));
    Ok(())
}

pub fn fast_text(g: &mut Rom2, run: &mut Run) -> Res<()> {
    if !run.opts.on("fastText") {
        return Ok(());
    }
    let fits = |at: &usize| {
        part(&g.rom, *at, 12)
            .is_ok_and(|w| w[0] == 0xFA && w[3..10] == [0xE6, 0x07, 0x18, 0x02, 0x3E, 0x01, 0xEA])
    };
    let hits: Vec<usize> = (0..g.rom.len()).filter(fits).collect();
    let [at] = hits[..] else {
        let count = hits.len();
        run.note(format!(
            "Texte rapide : NON appliqué (code introuvable : {count} résultats)"
        ));
        return Ok(());
    };
    put8(&mut g.rom, at + 4, 0x06)?;
    run.note("Texte : vitesse « rapide » instantanée, « moyen » et « lent » accélérés (phase expérimentale)");
    Ok(())
}

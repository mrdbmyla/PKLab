use super::rom::{Family3, Rom3};
use super::scan::{class_names, class_table};
use crate::bytes::{clip, find_all, part, put, put8, u16_at, u32_at, u8_at};
use crate::error::Res;
use crate::run::Run;
use crate::rx::Pattern;
use crate::tables::gen3::TEXT_SIG3;

fn shuffle_rows(rom: &mut [u8], run: &mut Run, places: &[usize], size: usize) -> Res<()> {
    let rows = places.iter().map(|at| Ok(part(rom, *at, size)?.to_vec()));
    let mut rows = rows.collect::<Res<Vec<_>>>()?;
    run.picker.rng.shuffle(&mut rows);
    for (at, row) in places.iter().zip(rows) {
        put(rom, *at, &row)?;
    }
    Ok(())
}

pub fn shuffle_names(g: &mut Rom3, run: &mut Run) -> Res<()> {
    if run.opts.on("shuffleTrainerNames") {
        let mut places: Vec<usize> = g.trainers.iter().map(|at| at + 4).collect();
        places.retain(|at| u8_at(&g.rom, *at).is_ok_and(|b| b != 0xFF));
        shuffle_rows(&mut g.rom, run, &places, 12)?;
        run.note(format!("Noms des dresseurs : {} mélangés", places.len()));
    }
    if run.opts.on("shuffleClassNames") {
        let Some(start) = class_table(&g.rom) else {
            run.note("Noms des classes : NON modifiés (table introuvable)");
            return Ok(());
        };
        let count = class_names(&g.rom).len();
        let places: Vec<usize> = (0..count).map(|i| start + 13 * i).collect();
        shuffle_rows(&mut g.rom, run, &places, 13)?;
        run.note(format!("Noms des classes de dresseurs : {count} mélangés"));
    }
    Ok(())
}

fn shoe_sites(rom: &[u8]) -> Vec<usize> {
    let word = |at: usize| u16_at(rom, at).unwrap_or(0);
    let mut out = Vec::new();
    for p in find_all(rom, &0x82F_u32.to_le_bytes()) {
        if p % 4 != 0 {
            continue;
        }
        for a in (p.saturating_sub(0x200)..p).step_by(2) {
            let (load, b) = (word(a), a + 2);
            let loads = load >> 11 == 9 && ((a + 4) & !3) + 4 * usize::from(load & 0xFF) == p;
            let calls =
                word(b) & 0xF800 == 0xF000 && matches!(word(b + 2) & 0xF800, 0xF800 | 0xE800);
            let tests = clip(rom, b + 4, b + 8) == [0x00, 0x06, 0x00, 0x28];
            if loads && calls && tests && rom.get(b + 9) == Some(&0xD0) {
                out.push(b + 8);
            }
        }
    }
    out
}

pub fn apply_tweaks(g: &mut Rom3, run: &mut Run) -> Res<()> {
    let original = g.rom.clone();
    if run.opts.on("runIndoors") {
        let hits = find_all(&original, g.t.run_code);
        run.note(if let [at] = hits[..] {
            put8(&mut g.rom, at + 4, 0)?;
            "Course (chaussures) autorisée partout, même à l'intérieur (phase expérimentale)".into()
        } else {
            format!(
                "Course en intérieur : NON appliquée (code introuvable : {} résultats)",
                hits.len()
            )
        });
    }
    if run.opts.on("startShoes") {
        if g.family != Family3::FireLeaf {
            let flag = if g.family == Family3::RubySapphire {
                0x86
            } else {
                0x8C
            };
            run.note(match rse_shoes(&mut g.rom, flag) {
                Ok(()) => "Chaussures de course disponibles dès le début (phase expérimentale)".into(),
                Err(count) => format!(
                    "Chaussures dès le début : NON appliquées (code introuvable : {count} résultats)"
                ),
            });
        } else {
            let sites = shoe_sites(&original);
            run.note(if let [at] = sites[..] {
                put(&mut g.rom, at, &[0xC0, 0x46])?;
                "Chaussures de course disponibles dès le début (phase expérimentale)".into()
            } else {
                format!(
                    "Chaussures dès le début : NON appliquées (code introuvable : {} résultats)",
                    sites.len()
                )
            });
        }
    }
    if run.opts.on("fastText") {
        if g.family == Family3::RubySapphire {
            run.note(match rs_fast_text(&mut g.rom) {
                Ok(()) => "Texte : vitesse « moyen » aussi rapide que « rapide », « lent » accéléré (phase expérimentale)".into(),
                Err(count) => format!(
                    "Texte rapide : NON appliqué (table introuvable : {count} résultats)"
                ),
            });
        } else {
            let hits = find_all(&original, TEXT_SIG3);
            run.note(if let [at] = hits[..] {
                put(&mut g.rom, at, &[4, 1, 0])?;
                "Texte : vitesse « rapide » instantanée, « moyen » et « lent » accélérés (phase expérimentale)".into()
            } else {
                format!(
                    "Texte rapide : NON appliqué (table introuvable : {} résultats)",
                    hits.len()
                )
            });
        }
    }
    Ok(())
}

const SHOE_TEST: Pattern = Pattern {
    text: r"(?s-u)\x20\x00\x01.[\xf0-\xf7].[\xf8-\xff]\x00\x06\x00\x28.\xd0",
    backs: &[],
};

const RS_DELAY: Pattern = Pattern {
    text: r"(?s-u).\x49.\x48\x00\x7d\x40\x07\x40\x0f\x40\x18\x00\x78",
    backs: &[],
};

pub fn rse_shoes(rom: &mut [u8], flag: u8) -> Result<(), usize> {
    let hits = SHOE_TEST.all(rom).map_err(|_| 0_usize)?;
    let sites: Vec<usize> = hits
        .iter()
        .filter_map(|hit| hit.start.checked_sub(1))
        .filter(|at| at % 2 == 0 && rom.get(*at) == Some(&flag))
        .collect();
    match sites[..] {
        [at] => put(rom, at + 12, &[0xC0, 0x46]).map_err(|_| 0),
        _ => Err(sites.len()),
    }
}

pub fn rs_fast_text(rom: &mut [u8]) -> Result<(), usize> {
    let hits = RS_DELAY.all(rom).map_err(|_| 0_usize)?;
    let tables: Vec<usize> = hits
        .iter()
        .map(|hit| hit.start)
        .filter(|at| at % 2 == 0)
        .filter_map(|at| {
            let literal = ((at + 4) & !3) + 4 * usize::from(*rom.get(at)?);
            let table = (u32_at(rom, literal).ok()? as usize).checked_sub(0x0800_0000)?;
            (clip(rom, table, table + 3) == [6, 3, 1]).then_some(table)
        })
        .collect();
    match tables[..] {
        [at] => put(rom, at, &[3, 1, 1]).map_err(|_| 0),
        _ => Err(tables.len()),
    }
}

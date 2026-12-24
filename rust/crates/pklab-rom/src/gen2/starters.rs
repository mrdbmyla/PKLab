use super::data::species_names;
use super::rom::Rom2;
use crate::bytes::{find_all, find_in, only, put, put8, u8_at};
use crate::common::{mapped, starter_map};
use crate::error::{Res, RomError};
use crate::game::Game;
use crate::run::Run;
use crate::tables::gen2::{ELM_TAIL, STARTERS2, TYPE_WORDS2};

const TEXT_END: &[u8] = &[0xE6, 0x57];
const SPACE: u8 = 0x7F;

pub type StarterSites = Vec<(u16, [usize; 4])>;

pub fn starter_sites(rom: &[u8]) -> Option<StarterSites> {
    let mut gives = Vec::new();
    for s in STARTERS2 {
        match find_all(rom, &[0x2D, *s as u8, 5, 0xAD])[..] {
            [at] => gives.push((at, *s)),
            _ => return None,
        }
    }
    gives.sort_unstable();
    let (mut out, mut last) = (Vec::new(), 0);
    for (at, s) in gives {
        let mut found = vec![at + 1];
        for o in last.max(at.saturating_sub(120))..at {
            let (op, next) = (*rom.get(o)?, *rom.get(o + 2)?);
            let shown = matches!(op, 0x55 | 0x56) || matches!(op, 0x83 | 0x84 | 0x40) && next == 0;
            if shown && u16::from(*rom.get(o + 1)?) == s {
                found.push(o + 1);
            }
        }
        out.push((s, found.try_into().ok()?));
        last = at + 6;
    }
    Some(out)
}

pub fn randomize_starters(g: &mut Rom2, run: &mut Run) -> Res<Option<Vec<(u16, u16)>>> {
    if !run.opts.active("starters") {
        return Ok(None);
    }
    let Some(sites) = starter_sites(&g.rom) else {
        run.note("Starters : NON modifiés (script du labo non trouvé)");
        return Ok(None);
    };
    let chosen = if run.opts.is("starters", "custom") {
        let message = "Starters choisis : il faut 3 Pokémon de la 2G (n° 1 à 251)";
        run.custom_starters(g.limits().species, message)?
    } else {
        let basics = run.starter_basics(g, STARTERS2)?;
        let distinct = run.opts.on("starterTypes");
        run.picker.three_starters(g, &basics, distinct)?
    };
    let map = starter_map(STARTERS2, &chosen);
    for (old, places) in sites {
        let new = mapped(&map, old).ok_or(RomError::Truncated)?;
        for at in places {
            put8(&mut g.rom, at, new as u8)?;
        }
    }
    let changes: Vec<String> = map.iter().map(|(a, b)| run.change(*a, *b)).collect();
    run.note(format!(
        "Starters : {} (labo du Prof. Orme : image, cri, nom et Pokémon donné)",
        changes.join(", ")
    ));
    Ok(Some(map))
}

pub fn write_text(g: &mut Rom2, run: &mut Run, map: &[(u16, u16)]) -> Res<()> {
    let names = species_names(&g.rom)?;
    let name = |s: u16| names.get(usize::from(s) - 1).ok_or(RomError::Truncated);
    let mut done = 0;
    for (old, new) in map {
        let pattern = [&[0x4F], &name(*old)?[..], ELM_TAIL, &[SPACE]].concat();
        let Some(start) = only(&g.rom, &pattern).map(|at| at + 1) else {
            continue;
        };
        let from = start + pattern.len();
        let Some(end) = find_in(&g.rom, TEXT_END, from, from + 16) else {
            continue;
        };
        let room = end + 2 - start;
        let kind = usize::from(g.types(*new)?.0);
        let word = TYPE_WORDS2.get(kind).copied().unwrap_or(&[]);
        let short = [&name(*new)?[..], ELM_TAIL, TEXT_END].concat();
        let long = [&name(*new)?[..], ELM_TAIL, &[SPACE], word, TEXT_END].concat();
        let text = if long.len() > room { short } else { long };
        if text.len() <= room {
            put(&mut g.rom, start, &text)?;
            done += 1;
        }
    }
    run.note(if done > 0 {
        format!("Texte du Prof. Orme : nom et type des nouveaux starters ({done}/3 répliques)")
    } else {
        "Texte du Prof. Orme : NON modifié (répliques introuvables)".to_string()
    });
    Ok(())
}

pub fn line_of(g: &Rom2, first: u16) -> Res<Vec<u16>> {
    let mut line = vec![first];
    let mut current = first;
    while line.len() < 3 {
        let next = g.next_stages(current)?.into_iter().find(|t| *t != current);
        let Some(next) = next else {
            break;
        };
        line.push(next);
        current = next;
    }
    Ok(line)
}

pub fn byte_species(rom: &[u8], at: usize) -> Res<u16> {
    Ok(u16::from(u8_at(rom, at)?))
}

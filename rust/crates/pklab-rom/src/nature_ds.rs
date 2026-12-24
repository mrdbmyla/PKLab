use crate::bytes::{clip, count, find, off_at, only, put, u32_at};
use crate::error::{refuse, Res, RomError};
use crate::level_cap_ds::{bl, bl_target, is_gen4, is_gen5};
use crate::nds::{self, blz, code};
use crate::rx::{Hit, Pattern};
use crate::tables::natures::*;
use std::collections::HashSet;

const MAGIC: &[u8] = b"PKLNAT1\0";
const SECURE: usize = 0x800;
const MARGIN: usize = 16;
pub const DONE: &str = "Natures et talents des dresseurs : choisis selon le set de chaque Pokémon";

pub type Edits = Vec<(usize, Vec<u8>)>;

pub fn write(member: &mut [u8], key: &str, nature: Option<u8>, ability: Option<u8>) -> Res<()> {
    let gen5 = is_gen5(key);
    if !gen5 && !is_gen4(key) {
        return refuse("jeu non pris en charge");
    }
    let (slots, size) = if gen5 { (3, 8) } else { (2, 6) };
    if nature.is_some_and(|n| n >= 25) {
        return refuse("nature invalide");
    }
    if ability.is_some_and(|a| a >= slots) {
        return refuse("talent invalide");
    }
    let entry = match member.get_mut(..size) {
        Some(entry) => entry,
        None => return refuse("entrée de dresseur invalide"),
    };
    let kind = nature.map_or(0, |n| n + 1);
    if gen5 {
        entry[7] = kind;
        if let Some(ability) = ability {
            entry[1] = entry[1] & 0x0F | (ability + 1) << 4;
        }
    } else {
        entry[3] = kind | ability.map_or(0, |a| a + 1) << 5;
    }
    Ok(())
}

fn calls(code: &[u8], load: usize) -> HashSet<usize> {
    (0..code.len().saturating_sub(3))
        .step_by(2)
        .filter(|at| code[at + 1] >> 3 == 0x1E && matches!(code[at + 3] >> 3, 0x1D | 0x1F))
        .filter_map(|at| Some(bl_target(&code[at..at + 4], load + at).ok()? & !1))
        .collect()
}

pub fn place(code: &[u8], load: usize, size: usize) -> Res<usize> {
    let marks = SERVICE.all(clip(code, 0, SECURE))?;
    let mut gaps: Vec<(usize, usize, usize)> = marks
        .windows(2)
        .map(|w| (w[1].start - w[0].end, w[0].end, w[1].start))
        .collect();
    if gaps.len() < 8 {
        return refuse("place libre introuvable");
    }
    let used: Vec<usize> = calls(code, load)
        .into_iter()
        .filter_map(|t| t.checked_sub(load))
        .filter(|t| *t < SECURE)
        .collect();
    gaps.sort_unstable_by(|a, b| b.cmp(a));
    for (_, start, end) in gaps {
        let start = (start + 3) & !3;
        if start + size + MARGIN > end {
            break;
        }
        let near = start.saturating_sub(4)..start + size;
        if !used.iter().any(|t| near.contains(t)) {
            return Ok(start);
        }
    }
    refuse("place libre insuffisante")
}

fn sites(pattern: &Pattern, code: &[u8], load: usize) -> Res<(Vec<usize>, usize)> {
    let hits: Vec<Hit> = pattern.all(code)?;
    let starts = hits
        .iter()
        .map(|h| h.at("g1"))
        .collect::<Res<Vec<usize>>>()?;
    let near = |a: &Hit, b: &Hit| b.start - a.start <= 0x600;
    let shape = matches!(&hits[..], [first, _, _, last] if near(first, last));
    if !shape || starts.iter().any(|s| s % 2 != 0) {
        return refuse(format!(
            "création des équipes : {} trouvé(s) au lieu de 4",
            hits.len()
        ));
    }
    let mut targets = HashSet::new();
    for hit in &hits {
        targets.insert(bl_target(hit.bytes("g1")?, load + hit.at("g1")?)?);
    }
    match (targets.len(), targets.into_iter().next()) {
        (1, Some(target)) => Ok((starts, target)),
        _ => refuse("création des équipes : code inattendu"),
    }
}

fn body4_size() -> usize {
    CODE4.len().next_multiple_of(4) + 4
}

fn edits(code: &[u8], load: usize, gen5: bool) -> Res<Edits> {
    let mut out = Edits::new();
    let (starts, at);
    if gen5 {
        let (found, finish) = sites(&FINISH5, code, load)?;
        let ends = NATURE5.all(code)?;
        let end = match &ends[..] {
            [end] if (finish..finish + 0x180).contains(&(load + end.start)) => end,
            _ => return refuse("nature : code inattendu"),
        };
        if count(code, GENDER5) != 1 {
            return refuse("forme : code inattendu");
        }
        let nature = bl_target(end.bytes("g2")?, load + end.at("g2")?)?;
        at = place(code, load, CODE5.len() + MAGIC.len())?;
        let mut body = [CODE5, MAGIC].concat();
        put(&mut body, 6, &bl(load + at + 6, finish)?)?;
        put(&mut body, 18, &bl(load + at + 18, nature)?)?;
        out.push((at, body));
        let gender = find(code, GENDER5).ok_or(RomError::Truncated)?;
        out.push((gender, GENDER5_NEW.to_vec()));
        starts = found;
    } else {
        let (found, create) = sites(&CREATE4, code, load)?;
        let mut body = CODE4.to_vec();
        body.resize(body4_size() - 4, 0);
        body.extend((create as u32 | 1).to_le_bytes());
        body.extend(MAGIC);
        at = place(code, load, body.len())?;
        out.push((at, body));
        starts = found;
    }
    for site in starts {
        out.push((site, bl(load + site, load + at)?.to_vec()));
    }
    Ok(out)
}

pub fn apply(code: &[u8], edits: &Edits) -> Res<Vec<u8>> {
    let mut out = code.to_vec();
    for (at, data) in edits {
        put(&mut out, *at, data)?;
    }
    Ok(out)
}

fn installed(code: &[u8], load: usize, gen5: bool) -> Res<bool> {
    let Some(at) = find(code, MAGIC) else {
        return Ok(false);
    };
    let size = if gen5 { CODE5.len() } else { body4_size() };
    let start = at.checked_sub(size).filter(|_| only(code, MAGIC).is_some());
    let pattern = if gen5 { &FINISH5 } else { &CREATE4 };
    match start {
        Some(start) if sites(pattern, code, load)?.1 == load + start => Ok(true),
        _ => refuse("code déjà modifié autrement"),
    }
}

pub fn store(rom: &mut Vec<u8>, code: &[u8], module: usize, edits: &Edits) -> Res<()> {
    let head = code::arm9_head(rom)?;
    let end = off_at(code, module + 0x14)?;
    if end == 0 {
        return put(rom, head.at, &apply(code, edits)?);
    }
    let size = end.checked_sub(head.load).ok_or(RomError::Truncated)?;
    let mut raw = clip(rom, head.at, head.at + size).to_vec();
    for (at, data) in edits {
        raw = match blz::patch(&raw, *at, data)? {
            Some(raw) => raw,
            None => return code::arm9_write(rom, &apply(code, edits)?, module),
        };
    }
    put(rom, head.at, &raw)
}

fn try_patch(rom: &mut Vec<u8>, key: &str) -> Res<()> {
    let gen5 = is_gen5(key);
    if !gen5 && !is_gen4(key) {
        return refuse("jeu non pris en charge");
    }
    if !nds::has_title(rom, key) {
        return refuse("la ROM ne correspond pas au jeu");
    }
    let (code, module) = code::arm9_read(rom)?;
    let load = u32_at(rom, 0x28)? as usize;
    if !installed(&code, load, gen5)? {
        let edits = edits(&code, load, gen5)?;
        store(rom, &code, module, &edits)?;
    }
    Ok(())
}

pub fn patch(rom: &mut Vec<u8>, key: &str, log: &mut Vec<String>) -> bool {
    match try_patch(rom, key) {
        Ok(()) => {
            log.push(DONE.into());
            true
        }
        Err(error) => {
            log.push(format!("Natures et talents : NON appliqués ({error})"));
            false
        }
    }
}

fn try_original(code: &[u8], load: usize, filler: &[u8], at: usize) -> Res<Option<Vec<u8>>> {
    let (starts, _) = sites(&FINISH5, code, load)?;
    let finish = bl_target(clip(code, at + 6, at + 10), load + at + 6)?;
    let gender = find(code, GENDER5_NEW).ok_or(RomError::Truncated)?;
    let mut back = vec![(at, filler.to_vec()), (gender, GENDER5.to_vec())];
    for site in starts {
        back.push((site, bl(load + site, finish)?.to_vec()));
    }
    let before = apply(code, &back)?;
    let same = apply(&before, &edits(&before, load, true)?)? == code;
    Ok(same.then_some(before))
}

pub fn original_arm9(code: &[u8], load: usize, rom_code: &[u8]) -> Vec<u8> {
    let filler = COOP_FILLER.iter().find(|(k, _)| *k == rom_code);
    restore_arm9(code, load, filler.map(|(_, filler)| &filler[..]))
}

pub fn restore_arm9(code: &[u8], load: usize, filler: Option<&[u8]>) -> Vec<u8> {
    let at = find(code, MAGIC).and_then(|at| at.checked_sub(CODE5.len()));
    let before = match (filler, at) {
        (Some(filler), Some(at)) => try_original(code, load, filler, at).ok().flatten(),
        _ => None,
    };
    before.unwrap_or_else(|| code.to_vec())
}

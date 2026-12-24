use crate::bytes::{clip, count, find_all, put};
use crate::error::{refuse, Res};
use crate::gba::{blank_runs, call_target, once, GBA};
use crate::level_cap_ds::bl;
use crate::level_cap_gb::{is_gen3, title_of};
use crate::rx::Hit;
use crate::tables::gen3::{NATURE_CALL, NATURE_HOOK, NATURE_PID, NATURE_SITE};
use std::collections::HashSet;

const MAGIC: &[u8] = b"PKLNATUR";
const CODE_ZONE: usize = 0x10_0000;

pub fn mark(nature: Option<u8>, ability: Option<u8>) -> Res<u8> {
    if nature.is_some_and(|n| n > 24) {
        return refuse("nature hors de 0 à 24");
    }
    if ability.is_some_and(|a| a > 1) {
        return refuse("talent hors de 0 à 1");
    }
    Ok(nature.map_or(0, |n| n + 1) | ability.map_or(0, |a| a + 1) << 5)
}

fn call(site: usize, reg: u8, via: usize, hook: usize) -> Res<Vec<u8>> {
    let Ok(jump) = bl(site + 4, via) else {
        return refuse("appel trop lointain");
    };
    let literal = ((GBA + hook as u32) | 1).to_le_bytes();
    let aligned = site.is_multiple_of(4);
    let mut out = vec![reg - 1, 0x1C, u8::from(aligned) + 1, 0x4B];
    out.extend(jump);
    out.extend([0x02, 0xE0]);
    let nop = [0xC0, 0x46];
    let (first, second): (&[u8], &[u8]) = if aligned {
        (&nop, &literal)
    } else {
        (&literal, &nop)
    };
    out.extend(first);
    out.extend(second);
    Ok(out)
}

fn edits(rom: &[u8]) -> Res<Vec<(usize, Vec<u8>)>> {
    let head = clip(rom, 0, CODE_ZONE);
    let old = find_all(rom, MAGIC);
    if let Some(first) = old.first() {
        let hook = (GBA + (first + MAGIC.len()) as u32) | 1;
        if old.len() != 1 || count(head, &hook.to_le_bytes()) != 4 {
            return refuse("ancien patch illisible");
        }
        return Ok(Vec::new());
    }
    let mut sites: Vec<Hit> = Vec::new();
    for hit in NATURE_SITE.all(head)? {
        if NATURE_PID.found(clip(head, hit.start.saturating_sub(6), hit.start))? {
            sites.push(hit);
        }
    }
    let regs = sites
        .iter()
        .map(|h| h.byte("reg"))
        .collect::<Res<Vec<u8>>>()?;
    let near = matches!(&sites[..], [a, .., d] if d.start - a.start <= 0x400);
    if regs != [0x21, 0x21, 0x29, 0x29] || !near {
        let found = sites.len();
        return refuse(format!(
            "création des équipes introuvable : {found} au lieu de 4"
        ));
    }
    let mut targets = HashSet::new();
    for hit in &sites {
        targets.insert(call_target(rom, hit.at("div")?)?);
    }
    let div = match (targets.len(), targets.into_iter().next()) {
        (1, Some(div)) => div,
        _ => return refuse("création des équipes inattendue"),
    };
    let zone = (div.saturating_sub(0x1000), div + 0x1000);
    let via = once(&NATURE_CALL, rom, "appel indirect", zone)?.at("g1")?;
    let code = [MAGIC, NATURE_HOOK].concat();
    let runs = blank_runs(rom).into_iter().filter(|r| r.0 >= 4096);
    let (size, start) = runs.max().unwrap_or((0, 0));
    let at = (start + 0x1003) & !3;
    if at + code.len() + 0x100 > start + size {
        return refuse("pas de place libre dans la ROM");
    }
    let mut out = vec![(at, code)];
    for (hit, reg) in sites.iter().zip(regs) {
        out.push((hit.start, call(hit.start, reg, via, at + MAGIC.len())?));
    }
    Ok(out)
}

fn try_patch(rom: &mut [u8], game: &str) -> Res<()> {
    if !is_gen3(game) {
        return refuse(format!("jeu non géré : {game}"));
    }
    if clip(rom, 0xA0, 0xAC) != title_of(game).as_bytes() {
        return refuse("la ROM n'est pas celle du jeu annoncé");
    }
    for (at, data) in edits(rom)? {
        put(rom, at, &data)?;
    }
    Ok(())
}

pub fn patch(rom: &mut [u8], game: &str, log: &mut Vec<String>) -> bool {
    match try_patch(rom, game) {
        Ok(()) => {
            log.push(crate::nature_ds::DONE.into());
            true
        }
        Err(error) => {
            log.push(format!("Natures et talents : NON appliqués ({error})"));
            false
        }
    }
}

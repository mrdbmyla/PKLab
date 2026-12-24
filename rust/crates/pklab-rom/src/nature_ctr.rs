use crate::bytes::{clip, find_all, pack32, u32_at};
use crate::ctr::code::Record;
use crate::ctr::family::Family;
use crate::error::{refuse, Res};
use crate::level_cap_ctr::branch_target;
use crate::tables::ctr::{NATURE_DRAW, NATURE_ENTRY, NATURE_PATCHED, NATURE_STORE};

const NOP: u32 = 0xE1A0_0000;
const AND_LEVEL: u32 = 0xE202_20FF;
const AND_FORM: u32 = 0xE201_10FF;

fn check(nature: Option<u8>, ability: Option<u8>) -> Res<()> {
    if nature.is_some_and(|n| n >= 25) {
        return refuse("nature entre 0 et 24");
    }
    if ability.is_some_and(|a| a > 2) {
        return refuse("talent 0, 1 ou 2 (caché)");
    }
    Ok(())
}

pub fn write6(entry: &mut [u8; 4], nature: Option<u8>, ability: Option<u8>) -> Res<()> {
    check(nature, ability)?;
    if let Some(nature) = nature {
        entry[3] = nature + 1;
    }
    if let Some(ability) = ability {
        entry[1] = entry[1] & 0x0F | (ability + 1) << 4;
    }
    Ok(())
}

pub fn write7(entry: &mut [u8; 2], nature: Option<u8>, ability: Option<u8>) -> Res<()> {
    check(nature, ability)?;
    if let Some(nature) = nature {
        entry[1] = nature;
    }
    if let Some(ability) = ability {
        entry[0] = entry[0] & 0x0F | (ability + 1) << 4;
    }
    Ok(())
}

pub fn read6(entry: &[u8; 4]) -> (Option<u8>, Option<u8>) {
    let (nature, ability) = (entry[3], entry[1] >> 4);
    let known = |value: u8, top: u8| (1..=top).contains(&value).then(|| value - 1);
    (known(nature, 25), known(ability, 3))
}

fn only(code: &[u8], words: &[u32], what: &str) -> Res<usize> {
    let hits = find_all(code, &pack32(words));
    let mut hits = hits.into_iter().filter(|at| at % 4 == 0);
    match (hits.next(), hits.next()) {
        (Some(at), None) => Ok(at),
        (None, _) => refuse(format!("{what} introuvable")),
        _ => refuse(format!("{what} ambigu")),
    }
}

fn records(code: &[u8], end: usize) -> Res<Vec<Record>> {
    if code.len() < end {
        return refuse("code du jeu trop court");
    }
    let code = clip(code, 0, end);
    let draw = only(code, NATURE_DRAW, "tirage de la nature")?;
    let entry = only(code, NATURE_ENTRY, "création du Pokémon")?;
    if !(1..0x400).contains(&draw.saturating_sub(entry)) {
        return refuse("création du Pokémon inattendue");
    }
    let mut calls = Vec::new();
    for at in (0..code.len().saturating_sub(3)).step_by(4) {
        let word = u32_at(code, at)?;
        if word >> 24 == 0xEB && branch_target(at, word) == entry as i64 {
            calls.push(at);
        }
    }
    if calls.len() != 4 {
        return refuse("lecture des équipes inattendue");
    }
    let mut out = Vec::new();
    for at in calls {
        let first = at
            .checked_sub(32)
            .ok_or(crate::error::RomError::Truncated)?;
        let before = (0..8).map(|i| u32_at(code, first + 4 * i));
        let before = before.collect::<Res<Vec<u32>>>()?;
        let level = before[..6].iter().any(|w| w & 0xFFF0_FFFF == 0xE1D0_20B2);
        if before[6..] != [AND_LEVEL, AND_FORM] || !level {
            return refuse("lecture du niveau inattendue");
        }
        out.push((at - 8, pack32(&[NOP])));
    }
    out.push((entry + 16, pack32(&[0xE202_70FF])));
    out.push((draw + NATURE_STORE, pack32(NATURE_PATCHED)));
    out.sort();
    Ok(out)
}

pub fn patch(code: &[u8], family: Family, log: &mut Vec<String>) -> Vec<Record> {
    let done = "Natures et talents des dresseurs : choisis selon le set de chaque Pokémon";
    let made = if family.is_gen6() {
        let end = family.shared().map(|s| s.text_end);
        end.and_then(|end| records(code, end))
    } else {
        Ok(Vec::new())
    };
    match made {
        Ok(out) => {
            log.push(done.into());
            out
        }
        Err(error) => {
            log.push(format!("Natures et talents : NON appliqués ({error})"));
            Vec::new()
        }
    }
}

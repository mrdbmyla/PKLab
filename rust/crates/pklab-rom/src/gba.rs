use crate::bytes::{clip, find_all, u16_at, u32_at};
use crate::error::{refuse, Res, RomError};
use crate::rx::{Hit, Pattern};
use crate::tables::gen3::CHARS;

pub const GBA: u32 = 0x0800_0000;

pub fn title(rom: &[u8]) -> String {
    let raw = clip(rom, 0xA0, 0xAC).split(|b| *b == 0).next();
    raw.unwrap_or(&[]).iter().map(|b| char::from(*b)).collect()
}

pub fn target(value: u32) -> Option<usize> {
    value.checked_sub(GBA).map(|v| v as usize)
}

pub fn pointer(rom: &[u8], at: usize) -> Res<usize> {
    target(u32_at(rom, at)?).ok_or(RomError::Truncated)
}

pub fn decode(rom: &[u8], at: usize, len: usize) -> String {
    let shown = |b: &u8| CHARS.iter().find(|(k, _)| k == b).map_or("?", |c| c.1);
    let text = clip(rom, at, at.saturating_add(len));
    text.iter().take_while(|b| **b != 0xFF).map(shown).collect()
}

pub fn known_char(b: u8) -> bool {
    CHARS.iter().any(|(k, _)| *k == b)
}

pub fn encode(text: &str) -> Vec<u8> {
    let code = |c: char| {
        let same = |shown: &str| shown.chars().eq([c]);
        CHARS.iter().find(|(_, s)| same(s)).map(|(k, _)| *k)
    };
    text.chars().filter_map(code).collect()
}

pub fn blank_runs(rom: &[u8]) -> Vec<(usize, usize)> {
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(step) = rom.get(at..).and_then(|z| memchr::memchr(0xFF, z)) {
        let start = at + step;
        let size = rom[start..].iter().take_while(|b| **b == 0xFF).count();
        out.push((size, start));
        at = start + size;
    }
    out
}

pub fn once<'a>(
    pattern: &Pattern,
    rom: &'a [u8],
    what: &str,
    zone: (usize, usize),
) -> Res<Hit<'a>> {
    let mut hits = pattern.within(rom, zone.0, zone.1)?;
    match (hits.len(), hits.pop()) {
        (1, Some(hit)) => Ok(hit),
        (n, _) => refuse(format!("{what} introuvable : {n} au lieu de 1")),
    }
}

pub fn once_bytes(pattern: &[u8], rom: &[u8], what: &str) -> Res<usize> {
    match find_all(rom, pattern)[..] {
        [at] => Ok(at),
        ref hits => refuse(format!("{what} introuvable : {} au lieu de 1", hits.len())),
    }
}

pub fn call_target(rom: &[u8], at: usize) -> Res<usize> {
    if u16_at(rom, at)? >> 11 != 0x1E || u16_at(rom, at + 2)? >> 11 != 0x1F {
        return refuse("appel inattendu");
    }
    crate::level_cap_ds::bl_target(crate::bytes::part(rom, at, 4)?, at)
}

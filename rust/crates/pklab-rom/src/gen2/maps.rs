use super::data::{pointer, shown, BANK, END};
use crate::bytes::{part, u16_at, u8_at};
use crate::error::Res;
use std::collections::HashMap;

pub type Zone = (u8, u8);

const GROUPS: usize = 26;
const SMALL: &[&str] = &[
    "de", "du", "des", "la", "le", "les", "en", "sur", "et", "au", "aux",
];
const FIRST_LANDMARKS: &[(usize, [u8; 2])] = &[
    (0, [0x00, 0x00]),
    (4, [0x94, 0x74]),
    (8, [0x88, 0x74]),
    (12, [0x6C, 0x74]),
    (16, [0x6C, 0x60]),
];

pub const GRASS: usize = 47;
pub const WATER: usize = 9;

fn zone_fits(raw: &[u8]) -> bool {
    (1..=GROUPS as u8).contains(&raw[0]) && (1..=120).contains(&raw[1])
}

fn mons_fit(raw: &[u8]) -> bool {
    raw.as_chunks::<2>()
        .0
        .iter()
        .all(|m| (1..=100).contains(&m[0]) && (1..=251).contains(&m[1]))
}

fn valid(rom: &[u8], at: usize, size: usize) -> bool {
    let head = if size == GRASS { 5 } else { 3 };
    part(rom, at, size).is_ok_and(|raw| {
        zone_fits(raw) && raw[2..head].iter().all(|r| *r <= 100) && mons_fit(&raw[head..])
    })
}

pub fn entries(rom: &[u8], size: usize) -> Vec<usize> {
    let (mut out, mut at) = (Vec::new(), 0);
    while at < rom.len() {
        let count = (0..)
            .take_while(|k| valid(rom, at + size * k, size))
            .count();
        let end = at + size * count;
        if count >= 4 && rom.get(end) == Some(&0xFF) {
            out.extend((0..count).map(|k| at + size * k));
            at = end;
        }
        at += 1;
    }
    out
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    let first = chars.next().into_iter().flat_map(char::to_uppercase);
    first.chain(chars).collect()
}

fn title(text: &str) -> String {
    let lower = text.to_lowercase();
    let words = lower.split_whitespace().enumerate().map(|(i, word)| {
        if i > 0 && SMALL.contains(&word) {
            word.to_string()
        } else if word.starts_with("s.s.") || word.starts_with("c.") {
            word.to_uppercase()
        } else {
            let parts: Vec<String> = word.split('-').map(capital).collect();
            parts.join("-")
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

fn string_at(rom: &[u8], at: usize) -> String {
    let raw = rom.get(at..).unwrap_or(&[]).iter();
    let text: String = raw
        .take_while(|b| **b != END)
        .take(40)
        .map(|b| shown(*b).unwrap_or(" "))
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn landmarks(rom: &[u8]) -> Res<HashMap<u8, String>> {
    let mut names = HashMap::new();
    let first = |w: &[u8]| {
        FIRST_LANDMARKS
            .iter()
            .all(|(at, b)| w[*at..at + 2] == b[..])
    };
    let Some(at) = rom.windows(18).position(first) else {
        return Ok(names);
    };
    for i in 1..120_u8 {
        let Some(place) = pointer(rom, at / BANK, at + 4 * usize::from(i) + 2)? else {
            break;
        };
        let name = string_at(rom, place);
        if name.is_empty() {
            break;
        }
        names.insert(i, title(&name));
    }
    Ok(names)
}

fn group_pointers(rom: &[u8], at: usize) -> Option<Vec<usize>> {
    let first = usize::from(u16_at(rom, at).ok()?);
    if first != at % BANK + BANK + 2 * GROUPS {
        return None;
    }
    let read = |k: usize| u16_at(rom, at + 2 * k).ok().map(usize::from);
    let all: Vec<usize> = (0..GROUPS).map(read).collect::<Option<_>>()?;
    let fits = all.iter().all(|p| (BANK..2 * BANK).contains(p))
        && all
            .windows(2)
            .all(|w| w[1] > w[0] && (w[1] - w[0]) % 9 == 0);
    fits.then_some(all)
}

fn last_count(rom: &[u8], start: usize) -> usize {
    let fits = |k: &usize| {
        part(rom, start + 9 * k, 9)
            .is_ok_and(|h| (1..0x80).contains(&h[0]) && h[1] < 0x30 && (0x40..0x80).contains(&h[4]))
    };
    (0..40).take_while(fits).count()
}

fn map_landmarks(rom: &[u8]) -> Res<HashMap<Zone, u8>> {
    let mut out = HashMap::new();
    let mut places = 0..rom.len().saturating_sub(2 * GROUPS);
    let Some((at, groups)) = places.find_map(|at| Some((at, group_pointers(rom, at)?))) else {
        return Ok(out);
    };
    for (g, first) in groups.iter().enumerate() {
        let start = at / BANK * BANK + first - BANK;
        let count = match groups.get(g + 1) {
            Some(next) => (next - first) / 9,
            None => last_count(rom, start),
        };
        for n in 0..count {
            let zone = (g as u8 + 1, (n + 1).min(255) as u8);
            out.insert(zone, u8_at(rom, start + 9 * n + 5)?);
        }
    }
    Ok(out)
}

pub fn zone_names(rom: &[u8]) -> Res<HashMap<Zone, String>> {
    let names = landmarks(rom)?;
    let zones = map_landmarks(rom)?.into_iter();
    Ok(zones
        .filter_map(|(zone, mark)| Some((zone, names.get(&mark)?.clone())))
        .collect())
}

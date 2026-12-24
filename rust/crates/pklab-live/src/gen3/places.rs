use super::wild::ROM_BASE;
use super::Game;
use crate::bytes::{find, u32_at};
use crate::tables::{BUILDINGS, ELITE};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

const SMALL_WORDS: [&str; 14] = [
    "de", "du", "des", "la", "le", "les", "en", "sur", "sous", "et", "au", "aux", "of", "the",
];
const KEPT_UPPER: [&str; 5] = ["SARL", "SA", "PC", "CT", "TV"];
const PLACE_KINDS: [&str; 8] = [
    "CITY", "TOWN", "ROUTE", "ISLAND", "AREA", "PLATEAU", "VILLAGE", "LEAGUE",
];
const LANGUAGE: usize = 0xAF;
const TEXT_SIZE: usize = 64;

pub(super) struct Names {
    pub names: Vec<String>,
    pub french: bool,
}

type Building = (Option<Regex>, &'static str, &'static str);

static KINDS: LazyLock<Vec<Building>> = LazyLock::new(|| {
    let kinds = BUILDINGS.iter();
    kinds
        .map(|(pattern, fr, en)| (Regex::new(pattern).ok(), *fr, *en))
        .collect()
});

fn is_initials(part: &str) -> bool {
    let (pairs, rest) = part.as_bytes().as_chunks::<2>();
    let initial = |pair: &[u8; 2]| pair[0].is_ascii_uppercase() && pair[1] == b'.';
    !pairs.is_empty() && rest.is_empty() && pairs.iter().all(initial)
}

fn split(text: &str, cut: impl Fn(char, char, Option<char>) -> bool, mark: char) -> String {
    let mut out = String::new();
    let mut before = None;
    let mut chars = text.chars().peekable();
    while let Some(glyph) = chars.next() {
        if before.is_some_and(|before| cut(before, glyph, chars.peek().copied())) {
            out.push(mark);
        }
        out.push(glyph);
        before = Some(glyph);
    }
    out
}

pub(super) fn folder_names(symbol: &str) -> Vec<String> {
    let short: String = symbol.chars().skip("gTileset_".len()).collect();
    let mut plain = String::new();
    for glyph in short.chars() {
        if glyph.is_uppercase() {
            plain.push('_');
        }
        plain.extend(glyph.to_lowercase());
    }
    let word = |a: char, b: char, c: Option<char>| {
        let capital = b.is_ascii_uppercase();
        let after_small = a.is_ascii_lowercase() || a.is_ascii_digit();
        let last_capital = a.is_ascii_uppercase() && c.is_some_and(|c| c.is_ascii_lowercase());
        capital && (after_small || last_capital)
    };
    let words = split(&short, word, '_').to_lowercase();
    let words = split(
        &words,
        |a, b, _| a.is_ascii_lowercase() && b.is_ascii_digit(),
        '_',
    );
    let base = words.replacen("secret_base_", "secret_base/", 1);
    let mut out: Vec<String> = vec![];
    for name in [words, base, plain.trim_start_matches('_').into()] {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

pub fn display_name(internal: &str) -> String {
    let spaced = internal.replace('_', " ");
    let small = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let spaced = split(&spaced, |a, b, _| small(a) && b.is_ascii_uppercase(), ' ');
    split(
        &spaced,
        |a, b, _| a.is_ascii_alphabetic() && b.is_ascii_digit(),
        ' ',
    )
}

fn interior(french: bool) -> &'static str {
    if french {
        "intérieur"
    } else {
        "interior"
    }
}

fn floor(header: &str, french: bool) -> String {
    let pick = |fr: &str, en: &str| if french { fr } else { en }.to_string();
    if header.contains("ELEVATOR") {
        return pick("ascenseur", "elevator");
    }
    if header.contains("ROOF") {
        return pick("toit", "roof");
    }
    if header.contains("BASEMENT") {
        return pick("sous-sol", "basement");
    }
    let found = Regex::new(r"_(B?)([0-9]+)F(?:_|$)")
        .ok()
        .and_then(|pattern| pattern.captures(header));
    let Some((_, [below, number])) = found.map(|found| found.extract()) else {
        return String::new();
    };
    let Ok(number) = number.parse::<u64>() else {
        return String::new();
    };
    match (below.is_empty(), french, number) {
        (false, true, 0 | 1) => "sous-sol".into(),
        (false, true, _) => format!("sous-sol {number}"),
        (false, false, _) => format!("B{number}F"),
        (true, _, 0 | 1) => String::new(),
        (true, true, 2) => "1er étage".into(),
        (true, true, _) => format!("{}e étage", number - 1),
        (true, false, _) => format!("{number}F"),
    }
}

fn elite_label(label: &str, header: &str) -> String {
    let who = ELITE.iter().find(|(key, _)| {
        header.contains(&format!("_{key}_ROOM")) || header.contains(&format!("_{key}S_ROOM"))
    });
    let (key, french) = who.copied().unwrap_or_default();
    let mut english = key.to_lowercase();
    if let Some(first) = english.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let label = label.replace("{e4_en}", &english).replace("{e4}", french);
    Regex::new(r"\bde ([AEIOUÉ])").map_or(label.clone(), |pattern| {
        pattern.replace_all(&label, "d'$1").into_owned()
    })
}

pub fn building_label(header: &str, french: bool) -> (String, String) {
    let floor = floor(header, french);
    let known = !header.contains("UNUSED") && !header.contains("UNKNOWN");
    let is_kind = |(pattern, _, _): &&Building| {
        let pattern = pattern.as_ref();
        known && pattern.is_some_and(|pattern| pattern.is_match(header))
    };
    let Some((_, fr, en)) = KINDS.iter().find(is_kind) else {
        return (interior(french).into(), floor);
    };
    let label = if french { fr } else { en };
    let label = if label.contains("{e4") {
        elite_label(label, header)
    } else {
        label.to_string()
    };
    let repeated = label.to_lowercase().contains(&floor.to_lowercase());
    (label, if repeated { String::new() } else { floor })
}

fn nice_case(name: &str) -> String {
    let letters = || name.chars().filter(char::is_ascii_alphabetic);
    if letters().next().is_none() || !letters().all(|c| c.is_ascii_uppercase()) {
        return name.into();
    }
    let mut parts = vec![String::new()];
    for glyph in name.chars() {
        if matches!(glyph, ' ' | '-' | '\'' | '’') {
            parts.extend([glyph.to_string(), String::new()]);
        } else if let Some(last) = parts.last_mut() {
            last.push(glyph);
        }
    }
    let parts = parts.iter().enumerate().map(|(i, part)| {
        let lower = part.to_lowercase();
        if is_initials(part) || KEPT_UPPER.contains(&part.as_str()) {
            part.clone()
        } else if i > 0 && SMALL_WORDS.contains(&lower.as_str()) {
            lower
        } else {
            let mut chars = part.chars();
            let first: String = chars.next().into_iter().collect();
            first + &chars.as_str().to_lowercase()
        }
    });
    parts.collect()
}

pub(super) fn charmap(text: &str) -> HashMap<u8, char> {
    let mut out = HashMap::new();
    let Ok(pattern) = Regex::new(r"^'(.)'\s*=\s*([0-9A-Fa-f]{2})\s*$") else {
        return out;
    };
    for line in text.lines() {
        let Some((_, [glyph, code])) = pattern.captures(line).map(|found| found.extract()) else {
            continue;
        };
        if let (Some(glyph), Ok(code)) = (glyph.chars().next(), u8::from_str_radix(code, 16)) {
            out.entry(code).or_insert(glyph);
        }
    }
    out
}

fn offset(rom: &[u8], pointer: u32) -> Option<usize> {
    let at = usize::try_from(pointer.checked_sub(ROM_BASE)?).ok()?;
    (at < rom.len()).then_some(at)
}

fn text_at(rom: &[u8], at: usize, glyphs: &HashMap<u8, char>) -> String {
    const END: u8 = 0xFF;
    const CONTROL: u8 = 0xFC;
    let raw = rom.get(at..).unwrap_or_default().iter().take(TEXT_SIZE);
    let text = raw.take_while(|byte| **byte != END).filter_map(|byte| {
        if *byte == CONTROL {
            Some(' ')
        } else {
            glyphs.get(byte).copied()
        }
    });
    let text: String = text.collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn number(section: &Value, key: &str) -> Option<u8> {
    section
        .get(key)
        .map_or(Some(0), |value| value.as_u64()?.try_into().ok())
}

fn wide(section: &Value, key: &str) -> Option<[u8; 2]> {
    let value = section
        .get(key)
        .map_or(Some(0), |value| value.as_u64()?.try_into().ok());
    value.map(u16::to_le_bytes)
}

fn corners(section: &Value) -> Option<[u8; 4]> {
    let read = |key| number(section, key);
    Some([read("x")?, read("y")?, read("width")?, read("height")?])
}

fn aligned(rom: &[u8], needle: &[u8], mut test: impl FnMut(usize) -> bool) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = find(rom, needle, from) {
        if at % 4 == 0 && test(at) {
            return Some(at);
        }
        from = at + needle.len();
    }
    None
}

fn kanto_names(rom: &[u8], sections: &[Value], glyphs: &HashMap<u8, char>) -> Option<Vec<String>> {
    let start = sections
        .iter()
        .position(|section| section.get("name").is_some())?;
    let named = sections.get(start..)?;
    let mut needle = vec![];
    for section in named.iter().take(10) {
        needle.extend(wide(section, "x")?);
        needle.extend(wide(section, "y")?);
    }
    let mut names = vec![String::new(); start];
    let Some(table) = aligned(rom, &needle, |_| true) else {
        return Some(names);
    };
    let table = table.checked_sub(4 * named.len())?;
    let pointers: Option<Vec<u32>> = (0..named.len())
        .map(|i| u32_at(rom, table + 4 * i))
        .collect();
    let places: Option<Vec<usize>> = pointers?
        .into_iter()
        .map(|pointer| offset(rom, pointer))
        .collect();
    let read = |at| text_at(rom, at, glyphs);
    match places {
        Some(places) => names.extend(places.into_iter().map(read)),
        None => names.resize(sections.len(), String::new()),
    }
    Some(names)
}

fn hoenn_names(rom: &[u8], sections: &[Value], glyphs: &HashMap<u8, char>) -> Option<Vec<String>> {
    let first: Option<Vec<[u8; 4]>> = sections.iter().take(12).map(corners).collect();
    let first = first?;
    let is_table = |table: usize| {
        first.iter().enumerate().all(|(i, corners)| {
            let at = table + 8 * i;
            let pointer = u32_at(rom, at + 4).and_then(|pointer| offset(rom, pointer));
            rom.get(at..at + 4) == Some(corners) && pointer.is_some()
        })
    };
    let Some(table) = aligned(rom, first.first()?, is_table) else {
        return Some(vec![String::new(); sections.len()]);
    };
    let names = (0..sections.len()).map(|i| {
        let pointer = u32_at(rom, table + 8 * i + 4)?;
        let at = offset(rom, pointer);
        Some(at.map_or_else(String::new, |at| text_at(rom, at, glyphs)))
    });
    names.collect()
}

pub(super) fn read_names(
    game: Game,
    rom: &[u8],
    sections: &[Value],
    glyphs: &HashMap<u8, char>,
) -> Option<Names> {
    let names = match game {
        Game::FireRed | Game::LeafGreen => kanto_names(rom, sections, glyphs),
        _ => hoenn_names(rom, sections, glyphs),
    }?;
    names.iter().any(|name| !name.is_empty()).then(|| Names {
        names: names.iter().map(|name| nice_case(name)).collect(),
        french: rom.get(LANGUAGE) == Some(&b'F'),
    })
}

pub(super) fn zone_name(
    found: Option<&Names>,
    sections: &[Value],
    map: &Value,
    map_name: &str,
) -> Option<String> {
    let found = found?;
    let section = match map.get("region_map_section") {
        Some(section) => section.as_str()?,
        None => "",
    };
    let mut ids = sections.iter().map(|known| known.get("id"));
    let at = ids.position(|id| id.and_then(Value::as_str) == Some(section))?;
    let place = found.names.get(at)?;
    let indoor = map.get("map_type").and_then(Value::as_str) == Some("MAP_TYPE_INDOOR");
    if !indoor {
        return (!place.is_empty()).then(|| place.clone());
    }
    let header = split(
        map_name,
        |a, b, _| a.is_ascii_lowercase() && (b.is_ascii_uppercase() || b.is_ascii_digit()),
        '_',
    );
    let (label, floor) = building_label(&header.to_uppercase(), found.french);
    let generic = label == interior(found.french);
    if place.is_empty() {
        return (!generic).then_some(label);
    }
    let with_floor = || {
        if floor.is_empty() {
            place.clone()
        } else {
            format!("{place} · {floor}")
        }
    };
    if generic {
        return Some(with_floor());
    }
    if section == "MAPSEC_SPECIAL_AREA" {
        return Some(label);
    }
    let mut kinds = PLACE_KINDS.iter();
    let repeated = place.to_lowercase().contains(&label.to_lowercase());
    if !kinds.any(|kind| section.contains(kind)) || repeated {
        return Some(with_floor());
    }
    let floor = if floor.is_empty() {
        floor
    } else {
        format!(" ({floor})")
    };
    Some(format!("{place} · {label}{floor}"))
}

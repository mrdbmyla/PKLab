use crate::bytes::{pack16, words, View};
use crate::data;
use crate::error::{Error, Result};
use crate::tables;
use unicode_normalization::UnicodeNormalization;

pub const GEN2_END: u8 = 0x50;
pub const GEN2_NAME: usize = 11;
const GEN3_END: u8 = 0xFF;

fn glyph(table: &'static [(u8, &'static str)], code: u8) -> &'static str {
    table
        .iter()
        .find(|(known, _)| *known == code)
        .map_or("?", |(_, glyph)| glyph)
}

fn code(table: &[(u8, &str)], wanted: char) -> Option<u8> {
    table
        .iter()
        .rev()
        .find(|(_, glyph)| {
            let mut chars = glyph.chars();
            chars.next() == Some(wanted) && chars.next().is_none()
        })
        .map(|(code, _)| *code)
}

fn decode8(table: &'static [(u8, &'static str)], end: u8, raw: &[u8]) -> String {
    raw.iter()
        .take_while(|byte| **byte != end)
        .map(|byte| glyph(table, *byte))
        .collect()
}

pub fn gen2(raw: &[u8]) -> String {
    decode8(tables::GEN2_CHARS, GEN2_END, raw)
}

pub fn gen3(raw: &[u8]) -> String {
    decode8(tables::GEN3_CHARS, GEN3_END, raw)
}

pub fn gen4(raw: &[u8]) -> String {
    words(raw)
        .take_while(|unit| *unit != 0xFFFF)
        .map(|unit| data::gen4_char(unit).unwrap_or('?'))
        .filter(|glyph| *glyph != '{')
        .collect()
}

pub fn gen5(raw: &[u8]) -> String {
    let units = words(raw)
        .take_while(|unit| *unit != 0xFFFF && *unit != 0)
        .filter(|unit| *unit != u16::from(b'{'));
    char::decode_utf16(units)
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

pub fn gen45(raw: &[u8], gen: u8) -> String {
    if gen == 4 {
        gen4(raw)
    } else {
        gen5(raw)
    }
}

pub fn gen6(raw: &[u8]) -> String {
    let mut out: String = char::decode_utf16(words(raw))
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    if raw.len() % 2 == 1 {
        out.push(char::REPLACEMENT_CHARACTER);
    }
    out.split('\0').next().unwrap_or_default().to_string()
}

fn plain_upper(name: &str) -> String {
    name.nfd().collect::<String>().to_uppercase()
}

fn padded(mut bytes: Vec<u8>, keep: usize, size: usize, end: u8) -> Vec<u8> {
    bytes.truncate(keep);
    bytes.resize(size, end);
    bytes
}

pub fn encode_gen2(name: &str) -> Vec<u8> {
    let codes = plain_upper(name)
        .chars()
        .filter_map(|glyph| code(tables::GEN2_CHARS, glyph))
        .collect();
    padded(codes, GEN2_NAME - 1, GEN2_NAME, GEN2_END)
}

pub fn encode_gen3(name: &str) -> Vec<u8> {
    let codes = plain_upper(name)
        .chars()
        .filter_map(|glyph| code(tables::GEN3_CHARS, glyph))
        .collect();
    padded(codes, 10, 10, GEN3_END)
}

pub fn encode_codes(codes: &[u16]) -> Vec<u8> {
    let mut codes: Vec<u16> = codes.iter().copied().take(10).collect();
    codes.push(0xFFFF);
    codes.resize(11, 0);
    pack16(&codes)
}

pub fn encode_gen4(name: &str) -> Vec<u8> {
    let codes: Vec<u16> = plain_upper(name)
        .chars()
        .filter_map(data::gen4_code)
        .collect();
    encode_codes(&codes)
}

pub fn encode_gen5(name: &str) -> Vec<u8> {
    let codes: Vec<u16> = name.encode_utf16().collect();
    encode_codes(&codes)
}

pub fn encode_gen6(name: &str) -> Vec<u8> {
    let mut units: Vec<u16> = name
        .chars()
        .take(12)
        .collect::<String>()
        .encode_utf16()
        .collect();
    units.resize(13.max(units.len()), 0);
    pack16(&units)
}

pub fn encode_name(gen: u8, name: &str) -> Vec<u8> {
    match gen {
        2 => encode_gen2(name),
        3 => encode_gen3(name),
        4 => encode_gen4(name),
        5 => encode_gen5(name),
        _ => encode_gen6(name),
    }
}

pub fn casefold(text: &str) -> String {
    let mut out = String::new();
    for glyph in text.chars() {
        let folded = u16::try_from(u32::from(glyph)).ok().and_then(|code| {
            tables::CASEFOLD
                .binary_search_by_key(&code, |(known, _)| *known)
                .ok()
                .and_then(|at| tables::CASEFOLD.get(at))
        });
        match folded {
            Some((_, folded)) => out.push_str(folded),
            None => out.extend(glyph.to_lowercase()),
        }
    }
    out
}

fn printable(glyph: char) -> bool {
    u16::try_from(u32::from(glyph)).is_ok_and(|code| {
        code != 0xFFFF
            && !tables::NOT_PRINTABLE
                .iter()
                .any(|(first, last)| (*first..=*last).contains(&code))
    })
}

fn python_space(glyph: char) -> bool {
    glyph.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&glyph)
}

pub fn encode_nickname(gen: u8, name: &str) -> Result<Vec<u8>> {
    let unsupported = || Error::value("Caractère non pris en charge dans ce surnom");
    let size = if gen >= 6 { 12 } else { 10 };
    let name: String = name.trim_matches(python_space).nfc().collect();
    if !(1..=size).contains(&name.chars().count()) {
        return Err(Error::value(format!("Surnom : 1 à {size} caractères")));
    }
    let bytes = |table, end: u8, size| {
        let codes: Option<Vec<u8>> = name
            .chars()
            .map(|glyph| code(table, glyph).filter(|code| *code != end))
            .collect();
        Ok(padded(codes.ok_or_else(unsupported)?, size, size, end))
    };
    match gen {
        2 => bytes(tables::GEN2_CHARS, GEN2_END, GEN2_NAME),
        3 => bytes(tables::GEN3_CHARS, GEN3_END, 10),
        4 => {
            let codes: Option<Vec<u16>> = name.chars().map(data::gen4_code).collect();
            Ok(encode_codes(&codes.ok_or_else(unsupported)?))
        }
        _ if !name.chars().all(printable) => Err(unsupported()),
        5 => Ok(encode_gen5(&name)),
        _ => Ok(encode_gen6(&name)),
    }
}

pub fn first_part(raw: &[u8], end: u8) -> &[u8] {
    let stop = raw.iter().position(|byte| *byte == end);
    raw.part(0, stop.unwrap_or(raw.len()))
}

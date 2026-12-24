use super::ram::{in_ram, View};
use super::rom::text_units;
use crate::bytes::{u16_at, u32_at};
use pklab_save::text::casefold;
use regex::Regex;
use std::sync::LazyLock;

const VIEW: &[u8] = b"btlv_core.c\0";
const TEXT_AT: u32 = 0xC4;
const CAPACITY: u16 = 0x300;
const MAGIC: u32 = 0xB6F8_D2EC;
const END: u16 = 0xFFFF;
const LINE: u16 = 0xFFFE;
const COMMAND: u16 = 0xF000;
const NAME: u16 = 0x0102;
const LAST_WORD: u16 = 0x0200;
const SENT_OUT: std::ops::Range<usize> = 14..21;
const NAMES_SENT_OUT: [usize; 7] = [1, 2, 3, 1, 2, 3, 1];
const CHOICES: [usize; 2] = [69, 70];

static FRENCH: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let pattern = r"(?i)^(?:(?:un|une) )?(.+?) (?:va être|est|sont) envoyée?s? par\b";
    Regex::new(pattern).ok()
});

pub fn is_space(glyph: char) -> bool {
    glyph.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&glyph)
}

fn squeezed(units: Vec<u16>) -> String {
    let text = String::from_utf16_lossy(&units);
    let words = text.split(is_space).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

pub fn shown_at(view: View, core: u32) -> Option<String> {
    if view.bytes(core, VIEW.len()).ok()? != VIEW {
        return None;
    }
    let at = view.u32(core.wrapping_add(TEXT_AT)).ok()?;
    if !in_ram(at) || !at.is_multiple_of(4) {
        return None;
    }
    let [sizes, magic] = view.words(at).ok()?;
    let (capacity, length) = (sizes as u16, (sizes >> 16) as usize);
    if capacity != CAPACITY || magic != MAGIC || length >= usize::from(capacity) {
        return None;
    }
    let raw = view.bytes(at.wrapping_add(8), 2 * (length + 1)).ok()?;
    let unit = |i: usize| u16_at(raw, 2 * i);
    if unit(length)? != END {
        return None;
    }
    let (mut text, mut i) = (vec![], 0);
    while i < length {
        let found = unit(i)?;
        if found == COMMAND {
            if i + 2 >= length {
                return None;
            }
            i += 3 + usize::from(unit(i + 2)?);
        } else {
            text.push(if found == LINE { 0x20 } else { found });
            i += 1;
        }
    }
    Some(squeezed(text))
}

pub fn find(view: View) -> Option<(u32, String)> {
    let first = u32_at(VIEW, 0)?;
    let mut places = view.addresses_of(first);
    places.find_map(|core| Some((core, shown_at(view, core)?)))
}

#[derive(Debug, Default)]
pub struct Texts {
    pub(super) send_out: Vec<Regex>,
    pub(super) choices: Vec<Regex>,
}

fn pattern(units: &[u16], with_names: bool) -> Option<Option<Regex>> {
    let (mut parts, mut i) = (vec![], 0);
    while let Some(unit) = units.get(i) {
        i += 1;
        match *unit {
            END => break,
            COMMAND => {
                let (kind, count) = (*units.get(i)?, *units.get(i + 1)?);
                i += 2 + usize::from(count);
                if count != 0 && kind < LAST_WORD {
                    parts.push(if with_names && kind == NAME { 2 } else { 1 });
                }
            }
            LINE => parts.push(0x20),
            unit => parts.push(unit),
        }
    }
    let text = squeezed(parts);
    if !text.chars().any(char::is_alphabetic) || (with_names && !text.contains('\u{2}')) {
        return Some(None);
    }
    let text = regex::escape(&text)
        .replace('\u{1}', ".+?")
        .replace('\u{2}', "(.+?)");
    Some(Regex::new(&format!(r"(?i)^(?:{text})\z")).ok())
}

fn add_new(known: &mut Vec<Regex>, pattern: Regex) {
    if known.iter().all(|other| other.as_str() != pattern.as_str()) {
        known.push(pattern);
    }
}

impl Texts {
    pub fn read(banks: &[Vec<u8>]) -> Self {
        let mut out = Self::default();
        for bank in banks {
            if out.add(bank).is_none() {
                break;
            }
        }
        out
    }

    fn add(&mut self, bank: &[u8]) -> Option<()> {
        if bank.len() < 16 || usize::from(u16_at(bank, 2)?) <= CHOICES[1] {
            return Some(());
        }
        let block = u32_at(bank, 12)? as usize;
        let read =
            |index: usize, with_names: bool| pattern(&text_units(bank, block, index)?, with_names);
        let found: Option<Vec<_>> = SENT_OUT.map(|index| read(index, true)).collect();
        let found = found?;
        let names = found.iter().map(|pattern| {
            let pattern = pattern.as_ref();
            pattern.map_or(0, |pattern| pattern.captures_len() - 1)
        });
        if !names.eq(NAMES_SENT_OUT) {
            return Some(());
        }
        for pattern in found.into_iter().flatten() {
            add_new(&mut self.send_out, pattern);
        }
        for index in CHOICES {
            if let Some(pattern) = read(index, false)? {
                add_new(&mut self.choices, pattern);
            }
        }
        Some(())
    }

    pub(super) fn is_choice(&self, text: &str, french: bool) -> bool {
        self.choices.iter().any(|pattern| pattern.is_match(text))
            || (french && casefold(text).starts_with("que doit faire "))
    }

    pub(super) fn sent_out(&self, text: &str, french: bool) -> Vec<String> {
        if french {
            let found = FRENCH.as_ref().and_then(|pattern| pattern.captures(text));
            let names = found.and_then(|found| Some(casefold(found.get(1)?.as_str())));
            let names = names.iter().flat_map(|names| names.split(", "));
            let names = names.flat_map(|names| names.split(" et ")).map(|name| {
                let bare = name.strip_prefix("un ").or(name.strip_prefix("une "));
                bare.unwrap_or(name).trim_matches(is_space).to_string()
            });
            return names.collect();
        }
        let found = self
            .send_out
            .iter()
            .find_map(|pattern| pattern.captures(text));
        let names = found
            .iter()
            .flat_map(|found| found.iter().skip(1).flatten());
        names.map(|name| name.as_str().to_string()).collect()
    }
}

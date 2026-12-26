use super::battle::POINTERS;
use super::memory::{block, exactly, word, Memory};
use crate::bytes::{u16_at, u32_at};
use pklab_save::pk::{pk6_decrypt, pk6_sum_ok, PK6_BOX};

const AREA: std::ops::Range<u32> = 0x0814_0000..0x0818_0000;
const CHUNK: usize = 32 * 1024;
const CAPACITY: u16 = 0x640;
const WORDS: u32 = 8;
const WORD_SIZE: u32 = 12;
const LONGEST_NAME: u16 = 0x40;
const COMMAND: u16 = 0x10;
const POKEMON: u16 = 0x0102;
const TRAINERS: [u16; 2] = [0x010E, 0x019E];
const SENT: u16 = 2;
const NICKNAME: usize = 0x40;
const NICKNAME_SIZE: usize = 12;

type Name = Vec<u16>;

fn pointer(raw: &[u8], at: usize) -> Option<u32> {
    u32_at(raw, at).filter(|at| POINTERS.contains(at))
}

fn units(raw: &[u8]) -> Vec<u16> {
    let units = raw.as_chunks().0.iter();
    units.map(|unit| u16::from_le_bytes(*unit)).collect()
}

fn text(memory: &mut dyn Memory, at: u32, most: u16) -> Option<Vec<u16>> {
    let head = block(memory, at, 16)?;
    let (from, capacity) = (pointer(&head, 4)?, u16_at(&head, 8)?);
    let length = u16_at(&head, 10).filter(|length| *length <= capacity)?;
    if capacity == 0 || capacity > most {
        return None;
    }
    Some(units(&block(memory, from, 2 * usize::from(length))?))
}

fn announces(message: &[u16]) -> bool {
    let (mut pokemon, mut trainer) = (vec![], false);
    let mut rest = message;
    while let Some((unit, after)) = rest.split_first() {
        rest = after;
        if *unit != COMMAND {
            continue;
        }
        let Some((count, after)) = rest.split_first() else {
            return false;
        };
        let Some((command, after)) = after.split_at_checked(usize::from(*count)) else {
            return false;
        };
        rest = after;
        if let [kind, word, ..] = command {
            if *kind == POKEMON {
                pokemon.push(*word);
            }
            trainer |= TRAINERS.contains(kind) && *word == 0;
        }
    }
    trainer && pokemon == [SENT]
}

pub(super) fn sent(memory: &mut dyn Memory, table: u32, at: u32) -> Option<Option<Name>> {
    let raw = block(memory, at, 12)?;
    if u32_at(&raw, 0)? != table - 4 {
        return None;
    }
    let words = block(memory, pointer(&raw, 4)?, 12)?;
    let list = pointer(&words, 8).filter(|_| u32_at(&words, 4) == Some(WORDS))?;
    if !announces(&text(memory, pointer(&raw, 8)?, CAPACITY)?) {
        return Some(None);
    }
    let place = word(memory, list + u32::from(SENT) * WORD_SIZE);
    let place = Some(place).filter(|at| POINTERS.contains(at))?;
    Some(text(memory, place, LONGEST_NAME))
}

pub(super) fn find(memory: &mut dyn Memory, table: u32) -> Option<u32> {
    let spans: Vec<_> = AREA.step_by(CHUNK).map(|at| (at, CHUNK)).collect();
    let raws: Vec<_> = exactly(memory, &spans).collect();
    let mut places = vec![];
    for ((start, _), raw) in spans.iter().zip(raws) {
        let raw = raw.unwrap_or_default();
        let words = raw.as_chunks().0.iter().zip((*start..).step_by(4));
        let same = words.filter(|(word, _)| u32::from_le_bytes(**word) == table - 4);
        places.extend(same.map(|(_, at)| at));
    }
    places
        .into_iter()
        .find(|at| sent(memory, table, *at).is_some())
}

pub(super) fn nickname(memory: &mut dyn Memory, place: u32) -> Option<Name> {
    let holder = Some(word(memory, place)).filter(|at| POINTERS.contains(at))?;
    let stored = Some(word(memory, holder + 4)).filter(|at| POINTERS.contains(at))?;
    let pk = pk6_decrypt(&block(memory, stored, PK6_BOX)?);
    if !pk6_sum_ok(&pk) {
        return None;
    }
    let raw = pk.get(NICKNAME..NICKNAME + 2 * NICKNAME_SIZE)?;
    let name = units(raw).into_iter().take_while(|unit| *unit != 0);
    Some(name.collect())
}

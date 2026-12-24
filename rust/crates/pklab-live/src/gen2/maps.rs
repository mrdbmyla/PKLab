use crate::bytes::{array, find_masked, u16_at};
use crate::maps::{rows, NameOf, Slot, Stamp};
use pklab_save::text;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

const GRASS_RATES: [u8; 7] = [30, 30, 20, 10, 5, 4, 1];
const WATER_RATES: [u8; 3] = [60, 30, 10];
const TIMES: [&str; 3] = ["matin", "jour", "nuit"];
const GROUPS: usize = 26;
const BANK: usize = 0x4000;
const GRASS_SIZE: usize = 47;
const WATER_SIZE: usize = 9;
const HEADER_SIZE: usize = 9;
const MIN_RUN: usize = 4;
const SMALL_WORDS: [&str; 11] = [
    "de", "du", "des", "la", "le", "les", "en", "sur", "et", "au", "aux",
];
const LANDMARKS: [Option<u8>; 18] = [
    Some(0x00),
    Some(0x00),
    None,
    None,
    Some(0x94),
    Some(0x74),
    None,
    None,
    Some(0x88),
    Some(0x74),
    None,
    None,
    Some(0x6C),
    Some(0x74),
    None,
    None,
    Some(0x6C),
    Some(0x60),
];

type Key = (u8, u8);
type Area = (Key, Vec<Slot>);

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

fn title(text: &str) -> String {
    let lower = text.to_lowercase();
    let words = lower.split_whitespace().enumerate().map(|(i, word)| {
        if i > 0 && SMALL_WORDS.contains(&word) {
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

fn text_at(rom: &[u8], at: usize) -> String {
    const QUESTION: u8 = 0xE6;
    let raw = rom.get(at..).unwrap_or_default().iter();
    let glyphs = raw.take_while(|c| **c != text::GEN2_END).take(40).map(|c| {
        let glyph = text::gen2(&[*c]);
        if *c < 0x7F || (glyph == "?" && *c != QUESTION) {
            " ".to_string()
        } else {
            glyph
        }
    });
    let glyphs: String = glyphs.collect();
    glyphs.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn banked(pointer: u16) -> Option<usize> {
    let pointer = usize::from(pointer);
    (BANK..2 * BANK).contains(&pointer).then(|| pointer - BANK)
}

fn landmarks(rom: &[u8]) -> BTreeMap<u8, String> {
    let mut names = BTreeMap::new();
    let Some(start) = find_masked(rom, &LANDMARKS) else {
        return names;
    };
    let bank = start / BANK * BANK;
    for i in 1..120_u8 {
        let pointer = u16_at(rom, start + 4 * usize::from(i) + 2).and_then(banked);
        let name = pointer
            .map(|at| text_at(rom, bank + at))
            .unwrap_or_default();
        if name.is_empty() {
            break;
        }
        names.insert(i, title(&name));
    }
    names
}

fn header_bounds(rom: &[u8], at: usize) -> Option<Vec<usize>> {
    if usize::from(u16_at(rom, at)?) != at % BANK + BANK + 2 * GROUPS {
        return None;
    }
    let bounds: Option<Vec<usize>> = (0..GROUPS)
        .map(|group| u16_at(rom, at + 2 * group).and_then(banked))
        .collect();
    bounds.filter(|bounds| {
        let mut pairs = bounds
            .windows(2)
            .filter_map(|pair| <[usize; 2]>::try_from(pair).ok());
        pairs.all(|[a, b]| b > a && (b - a) % HEADER_SIZE == 0)
    })
}

fn last_group_size(rom: &[u8], start: usize) -> usize {
    let sound = |n: &usize| {
        let header: Option<[u8; HEADER_SIZE]> = array(rom, start + HEADER_SIZE * n);
        header.is_some_and(|[bank, tileset, _, low, high, ..]| {
            let blocks = u16::from_le_bytes([low, high]);
            (1..0x80).contains(&bank) && tileset < 0x30 && banked(blocks).is_some()
        })
    };
    (0..40).take_while(sound).count()
}

fn map_headers(rom: &[u8]) -> BTreeMap<Key, u8> {
    let last = rom.len().saturating_sub(2 * GROUPS);
    let Some((at, bounds)) = (0..last).find_map(|at| Some((at, header_bounds(rom, at)?))) else {
        return BTreeMap::new();
    };
    let bank = at / BANK * BANK;
    let mut out = BTreeMap::new();
    let ends = bounds.iter().skip(1).map(Some).chain([None]);
    for ((group, start), end) in (1..).zip(&bounds).zip(ends) {
        let count = match end {
            Some(end) => (end - start) / HEADER_SIZE,
            None => last_group_size(rom, bank + start),
        };
        for map in 0..count {
            let landmark = rom.get(bank + start + HEADER_SIZE * map + 5);
            if let (Some(landmark), Ok(map)) = (landmark, u8::try_from(map + 1)) {
                out.insert((group, map), *landmark);
            }
        }
    }
    out
}

fn map_key(raw: &[u8]) -> Option<Key> {
    let [group, map] = array(raw, 0)?;
    let sound = (1..=GROUPS as u8).contains(&group) && (1..=120).contains(&map);
    sound.then_some((group, map))
}

fn slots(raw: &[u8]) -> Option<Vec<Slot>> {
    let (pairs, _) = raw.as_chunks::<2>();
    let pairs = pairs.iter().map(|[level, species]| {
        let (level, species) = (*level, *species);
        let sound = (1..=100).contains(&level) && (1..=251).contains(&species);
        sound.then(|| Slot {
            species: species.into(),
            min_level: level,
            max_level: level,
        })
    });
    pairs.collect()
}

fn grass(raw: &[u8]) -> Option<Area> {
    let key = map_key(raw)?;
    let rates = raw.get(2..5)?;
    let sound = rates.iter().all(|rate| *rate <= 100);
    slots(raw.get(5..GRASS_SIZE)?)
        .filter(|_| sound)
        .map(|slots| (key, slots))
}

fn water(raw: &[u8]) -> Option<Area> {
    let key = map_key(raw)?;
    let sound = *raw.get(2)? <= 100;
    slots(raw.get(3..WATER_SIZE)?)
        .filter(|_| sound)
        .map(|slots| (key, slots))
}

fn tables(rom: &[u8], size: usize, read: fn(&[u8]) -> Option<Area>) -> BTreeMap<Key, Vec<Slot>> {
    let mut out = BTreeMap::new();
    let mut at = 0;
    while at < rom.len() {
        let rest = rom.get(at..).unwrap_or_default();
        let run: Vec<_> = rest.chunks_exact(size).map_while(read).collect();
        let end = at + size * run.len();
        if run.len() < MIN_RUN || rom.get(end) != Some(&0xFF) {
            at += 1;
            continue;
        }
        for (key, slots) in run {
            out.entry(key).or_insert(slots);
        }
        at = end + 1;
    }
    out
}

pub struct RomMaps {
    landmarks: BTreeMap<u8, String>,
    headers: BTreeMap<Key, u8>,
    grass: BTreeMap<Key, Vec<Slot>>,
    water: BTreeMap<Key, Vec<Slot>>,
}

impl RomMaps {
    pub fn new(rom: &[u8]) -> Self {
        Self {
            landmarks: landmarks(rom),
            headers: map_headers(rom),
            grass: tables(rom, GRASS_SIZE, grass),
            water: tables(rom, WATER_SIZE, water),
        }
    }

    pub fn zone_names(&self) -> BTreeMap<Key, &str> {
        let named = self.headers.iter().filter_map(|(key, landmark)| {
            let name = self.landmarks.get(landmark)?;
            Some((*key, name.as_str()))
        });
        named.collect()
    }

    pub fn bundle(&self, group: u8, map: u8, time: u8, names: NameOf) -> Value {
        let key = (group, map);
        let landmark = self.headers.get(&key);
        let name = landmark.and_then(|landmark| self.landmarks.get(landmark));
        let time = if time > 2 { 1 } else { usize::from(time) };
        let mut encounters = Map::new();
        if let Some(slots) = self.grass.get(&key) {
            let slots = slots
                .chunks(GRASS_RATES.len())
                .nth(time)
                .unwrap_or_default();
            encounters.insert("land".into(), rows(slots, &GRASS_RATES, names));
        }
        if let Some(slots) = self.water.get(&key) {
            encounters.insert("water".into(), rows(slots, &WATER_RATES, names));
        }
        let place = name
            .cloned()
            .unwrap_or_else(|| format!("Zone {group}-{map}"));
        json!({
            "name": format!("{group}:{map}"), "displayName": place,
            "image": null, "width": null, "height": null,
            "encounters": (!encounters.is_empty()).then_some(encounters),
            "timeOfDay": TIMES.get(time), "soulArea": landmark,
        })
    }
}

#[derive(Default)]
pub struct Cache(Option<(Stamp, RomMaps)>);

impl Cache {
    pub fn load(&mut self, path: &Path) -> std::io::Result<Option<&RomMaps>> {
        let Some(stamp) = Stamp::of(path) else {
            return Ok(None);
        };
        let current = self.0.take().filter(|(known, _)| *known == stamp);
        let current = match current {
            Some(current) => current,
            None => (stamp, RomMaps::new(&std::fs::read(path)?)),
        };
        Ok(Some(&self.0.insert(current).1))
    }
}

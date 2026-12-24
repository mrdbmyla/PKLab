use super::rom::Dex;
use crate::bytes::{clip, find, part, u16_at, u32_at, u8_at};
use crate::gba::{decode, encode, known_char, target};
use crate::tables::gen3::BOSS_MARKERS3;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

const SLOT_COUNTS: [usize; 4] = [12, 5, 5, 10];
const NAME: usize = 13;

fn valid(rom: &[u8], value: u32) -> Option<usize> {
    target(value).filter(|at| at + 64 < rom.len())
}

fn slots_ok(rom: &[u8], dex: &Dex, at: usize, count: usize) -> bool {
    part(rom, at, 4 * count).is_ok_and(|raw| {
        raw.as_chunks::<4>().0.iter().all(|s| {
            let species = u16::from_le_bytes([s[2], s[3]]);
            1 <= s[0] && s[0] <= s[1] && s[1] <= 100 && dex.nat(species) != 0
        })
    })
}

fn info_ok(rom: &[u8], dex: &Dex, value: u32, count: usize) -> bool {
    let check = || {
        let at = valid(rom, value)?;
        let slots = valid(rom, u32_at(rom, at + 4).ok()?)?;
        let rate = (1..=100).contains(&u8_at(rom, at).ok()?);
        Some(rate && slots_ok(rom, dex, slots, count))
    };
    value == 0 || check().unwrap_or(false)
}

fn header(rom: &[u8], at: usize) -> Option<[u32; 4]> {
    part(rom, at, 20).ok()?;
    let mut out = [0; 4];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u32_at(rom, at + 4 + 4 * i).ok()?;
    }
    Some(out)
}

fn header_ok(rom: &[u8], dex: &Dex, at: usize) -> bool {
    header(rom, at).is_some_and(|infos| {
        infos.iter().any(|p| *p != 0)
            && infos
                .iter()
                .zip(SLOT_COUNTS)
                .all(|(p, n)| info_ok(rom, dex, *p, n))
    })
}

fn pointers(rom: &[u8]) -> impl Iterator<Item = usize> + '_ {
    let words = rom.as_chunks::<4>().0.iter().enumerate();
    words.filter(|(_, w)| w[3] == 8).map(|(i, _)| 4 * i)
}

pub fn wild_headers(rom: &[u8], dex: &Dex) -> Vec<usize> {
    let (mut best, mut seen) = (Vec::new(), HashSet::new());
    for at in pointers(rom) {
        let Some(mut p) = at.checked_sub(4) else {
            continue;
        };
        if seen.contains(&p) || !header_ok(rom, dex, p) {
            continue;
        }
        while let Some(before) = p.checked_sub(20).filter(|q| header_ok(rom, dex, *q)) {
            p = before;
        }
        let mut run = Vec::new();
        while header_ok(rom, dex, p) {
            run.push(p);
            seen.insert(p);
            p += 20;
        }
        if rom.get(p) == Some(&0xFF) && run.len() > best.len() {
            best = run;
        }
    }
    best
}

pub struct Slot {
    pub table: usize,
    pub species: usize,
    pub levels: [usize; 2],
    pub water: bool,
}

fn slots_at(rom: &[u8], info: u32) -> Option<usize> {
    target(u32_at(rom, target(info)? + 4).ok()?)
}

pub fn encounter_slots(rom: &[u8], dex: &Dex) -> Vec<Slot> {
    let mut out = Vec::new();
    for (table, p) in wild_headers(rom, dex).into_iter().enumerate() {
        let infos = header(rom, p).unwrap_or_default();
        for (kind, (info, count)) in infos.into_iter().zip(SLOT_COUNTS).enumerate() {
            let Some(q) = slots_at(rom, info) else {
                continue;
            };
            out.extend((0..count).map(|i| q + 4 * i).map(|at| Slot {
                table,
                species: at + 2,
                levels: [at, at + 1],
                water: matches!(kind, 1 | 3),
            }));
        }
    }
    out
}

fn trainer_ok(rom: &[u8], dex: &Dex, at: usize) -> bool {
    let Ok(raw) = part(rom, at, 40) else {
        return false;
    };
    let (flags, size) = (raw[0], raw[32]);
    if flags > 3 || !(1..=6).contains(&size) || raw[33..36] != [0; 3] {
        return false;
    }
    let team = u32::from_le_bytes([raw[36], raw[37], raw[38], raw[39]]);
    let Some(team) = valid(rom, team) else {
        return false;
    };
    let step = if flags & 1 != 0 { 16 } else { 8 };
    (0..usize::from(size)).all(|k| {
        part(rom, team + step * k, 6).is_ok_and(|m| {
            let species = u16::from_le_bytes([m[4], m[5]]);
            m[1] == 0 && (1..=100).contains(&m[2]) && dex.nat(species) != 0
        })
    })
}

pub fn trainers(rom: &[u8], dex: &Dex) -> Vec<usize> {
    let mut best: Vec<usize> = Vec::new();
    for at in pointers(rom) {
        let Some(mut at) = at.checked_sub(36) else {
            continue;
        };
        let inside =
            matches!((best.first(), best.last()), (Some(a), Some(b)) if (*a..=*b).contains(&at));
        if inside {
            continue;
        }
        let mut run = Vec::new();
        while trainer_ok(rom, dex, at) {
            run.push(at);
            at += 40;
        }
        if run.len() > best.len() {
            best = run;
        }
    }
    best
}

pub fn class_table(rom: &[u8]) -> Option<usize> {
    let marker = BOSS_MARKERS3.iter().find_map(|name| {
        let mut text = encode(name);
        text.push(0xFF);
        find(rom, &text)
    });
    let mut at = marker?;
    for _ in 0..120 {
        let Some(before) = at.checked_sub(NAME) else {
            break;
        };
        let entry = &rom[before..at];
        let end = entry.iter().position(|b| *b == 0xFF);
        if !end.is_some_and(|e| entry[..e].iter().all(|b| known_char(*b))) {
            break;
        }
        at = before;
    }
    Some(at)
}

pub fn class_names(rom: &[u8]) -> Vec<String> {
    let Some(start) = class_table(rom) else {
        return Vec::new();
    };
    (0..120)
        .map(|i| start + NAME * i)
        .take_while(|at| clip(rom, *at, at + NAME).contains(&0xFF))
        .map(|at| decode(rom, at, NAME))
        .collect()
}

pub struct MapRates<'a> {
    pub land: &'a [f64],
    pub water: &'a [f64],
    pub rock: &'a [f64],
    pub fish: &'a [f64],
    pub rods: &'a [(&'a str, Range<usize>)],
}

pub struct MapWild {
    rom: Vec<u8>,
    dex: Dex,
    by_map: HashMap<(u8, u8), [u32; 4]>,
}

impl MapWild {
    pub fn read(rom: Vec<u8>) -> crate::Res<Self> {
        let dex = Dex::read(&rom)?;
        let mut by_map = HashMap::new();
        for p in wild_headers(&rom, &dex) {
            if let Some(infos) = header(&rom, p) {
                by_map.entry((rom[p], rom[p + 1])).or_insert(infos);
            }
        }
        Ok(Self { rom, dex, by_map })
    }

    fn mons(&self, info: u32, rates: &[f64]) -> Vec<Value> {
        let Some(q) = slots_at(&self.rom, info) else {
            return Vec::new();
        };
        let row = |(i, rate): (usize, &f64)| {
            let raw = part(&self.rom, q + 4 * i, 4).ok()?;
            let species = self.dex.nat(u16_at(raw, 2).ok()?);
            let shown =
                json!({"species": species, "minLevel": raw[0], "maxLevel": raw[1], "rate": rate});
            (species != 0).then_some(shown)
        };
        rates.iter().enumerate().filter_map(row).collect()
    }

    pub fn map(&self, group: u8, number: u8, rates: &MapRates) -> Option<Map<String, Value>> {
        let infos = self.by_map.get(&(group, number))?;
        let mut out = Map::new();
        let plain = [
            ("land", rates.land),
            ("water", rates.water),
            ("rockSmash", rates.rock),
        ];
        for ((name, rates), info) in plain.into_iter().zip(infos) {
            if *info != 0 {
                out.insert(name.into(), self.mons(*info, rates).into());
            }
        }
        if infos[3] != 0 {
            let fish = self.mons(infos[3], rates.fish);
            for (rod, range) in rates.rods {
                let name = match *rod {
                    "old_rod" => "oldRod",
                    "good_rod" => "goodRod",
                    _ => "superRod",
                };
                let end = range.end.min(fish.len());
                let mine = fish.get(range.start.min(end)..end).unwrap_or(&[]);
                out.insert(name.into(), mine.to_vec().into());
            }
        }
        (!out.is_empty()).then_some(out)
    }
}

use crate::bytes::{array, find, u16_at, u32_at};
use crate::maps::Stamp;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub(super) const ROM_BASE: u32 = 0x0800_0000;
const HEADER: usize = 20;
const SPECIES_COUNT: u16 = 411;
const LAST_NATIONAL: u16 = 386;
const FISHING: usize = 3;

pub(super) const LAND: &[u8] = &[20, 20, 10, 10, 10, 10, 5, 5, 4, 4, 1, 1];
pub(super) const WATER: &[u8] = &[60, 30, 5, 4, 1];
pub(super) const RODS: &[u8] = &[70, 30, 60, 20, 20, 40, 40, 15, 4, 1];
pub(super) const ROD_SLOTS: [(&str, usize, usize); 3] =
    [("oldRod", 0, 2), ("goodRod", 2, 5), ("superRod", 5, 10)];
const KINDS: [(&str, &[u8]); 4] = [
    ("land", LAND),
    ("water", WATER),
    ("rockSmash", WATER),
    ("rods", RODS),
];

pub struct RomWild {
    rom: Vec<u8>,
    national: HashMap<u16, u16>,
    maps: HashMap<(u8, u8), usize>,
}

fn national_table(rom: &[u8]) -> Result<HashMap<u16, u16>, String> {
    let needle: Vec<u8> = (1..=251_u16).flat_map(u16::to_le_bytes).collect();
    let first = find(rom, &needle, 0);
    let other = first.and_then(|at| find(rom, &needle, at + 1));
    let (Some(first), None) = (first, other) else {
        return Err("3G : table Pokédex national introuvable".into());
    };
    let mut out = HashMap::new();
    for internal in 1..=SPECIES_COUNT {
        let number = u16_at(rom, first + 2 * usize::from(internal - 1))
            .ok_or("table du Pokédex national tronquée")?;
        if (1..=LAST_NATIONAL).contains(&number) {
            out.insert(internal, number);
        }
    }
    Ok(out)
}

impl RomWild {
    pub fn new(rom: Vec<u8>) -> Result<Self, String> {
        let national = national_table(&rom)?;
        let mut wild = Self {
            rom,
            national,
            maps: HashMap::new(),
        };
        for at in wild.headers()? {
            if let Some([group, map]) = array(&wild.rom, at) {
                wild.maps.entry((group, map)).or_insert(at);
            }
        }
        Ok(wild)
    }

    fn offset(&self, pointer: u32) -> Option<usize> {
        let at = usize::try_from(pointer.checked_sub(ROM_BASE)?).ok()?;
        (at + 64 < self.rom.len()).then_some(at)
    }

    fn slots(&self, pointer: u32, count: usize) -> Option<Vec<(u8, u8, u16)>> {
        let info = self.offset(pointer)?;
        let at = self.offset(u32_at(&self.rom, info + 4)?)?;
        let slots = (0..count).map(|i| {
            let [low, high, a, b] = array(&self.rom, at + 4 * i)?;
            let species = *self.national.get(&u16::from_le_bytes([a, b]))?;
            (1 <= low && low <= high && high <= 100).then_some((low, high, species))
        });
        slots.collect()
    }

    fn sound_info(&self, pointer: u32, count: usize) -> bool {
        let rate = self.offset(pointer).and_then(|at| self.rom.get(at));
        pointer == 0
            || rate.is_some_and(|rate| (1..=100).contains(rate))
                && self.slots(pointer, count).is_some()
    }

    fn pointers(&self, at: usize) -> Option<[u32; 4]> {
        let mut out = [0; 4];
        for (i, pointer) in out.iter_mut().enumerate() {
            *pointer = u32_at(&self.rom, at + 4 + 4 * i)?;
        }
        Some(out)
    }

    fn is_header(&self, at: usize) -> bool {
        self.pointers(at).is_some_and(|pointers| {
            let mut kinds = pointers.iter().zip(KINDS);
            pointers.iter().any(|pointer| *pointer != 0)
                && kinds.all(|(pointer, (_, rates))| self.sound_info(*pointer, rates.len()))
        })
    }

    fn headers(&self) -> Result<Vec<usize>, String> {
        let mut best = vec![];
        let mut seen = HashSet::new();
        for word in (4..self.rom.len() / 4 * 4).step_by(4) {
            let mut at = word - 4;
            if self.rom.get(word + 3) != Some(&8) || seen.contains(&at) || !self.is_header(at) {
                continue;
            }
            while let Some(before) = at.checked_sub(HEADER).filter(|at| self.is_header(*at)) {
                at = before;
            }
            let mut run = vec![];
            while self.is_header(at) {
                run.push(at);
                seen.insert(at);
                at += HEADER;
            }
            let end = self
                .rom
                .get(at)
                .ok_or("table des rencontres au bout de la ROM")?;
            if *end == 0xFF && run.len() > best.len() {
                best = run;
            }
        }
        Ok(best)
    }

    pub fn encounters(&self, group: u8, map: u8) -> Option<Map<String, Value>> {
        let pointers = self.pointers(*self.maps.get(&(group, map))?)?;
        let mut out = Map::new();
        for (kind, (pointer, (name, rates))) in pointers.into_iter().zip(KINDS).enumerate() {
            if pointer == 0 {
                continue;
            }
            let slots = self.slots(pointer, rates.len())?;
            let rows = slots.iter().zip(rates).map(|((low, high, species), rate)| {
                json!({"species": species, "minLevel": low, "maxLevel": high, "rate": rate})
            });
            let rows: Vec<Value> = rows.collect();
            if kind == FISHING {
                for (rod, first, end) in ROD_SLOTS {
                    out.insert(rod.into(), rows.get(first..end).unwrap_or_default().into());
                }
            } else {
                out.insert(name.into(), rows.into());
            }
        }
        Some(out)
    }
}

#[derive(Default)]
pub(super) struct Cache(Option<(Stamp, RomWild)>);

impl Cache {
    pub fn load(&mut self, path: &Path) -> Result<&RomWild, String> {
        let stamp = Stamp::of(path).ok_or("ROM introuvable")?;
        let current = self.0.take().filter(|(known, _)| *known == stamp);
        let current = match current {
            Some(current) => current,
            None => {
                let rom = std::fs::read(path).map_err(|error| error.to_string())?;
                (stamp, RomWild::new(rom)?)
            }
        };
        Ok(&self.0.insert(current).1)
    }
}

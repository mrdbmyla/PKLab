mod balls;
pub(crate) mod tables;

pub use balls::{chance3, chance_modern, percent};

use crate::bytes::{only, pack16, u16_at, u8_at};
use crate::ctr::disk::Disk;
use crate::ctr::family::Family;
use crate::ctr::garc::Garc;
use crate::ctr::romfs::RomFs;
use crate::error::{Res, RomError};
use crate::gen2::data::stats_offset;
use crate::nds::narc::spans;
use crate::{gen4, gen5};
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gender {
    Male,
    Female,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Species {
    pub rate: u8,
    pub types: [u8; 2],
    pub speed: u8,
    pub gender: u8,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Fighter {
    pub species: u16,
    pub level: Option<u8>,
    pub form: u8,
    pub pid: Option<u32>,
    pub attack_speed: Option<(u8, u8)>,
    pub gender: Option<Gender>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Throw<'a> {
    pub gen: u8,
    pub game: &'a str,
    pub rom: Option<&'a Path>,
    pub foe: Fighter,
    pub hp: u16,
    pub hp_max: u16,
    pub lead: Option<Fighter>,
    pub status: u32,
    pub balls: Option<&'a [(u16, u16)]>,
    pub owned: Option<&'a BTreeSet<u16>>,
    pub turns: Option<u32>,
    pub fishing: Option<bool>,
    pub contest: bool,
    pub safari: bool,
    pub underwater: Option<bool>,
    pub encounters: Option<&'a Map<String, Value>>,
    pub cave: Option<bool>,
    pub hour: u8,
    pub month: u8,
}

type Table = HashMap<u16, Species>;
type Key = (u8, String, PathBuf);

static KNOWN: Mutex<Option<HashMap<Key, Option<Arc<Table>>>>> = Mutex::new(None);

fn table2(path: &Path) -> Res<Option<Table>> {
    let rom = std::fs::read(path)?;
    let at = stats_offset(&rom)?;
    let mut out = Table::new();
    for n in 1..=251_u16 {
        let row = at + 32 * usize::from(n - 1);
        if u16::from(u8_at(&rom, row)?) != n {
            return Ok(None);
        }
        let byte = |k: usize| u8_at(&rom, row + k);
        let species = Species {
            rate: byte(9)?,
            types: [byte(7)?, byte(8)?],
            speed: 0,
            gender: byte(13)?,
        };
        out.insert(n, species);
    }
    Ok(Some(out))
}

fn table3(rom: &[u8]) -> Res<Option<Table>> {
    let first = [45, 49, 49, 45, 65, 65, 12, 3, 45];
    let order: Vec<u16> = (1..252).collect();
    let (Some(first), Some(dex)) = (only(rom, &first), only(rom, &pack16(&order))) else {
        return Ok(None);
    };
    let mut internal = HashMap::new();
    for i in 1..412 {
        let Ok(n) = u16_at(rom, dex + 2 * (i - 1)) else {
            return Ok(None);
        };
        if (1..=386).contains(&n) {
            internal.insert(n, i);
        }
    }
    let base = first.checked_sub(28).ok_or(RomError::Truncated)?;
    let mut out = Table::new();
    for (n, i) in internal {
        let row = |k: usize| u8_at(rom, base + 28 * i + k);
        let species = Species {
            rate: row(8)?,
            types: [row(6)?, row(7)?],
            speed: 0,
            gender: 255,
        };
        out.insert(n, species);
    }
    Ok(Some(out))
}

fn rows(data: &[u8], starts: impl Iterator<Item = (u16, usize)>, gender: usize) -> Res<Table> {
    let row = |(n, at): (u16, usize)| {
        let byte = |k: usize| u8_at(data, at + k);
        let species = Species {
            rate: byte(8)?,
            types: [byte(6)?, byte(7)?],
            speed: byte(3)?,
            gender: byte(gender)?,
        };
        Ok((n, species))
    };
    starts.map(row).collect()
}

fn table_ds(path: &Path, game: &str) -> Res<Option<Table>> {
    let (archive, top, gender) = if let Some(paths) = gen4::rom::paths(game) {
        (paths.personal, 493, 16)
    } else if let Some(paths) = gen5::rom::paths(game) {
        (paths.personal, 649, 18)
    } else {
        return Ok(None);
    };
    let rom = std::fs::read(path)?;
    let spans = spans(&rom, archive)?;
    let known = (1..=top).zip(spans.iter().skip(1));
    let known = known.filter(|(_, (start, end))| *end >= start + 19);
    rows(&rom, known.map(|(n, (start, _))| (n, *start)), gender).map(Some)
}

fn table_ctr(path: &Path, game: &str) -> Res<Option<Table>> {
    let Ok(family) = Family::of(game) else {
        return Ok(None);
    };
    let (archive, size, top) = if family.is_gen6() {
        let layout = family.layout6()?;
        (layout.personal, layout.personal_size, 721)
    } else {
        let layout = family.layout7()?;
        (layout.personal, 0x54, layout.max)
    };
    let disk = Disk::open(path)?;
    let files = Garc::read(&disk, &RomFs::open(&disk)?, archive)?;
    let last = files.len().checked_sub(1).ok_or(RomError::Truncated)?;
    let blob = files.get(last);
    let known = (1..=top).map(|n| (n, size * usize::from(n)));
    let known = known.filter(|(_, at)| at + 19 <= blob.len());
    rows(blob, known, 18).map(Some)
}

fn load(gen: u8, path: &Path, game: &str) -> Res<Option<Table>> {
    match gen {
        2 => Ok(table2(path).unwrap_or(None)),
        3 => match std::fs::read(path) {
            Ok(rom) => table3(&rom),
            Err(_) => Ok(None),
        },
        _ if path.to_string_lossy().to_lowercase().ends_with(".nds") => {
            Ok(table_ds(path, game).unwrap_or(None))
        }
        _ => Ok(table_ctr(path, game).unwrap_or(None)),
    }
}

fn same_place(path: &Path) -> PathBuf {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if cfg!(windows) {
        full.to_string_lossy().to_lowercase().into()
    } else {
        full
    }
}

pub fn species(gen: u8, rom: Option<&Path>, game: &str, number: u16) -> Res<Option<Species>> {
    let Some(path) = rom.filter(|path| !path.as_os_str().is_empty()) else {
        return Ok(None);
    };
    if gen > 3 && game.is_empty() {
        return Ok(None);
    }
    let game = if gen > 3 { game } else { "" };
    let key = (gen.min(4), game.to_string(), same_place(path));
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.get_or_insert_default();
    if !known.contains_key(&key) {
        let table = load(gen, path, game)?;
        known.insert(key.clone(), table.map(Arc::new));
    }
    let table = known.get(&key).and_then(Option::as_ref);
    Ok(table.and_then(|table| table.get(&number).copied()))
}

pub fn is_night(gen: u8, hour: u8, month: u8) -> bool {
    let (start, end) = match (gen, (i16::from(month) - 1).rem_euclid(4)) {
        (5, 0) => (20, 5),
        (5, 1) => (21, 4),
        (5, 2) => (20, 6),
        (5, _) => (19, 7),
        (7, _) => (18, 6),
        _ => (20, 4),
    };
    hour >= start || hour < end
}

fn ratio_gender(ratio: u8, female: impl FnOnce() -> bool) -> Option<Gender> {
    let female = match ratio {
        255 => return None,
        0 => false,
        254 => true,
        _ => female(),
    };
    Some(if female { Gender::Female } else { Gender::Male })
}

pub fn gender(gen: u8, mon: &Fighter, known: Option<Species>) -> Option<Gender> {
    if gen >= 6 {
        return mon.gender;
    }
    let ratio = known?.gender;
    match gen {
        2 => {
            let (attack, speed) = mon.attack_speed?;
            ratio_gender(ratio, || attack << 4 | speed <= ratio)
        }
        3 => None,
        _ => {
            let pid = mon.pid?;
            ratio_gender(ratio, || (pid as u8) < ratio)
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Met {
    pub land: bool,
    pub surf: bool,
    pub fish: bool,
}

impl Met {
    pub fn read(species: u16, level: u8, encounters: Option<&Map<String, Value>>) -> Self {
        let mut out = Self::default();
        let limit = |row: &Value, name: &str, missing: f64| {
            let limit = row.get(name).and_then(Value::as_f64);
            limit.filter(|limit| *limit != 0.0).unwrap_or(missing)
        };
        for (kind, found) in encounters.into_iter().flatten() {
            let here = |row: &Value| {
                row.get("species").and_then(Value::as_u64) == Some(species.into())
                    && limit(row, "minLevel", 0.0) <= f64::from(level)
                    && f64::from(level) <= limit(row, "maxLevel", 100.0)
            };
            if !found.as_array().is_some_and(|rows| rows.iter().any(here)) {
                continue;
            }
            match kind.as_str() {
                "oldRod" | "goodRod" | "superRod" | "fishing" | "fishSpots" => out.fish = true,
                "water" | "waterSpots" => out.surf = true,
                _ => out.land = true,
            }
        }
        out
    }

    pub fn fishing(self) -> Option<bool> {
        match (self.fish, self.land || self.surf) {
            (false, false) | (true, true) => None,
            (fish, _) => Some(fish),
        }
    }

    pub fn wet(self) -> Option<bool> {
        match (self.land, self.fish || self.surf) {
            (false, false) | (true, true) => None,
            (land, _) => Some(!land),
        }
    }
}

pub fn status_name(gen: u8, status: u32) -> Option<&'static str> {
    let names = [
        (0x07, "slp"),
        (0x20, "frz"),
        (0x88, "psn"),
        (0x10, "brn"),
        (0x40, "par"),
    ];
    let shown = if gen == 2 { 2 } else { names.len() };
    let found = names[..shown].iter().find(|(mask, _)| status & mask != 0);
    found.map(|(_, name)| *name)
}

pub fn odds(throw: &Throw) -> Res<Option<Map<String, Value>>> {
    odds_with(throw, |number| {
        species(throw.gen, throw.rom, throw.game, number)
    })
}

pub fn odds_with(
    throw: &Throw,
    find: impl Fn(u16) -> Res<Option<Species>>,
) -> Res<Option<Map<String, Value>>> {
    let known = find(throw.foe.species)?;
    let lead = match throw.lead {
        Some(lead) => {
            let known = find(lead.species)?;
            Some((lead, gender(throw.gen, &lead, known)))
        }
        None => None,
    };
    let Some(known) = known.filter(|_| throw.hp_max > 0) else {
        return Ok(None);
    };
    let shot = balls::Shot::new(throw, known, lead);
    let status = status_name(throw.gen, throw.status);
    let mut out = Map::new();
    out.insert("gen".into(), throw.gen.into());
    out.insert("rate".into(), shot.rate.into());
    out.insert("status".into(), json!(status));
    if throw.gen > 3 {
        let bonus = shot.status_bonus();
        let whole = bonus.fract() == 0.0;
        out.insert(
            "smul".into(),
            if whole {
                json!(bonus as u8)
            } else {
                json!(bonus)
            },
        );
    }
    if throw.gen > 2 {
        out.insert(
            "turn".into(),
            json!(throw.turns.map(|turns| u64::from(turns) + 1)),
        );
    }
    out.insert("balls".into(), shot.balls()?.into());
    Ok(Some(out))
}

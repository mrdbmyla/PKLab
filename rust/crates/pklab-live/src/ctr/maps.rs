use crate::bytes::{array, u16_at, u32_at};
use crate::gen3::maps::write_atomic;
use crate::maps::{locked, SharedBundle, Stamp};
use crate::tables::CTR_MAPS;
use pklab_rom::ctr::disk::Disk;
use pklab_rom::ctr::garc::{Garc, GarcFile};
use pklab_rom::ctr::image::{bclim, bflim, darc, layout_panes, png, sarc, Image};
use pklab_rom::ctr::lz11::unpack;
use pklab_rom::ctr::romfs::RomFs;
use pklab_rom::ctr::text::strings;
use pklab_rom::RomError;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const DRAWING: u32 = 1;
const NAME: usize = 0x1C;
const NAMES: u16 = 0x1FF;
const SPECIES: u16 = 0x7FF;
const DAY: std::ops::Range<u8> = 6..18;
const TILE: f64 = 16.0;
const ISLANDS: std::ops::RangeInclusive<u8> = 1..=5;
const ISLAND: usize = 0x3F;
const ALOLA_SCALE: f64 = 50000.0;
const AREA_FILES: usize = 11;
const AREA_ENCOUNTERS: usize = 9;
const TABLE_PAIR: u32 = 0x1C8;
const NIGHT_TABLE: usize = 0x164;
const SLOTS: usize = 10;

pub type Category = (&'static str, &'static [u8]);

#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Kalos {
        encounters: usize,
        layout: &'static [Category],
        archive: &'static str,
        image: &'static str,
        panes: &'static str,
        points: &'static str,
        point: usize,
    },
    Alola {
        worlds: &'static str,
        areas: &'static str,
        islands: &'static str,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct MapGame {
    pub key: &'static str,
    pub zones: &'static str,
    pub from_end: Option<usize>,
    pub row: usize,
    pub text: &'static str,
    pub names: usize,
    pub tag: &'static str,
    pub kind: Kind,
}

impl MapGame {
    pub fn of(key: &str) -> Option<&'static MapGame> {
        CTR_MAPS.iter().find(|game| game.key == key)
    }
}

pub fn game_hour(game: &str, local: u8, shift: Option<u8>) -> u8 {
    let usual = if matches!(game, "POKEMON M" | "POKEMON UM") {
        12
    } else {
        0
    };
    (local + shift.unwrap_or(usual)) % 24
}

pub fn is_night(hour: u8) -> bool {
    !DAY.contains(&hour)
}

pub(super) struct Picture {
    path: String,
    width: usize,
    height: usize,
}

struct Island {
    picture: Picture,
    rgba: Vec<u8>,
}

impl Island {
    fn is_land(&self, x: f64, y: f64) -> bool {
        let inside = |at: f64, side: usize| {
            let at = at.trunc();
            (at >= 0.0 && at < side as f64).then_some(at as usize)
        };
        let place = inside(x, self.picture.width).zip(inside(y, self.picture.height));
        place.is_some_and(|(x, y)| {
            let at = 4 * (y * self.picture.width + x) + 3;
            self.rgba.get(at).is_some_and(|alpha| *alpha != 0)
        })
    }
}

enum Townmap {
    Kalos {
        picture: Picture,
        points: BTreeMap<u16, (f64, f64)>,
    },
    Alola(BTreeMap<u8, Island>),
}

struct Rom {
    fs: RomFs,
    zones: Garc,
    table: Vec<u8>,
    row: usize,
    names: Vec<String>,
    blocks: BTreeMap<u16, BTreeSet<u16>>,
    townmap: Option<Townmap>,
}

fn shown(error: RomError) -> String {
    error.to_string()
}

fn first(disk: &Disk, fs: &RomFs, name: &str) -> Result<Vec<u8>, RomError> {
    unpack(Garc::read(disk, fs, name)?.get(0))
}

fn base36(mut number: u16) -> String {
    let mut out = vec![];
    loop {
        out.extend(char::from_digit(u32::from(number % 36), 36));
        number /= 36;
        if number == 0 {
            return out.into_iter().rev().collect();
        }
    }
}

fn world_blocks(world: &[u8], out: &mut BTreeMap<u16, BTreeSet<u16>>) -> Option<()> {
    let world = unpack(world).ok()?;
    if !world.starts_with(b"WD") {
        return None;
    }
    let (start, end) = (u32_at(&world, 4)? as usize, u32_at(&world, 8)? as usize);
    let section = world.get(start..end.min(world.len()))?;
    let (from, to) = (u32_at(section, 8)? as usize, u32_at(section, 12)? as usize);
    for at in (from..to.saturating_sub(3)).step_by(4) {
        let (zone, block) = (u16_at(section, at)?, u16_at(section, at + 2)?);
        out.entry(zone).or_default().insert(block);
    }
    Some(())
}

impl Rom {
    fn zone(&self, zone: usize) -> Option<&[u8]> {
        self.table.chunks_exact(self.row.max(1)).nth(zone)
    }

    fn name_of(&self, zone: usize) -> Option<u16> {
        Some(u16_at(self.zone(zone)?, NAME)? & NAMES)
    }

    fn count(&self) -> usize {
        self.table.len() / self.row.max(1)
    }

    fn alola_point(&self, islands: &BTreeMap<u8, Island>, zone: usize) -> Option<(u8, (f64, f64))> {
        let row = self.zone(zone)?;
        let id = *row.get(ISLAND)?;
        let island = islands.get(&id)?;
        let near = |x: usize, y: usize| {
            let (x, y) = (u32_at(row, x)? as i32, u32_at(row, y)? as i32);
            (x != 0 || y != 0).then_some((f64::from(x), f64::from(y)))
        };
        let (x, y) = near(0x44, 0x48).or_else(|| near(0x10, 0x18))?;
        let (x, y) = (x * 256.0 / ALOLA_SCALE, y * 256.0 / ALOLA_SCALE);
        island.is_land(x, y).then_some((id, (x, y)))
    }

    fn dot(&self, zone: usize, name: u16) -> Option<(&Picture, (f64, f64))> {
        match self.townmap.as_ref()? {
            Townmap::Alola(islands) => {
                let twins = (0..self.count()).filter(|twin| self.name_of(*twin) == Some(name));
                let mut zones = std::iter::once(zone).chain(twins);
                let (id, at) = zones.find_map(|zone| self.alola_point(islands, zone))?;
                Some((&islands.get(&id)?.picture, at))
            }
            Townmap::Kalos { picture, points } => {
                let here = points.iter().find(|(id, _)| usize::from(**id) == zone);
                let twin = |id: &u16| self.name_of(usize::from(*id)) == Some(name);
                let found = here.or_else(|| points.iter().find(|(id, _)| twin(id)));
                found.map(|(_, at)| (picture, *at))
            }
        }
    }

    fn is_cave(&self, zone: usize, place: &str, alola: bool) -> bool {
        let kind = |at: usize| self.zone(zone).and_then(|row| row.get(at)).copied();
        if alola {
            kind(35) == Some(4) && !place.starts_with("Jungle")
        } else {
            kind(32) == Some(2) && place != "Grotte Mirage"
        }
    }

    fn encounters6(&self, zone: usize, start: usize, layout: &[Category]) -> Option<Value> {
        let file = unpack(self.zones.get(zone)).ok()?;
        if !file.starts_with(b"ZO") {
            return None;
        }
        let count = usize::from(u16_at(&file, 2)?);
        file.get(4..4 + 4 * (count + 1))?;
        let offset = |i: usize| (i <= count).then(|| u32_at(&file, 4 + 4 * i)).flatten();
        let (from, to) = (offset(3)? as usize, offset(4)? as usize);
        let to = to.min(file.len());
        let section = file.get(from.min(to)..to)?;
        let mut words = section
            .get(start..)
            .unwrap_or_default()
            .as_chunks::<4>()
            .0
            .iter();
        let mut out = Map::new();
        for (category, rates) in layout {
            let slots = words.by_ref().take(rates.len()).zip(*rates);
            let rows = slots.filter_map(|([a, b, low, high], rate)| {
                let word = u16::from_le_bytes([*a, *b]);
                let species = word & SPECIES;
                (species != 0 && *low != 0).then(|| {
                    json!({"species": species, "form": word >> 11, "minLevel": low,
                           "maxLevel": low.max(high), "rate": rate})
                })
            });
            let rows: Vec<Value> = rows.collect();
            if !rows.is_empty() {
                out.insert((*category).into(), rows.into());
            }
        }
        (!out.is_empty()).then_some(out.into())
    }

    fn encounters7(
        &self,
        disk: &Disk,
        areas: &str,
        zone: u16,
        night: bool,
    ) -> Result<Option<Value>, RomError> {
        let Some(blocks) = self.blocks.get(&zone) else {
            return Ok(None);
        };
        let areas = GarcFile::open(disk, &self.fs, areas)?;
        let mut found: Vec<(&str, Vec<Row>)> = vec![];
        for block in blocks {
            let index = usize::from(*block) * AREA_FILES + AREA_ENCOUNTERS;
            let raw = areas.read(disk, index)?.unwrap_or_default();
            let area = unpack(&raw)?;
            if area.starts_with(b"EA") {
                area_rows(&area, night, &mut found).ok_or(RomError::Truncated)?;
            }
        }
        let mut out = Map::new();
        for (category, rows) in found {
            let tables = (rows.len() / SLOTS).max(1) as f64;
            let rows = rows.iter().map(|row| {
                let rate = (f64::from(row.rate) / tables).round_ties_even() as u32;
                json!({"species": row.species, "form": row.form, "minLevel": row.low,
                       "maxLevel": row.low.max(row.high), "rate": rate})
            });
            let rows: Vec<Value> = rows.collect();
            if !rows.is_empty() {
                out.insert(category.into(), rows.into());
            }
        }
        Ok((!out.is_empty()).then_some(out.into()))
    }
}

struct Row {
    species: u16,
    form: u32,
    low: u8,
    high: u8,
    rate: u8,
}

fn area_rows(area: &[u8], night: bool, out: &mut Vec<(&'static str, Vec<Row>)>) -> Option<()> {
    let count = usize::from(u16_at(area, 2)?);
    area.get(4..4 + 4 * (count + 1))?;
    for i in 0..count {
        let (start, end) = (u32_at(area, 4 + 4 * i)?, u32_at(area, 8 + 4 * i)?);
        if end < start || end - start < TABLE_PAIR {
            continue;
        }
        let start = start as usize;
        let table = start + if night { NIGHT_TABLE } else { 0 };
        let category = match u32_at(area, start)? {
            0 => "land",
            1 => "flowers",
            2 => "cave",
            3 => "sand",
            4 => "water",
            6 => "fishing",
            8 => "cave2",
            _ => "other",
        };
        let [low, high] = array(area, table + 4)?;
        let rates: [u8; SLOTS] = array(area, table + 6)?;
        let known = out.iter().position(|(name, _)| *name == category);
        let place = known.unwrap_or_else(|| {
            out.push((category, vec![]));
            out.len() - 1
        });
        let (_, rows) = out.get_mut(place)?;
        for (slot, rate) in rates.into_iter().enumerate() {
            let word = u32_at(area, table + 0x10 + 4 * slot)?;
            let species = word as u16 & SPECIES;
            if species != 0 && rate != 0 {
                rows.push(Row {
                    species,
                    form: word >> 11 & 0x1F,
                    low,
                    high,
                    rate,
                });
            }
        }
    }
    Some(())
}

pub struct Maps {
    base: PathBuf,
    roms: Mutex<Vec<(Stamp, Arc<Rom>)>>,
}

impl Maps {
    pub fn new(base: &Path) -> Self {
        Self {
            base: base.into(),
            roms: Mutex::default(),
        }
    }

    pub(super) fn publish(&self, name: &str, image: &Image) -> Result<Picture, RomError> {
        let path = format!("map_cache/ctr/{name}_{DRAWING}.png");
        let file = self.base.join(&path);
        if !file.exists() {
            write_atomic(&file, &png(image)?)?;
        }
        Ok(Picture {
            path: format!("/{path}"),
            width: image.width,
            height: image.height,
        })
    }

    fn townmap(&self, disk: &Disk, fs: &RomFs, game: &MapGame) -> Result<Townmap, RomError> {
        let missing = |name: &str| RomError::Missing(name.into());
        match &game.kind {
            Kind::Alola { islands, .. } => {
                let files = sarc(&first(disk, fs, islands)?)?;
                let mut out = BTreeMap::new();
                for id in ISLANDS {
                    let raw = files.get(&format!("timg/land_{id:02}.bflim"));
                    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
                        continue;
                    };
                    let image = bflim(raw)?;
                    let picture = self.publish(&format!("townmap_{}_{id}", game.tag), &image)?;
                    let rgba = image.rgba;
                    out.insert(id, Island { picture, rgba });
                }
                Ok(Townmap::Alola(out))
            }
            Kind::Kalos {
                archive,
                image,
                panes,
                points,
                point,
                ..
            } => {
                let files = darc(&first(disk, fs, archive)?)?;
                let file = |name: &str| files.get(name).ok_or_else(|| missing(name));
                let image = bclim(file(image)?)?;
                let panes = layout_panes(file(panes)?)?;
                let origin = panes.get("0").ok_or_else(|| missing("0"))?;
                let (left, top) = (image.width as f64 / 2.0, image.height as f64 / 2.0);
                let mut out = BTreeMap::new();
                for row in first(disk, fs, points)?.chunks_exact(*point) {
                    let ids = u16_at(row, 0).zip(u16_at(row, 4));
                    let (zone, id) = ids.ok_or(RomError::Truncated)?;
                    if let Some(pane) = panes.get(&base36(id)) {
                        let at = (left + pane.x - origin.x, top - (pane.y - origin.y));
                        out.entry(zone).or_insert(at);
                    }
                }
                Ok(Townmap::Kalos {
                    picture: self.publish(&format!("townmap_{}", game.tag), &image)?,
                    points: out,
                })
            }
        }
    }

    fn load(&self, disk: &Disk, game: &MapGame) -> Result<Rom, RomError> {
        let fs = RomFs::open(disk)?;
        let zones = Garc::read(disk, &fs, game.zones)?;
        let texts = Garc::read(disk, &fs, game.text)?;
        if game.names >= texts.len() {
            return Err(RomError::Truncated);
        }
        let names = strings(texts.get(game.names))?;
        let mut blocks = BTreeMap::new();
        if let Kind::Alola { worlds, .. } = game.kind {
            let worlds = Garc::read(disk, &fs, worlds)?;
            for i in 0..worlds.len() {
                let _ = world_blocks(worlds.get(i), &mut blocks);
            }
        }
        let table = match game.from_end {
            Some(back) => zones.len().checked_sub(back),
            None => Some(0),
        };
        let table = table.filter(|table| *table < zones.len());
        let table = unpack(zones.get(table.ok_or(RomError::Truncated)?))?;
        Ok(Rom {
            townmap: self.townmap(disk, &fs, game).ok(),
            fs,
            zones,
            table,
            row: game.row,
            names,
            blocks,
        })
    }

    fn rom(&self, game: &MapGame, path: &Path) -> Result<Arc<Rom>, String> {
        let stamp =
            Stamp::of(path).ok_or_else(|| format!("ROM introuvable : {}", path.display()))?;
        let mut roms = locked(&self.roms);
        if let Some((_, rom)) = roms.iter().find(|(known, _)| *known == stamp) {
            return Ok(Arc::clone(rom));
        }
        let disk = Disk::open(path).map_err(shown)?;
        let rom = Arc::new(self.load(&disk, game).map_err(shown)?);
        roms.clear();
        roms.push((stamp, Arc::clone(&rom)));
        Ok(rom)
    }

    pub fn bundle(
        &self,
        game: &'static MapGame,
        path: &Path,
        zone: u16,
        night: bool,
    ) -> Result<Option<SharedBundle>, String> {
        let rom = self.rom(game, path)?;
        let place = usize::from(zone);
        let Some(name) = rom.name_of(place) else {
            return Ok(None);
        };
        let shown_name = rom.names.get(usize::from(name)).map_or("", String::as_str);
        let encounters = match &game.kind {
            Kind::Kalos {
                encounters, layout, ..
            } => rom.encounters6(place, *encounters, layout),
            Kind::Alola { areas, .. } => {
                let disk = Disk::open(path).map_err(shown)?;
                rom.encounters7(&disk, areas, zone, night).map_err(shown)?
            }
        };
        let alola = matches!(game.kind, Kind::Alola { .. });
        let title = if shown_name.is_empty() {
            format!("Zone {zone}")
        } else {
            shown_name.into()
        };
        let mut out = Map::new();
        let mut set = |key: &str, value: Value| {
            out.insert(key.into(), value);
        };
        set("name", format!("CTR_{}_{zone}", game.key).into());
        set("displayName", title.into());
        for key in ["image", "width", "height"] {
            set(key, Value::Null);
        }
        set("encounters", encounters.into());
        set("cave", rom.is_cave(place, shown_name, alola).into());
        set("soulArea", name.into());
        if let Some((picture, (x, y))) = rom.dot(place, name) {
            set("image", picture.path.clone().into());
            set("width", (picture.width as f64 / TILE).into());
            set("height", (picture.height as f64 / TILE).into());
            set("dotX", (x / TILE - 0.5).into());
            set("dotY", (y / TILE - 0.5).into());
        }
        Ok(Some(Arc::new(Mutex::new(out))))
    }
}

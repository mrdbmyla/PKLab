use super::dialogue::Texts;
use super::maps4::{beside, drawn, hashed, read_numbers, Frame};
use super::nitro::{Model, Textures};
use super::render::{Canvas, CELL, TILE};
use super::rom::{find_rom, is_french, members, shown, Files};
use crate::bytes::{u16_at, u32_at};
use crate::gen3::maps::{write_atomic, Log};
use crate::json::dumps;
use crate::maps::{fill, locked, Drawn, SharedBundle, Worker};
use crate::tables::{FISH_RATES, LAND_RATES, NEW_BUILDINGS, NEW_MAP_GAMES, SURF_RATES};
use crate::tracker::Trainer;
use pklab_rom::bytes::clip;
use pklab_rom::nds::narc::Narc;
use pklab_rom::nds::text::names5;
use pklab_rom::nds::{file, has_title};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type Result<T> = std::result::Result<T, String>;

const CACHE: &str = "map_cache/gen5";
const VERSION: &str = "g5b";
const ZONE: usize = 48;
const NOWHERE: u32 = 0xFFFF_FFFF;
const HASHED: [&str; 5] = ["matrix", "blocks", "map_tex", "packs_ext", "packs_int"];
const SEASONS: [(&str, &str); 4] = [
    ("Printemps", "Spring"),
    ("Été", "Summer"),
    ("Automne", "Autumn"),
    ("Hiver", "Winter"),
];
const TEXTS: &str = "a/0/0/2";
const WILD_SIZE: usize = 232;
const NO_WILD: usize = 0x1FFF;
const SPECIES: u16 = 0x7FF;
const CAVE: u8 = 3;
const OBJECT: usize = 16;
const NEXT_PACK: usize = 35;
const TORN: &str = "carte illisible";

#[derive(Debug, PartialEq, Eq)]
pub struct MapGame {
    pub key: &'static str,
    pub files: &'static [(&'static str, &'static str)],
    pub names: usize,
    pub trainers: (&'static str, &'static str, usize, usize),
}

impl MapGame {
    pub fn of(key: &str) -> Option<&'static MapGame> {
        NEW_MAP_GAMES.iter().find(|game| game.key == key)
    }
}

fn season_of(month: u8) -> usize {
    usize::from(month + 3) % 4
}

pub fn building_label(model: &str, french: bool) -> Option<&'static str> {
    let is_kind = |pattern: &str| Regex::new(pattern).is_ok_and(|found| found.is_match(model));
    let mut kinds = NEW_BUILDINGS.iter();
    if let Some((_, label)) = kinds.find(|(pattern, _)| is_kind(pattern)) {
        return label.map(|(fr, en)| if french { fr } else { en });
    }
    let inside = model.starts_with("m_") && !model.starts_with("m_dun");
    inside.then_some(if french { "intérieur" } else { "interior" })
}

struct Matrix {
    width: usize,
    blocks: Vec<u32>,
    zones: Option<Vec<u32>>,
}

fn longs(raw: &[u8], at: usize, count: usize) -> Option<Vec<u32>> {
    let raw = raw.get(at..at + 4 * count)?.as_chunks().0.iter();
    Some(raw.map(|word| u32::from_le_bytes(*word)).collect())
}

impl Matrix {
    fn read(raw: &[u8]) -> Option<Self> {
        let (width, height) = (usize::from(u16_at(raw, 4)?), usize::from(u16_at(raw, 6)?));
        let count = width * height;
        let zones = match u32_at(raw, 0)? {
            0 => None,
            _ => Some(longs(raw, 8 + 4 * count, count)?),
        };
        Some(Self {
            width,
            blocks: longs(raw, 8, count)?,
            zones,
        })
    }
}

struct Block<'a> {
    model: &'a [u8],
    objects: &'a [u8],
}

impl<'a> Block<'a> {
    fn read(raw: &'a [u8]) -> Option<Self> {
        let count = usize::from(u16_at(raw, 2)?);
        let starts = longs(raw, 4, count + 1)?;
        let part = |from: usize, to: usize| {
            let (from, to) = (*starts.get(from)?, *starts.get(to)?);
            Some(clip(raw, from as usize, to as usize))
        };
        Some(Self {
            model: part(0, 1).unwrap_or_default(),
            objects: part(count.saturating_sub(1), count)?,
        })
    }

    fn rows(&self) -> impl Iterator<Item = &'a [u8]> {
        let objects = self.objects;
        let count = u32_at(objects, 0).unwrap_or(0) as usize;
        let rows = objects.get(4..).unwrap_or_default();
        let rows = rows
            .as_chunks::<OBJECT>()
            .0
            .iter()
            .map(<[u8; OBJECT]>::as_slice);
        rows.take(count)
    }
}

fn building(row: &[u8]) -> Option<u32> {
    let [high, low] = crate::bytes::array(row, 14)?;
    Some(u32::from(high) << 8 | u32::from(low))
}

struct Pack<'a> {
    raw: &'a [u8],
    starts: Vec<u32>,
    ids: Vec<u32>,
}

impl<'a> Pack<'a> {
    fn read(raw: &'a [u8]) -> Option<Self> {
        let count = usize::from(u16_at(raw, 2)?);
        let starts = longs(raw, 4, count + 1)?;
        let ids = starts.iter().take(count / 2);
        let ids = ids.map(|start| Some(u32_at(raw, *start as usize)? & 0xFFFF));
        Some(Self {
            raw,
            ids: ids.collect::<Option<_>>()?,
            starts,
        })
    }

    fn model(&self, id: u32) -> Option<&'a [u8]> {
        let place = self.ids.iter().position(|known| *known == id)? + self.ids.len();
        let (from, to) = (self.starts.get(place)?, self.starts.get(place + 1)?);
        Some(clip(self.raw, *from as usize, *to as usize))
    }
}

struct Rom {
    files: Files,
    zones: Vec<u8>,
    key: String,
    french: bool,
    names: Vec<String>,
}

impl Rom {
    fn file(&self, key: &str) -> &[Vec<u8>] {
        self.files.get(key).map_or(&[], Vec::as_slice)
    }

    fn header(&self, zone: usize) -> Option<&[u8]> {
        self.zones.get(ZONE * zone..ZONE * zone + ZONE)
    }

    fn block(&self, id: u32) -> Option<&[u8]> {
        let block = self.file("blocks").get(id as usize);
        block.filter(|_| id != NOWHERE).map(Vec::as_slice)
    }

    fn pack(&self, key: &str, header: &[u8], needed: &HashSet<u32>) -> Option<usize> {
        let packs = self.file(key);
        let covers = |id: usize| -> Option<bool> {
            let Some(raw) = packs.get(id) else {
                return Some(false);
            };
            let ids: HashSet<u32> = Pack::read(raw)?.ids.into_iter().collect();
            Some(needed.is_subset(&ids))
        };
        let (first, second) = (usize::from(*header.first()?), usize::from(*header.get(1)?));
        for id in [second, second + NEXT_PACK, first]
            .into_iter()
            .chain(0..packs.len())
        {
            if covers(id)? {
                return Some(id);
            }
        }
        Some(if second < packs.len() { second } else { 0 })
    }
}

struct Table {
    trainers: Vec<Vec<u8>>,
    parties: Vec<Vec<u8>>,
    names: Vec<String>,
    classes: Vec<String>,
}

#[derive(Default)]
struct Memory {
    paths: HashMap<&'static str, PathBuf>,
    roms: HashMap<&'static str, Arc<Rom>>,
    texts: HashMap<&'static str, Arc<Texts>>,
    tables: HashMap<PathBuf, Option<Arc<Table>>>,
}

struct Shared {
    base: PathBuf,
    memory: Mutex<Memory>,
}

#[derive(Clone)]
pub struct Maps(Arc<Shared>);

struct Plan {
    zone: usize,
    image: PathBuf,
    shown: String,
    matrix: Matrix,
    season: usize,
    rom: Arc<Rom>,
}

impl Maps {
    pub fn new(base: &Path) -> Self {
        Self(Arc::new(Shared {
            base: base.into(),
            memory: Mutex::default(),
        }))
    }

    pub fn set_rom(&self, game: &'static MapGame, path: Option<PathBuf>) {
        let mut memory = locked(&self.0.memory);
        if memory.paths.get(game.key) == path.as_ref() {
            return;
        }
        memory.roms.remove(game.key);
        memory.texts.remove(game.key);
        match path {
            Some(path) => memory.paths.insert(game.key, path),
            None => memory.paths.remove(game.key),
        };
    }

    fn path(&self, game: &MapGame) -> Option<PathBuf> {
        locked(&self.0.memory).paths.get(game.key).cloned()
    }

    pub fn texts(&self, game: &'static MapGame) -> Arc<Texts> {
        if let Some(known) = locked(&self.0.memory).texts.get(game.key) {
            return Arc::clone(known);
        }
        let Some(path) = self.path(game) else {
            return Arc::default();
        };
        let read = fs::read(path).map_err(shown);
        let banks = read.and_then(|rom| members(&rom, TEXTS));
        let texts = Arc::new(Texts::read(&banks.unwrap_or_default()));
        let mut memory = locked(&self.0.memory);
        memory.texts.insert(game.key, Arc::clone(&texts));
        texts
    }

    fn table(&self, game: &MapGame) -> Option<Arc<Table>> {
        let path = self.path(game)?;
        if let Some(known) = locked(&self.0.memory).tables.get(&path) {
            return known.clone();
        }
        let read = || {
            let rom = fs::read(&path)
                .ok()
                .filter(|rom| has_title(rom, game.key))?;
            let (trainers, parties, names, classes) = game.trainers;
            let texts = members(&rom, TEXTS).ok()?;
            let bank = |id: usize| names5(texts.get(id)?).ok();
            Some(Arc::new(Table {
                trainers: members(&rom, trainers).ok()?,
                parties: members(&rom, parties).ok()?,
                names: bank(names)?,
                classes: bank(classes)?,
            }))
        };
        let table = read();
        let mut memory = locked(&self.0.memory);
        memory.tables.insert(path, table.clone());
        table
    }

    pub fn trainer(
        &self,
        game: &'static MapGame,
        candidates: &[(u32, u32)],
        species: &[u16],
    ) -> Option<Trainer> {
        let table = self.table(game)?;
        candidates.iter().find_map(|(id, class)| {
            let (id, class) = (*id as usize, *class as usize);
            let row = table.trainers.get(id).filter(|_| id != 0)?;
            let [flags, kind, _, count] = row.first_chunk::<4>()?;
            if usize::from(*kind) != class {
                return None;
            }
            let moves = if flags & 1 == 0 { 0 } else { 8 };
            let size = 8 + moves + if flags & 2 == 0 { 0 } else { 2 };
            let party = table.parties.get(id).map_or(&[][..], Vec::as_slice);
            let party = party.chunks_exact(size).take(usize::from(*count));
            let party: HashSet<u16> = party.filter_map(|mon| u16_at(mon, 4)).collect();
            if !species.iter().all(|species| party.contains(species)) {
                return None;
            }
            let shown = |names: &[String], i: usize| names.get(i).cloned().unwrap_or_default();
            Some(Trainer {
                name: shown(&table.names, id),
                class: shown(&table.classes, class),
            })
        })
    }

    fn rom(&self, game: &'static MapGame, folders: &[PathBuf]) -> Result<Option<Arc<Rom>>> {
        if let Some(rom) = locked(&self.0.memory).roms.get(game.key) {
            return Ok(Some(Arc::clone(rom)));
        }
        let known = self.path(game);
        let Some(path) = find_rom(game.key, known.as_deref(), folders) else {
            return Ok(None);
        };
        let rom = fs::read(path).map_err(shown)?;
        let mut raw = HashMap::new();
        for (key, path) in game.files {
            raw.insert(*key, file(&rom, path).map_err(shown)?);
        }
        let key = hashed(HASHED.iter().filter_map(|key| raw.get(key)));
        let mut files = Files::new();
        for (key, raw) in raw {
            files.insert(key, Narc::parse(&raw).map_err(shown)?.members);
        }
        let zones = files
            .remove("zones")
            .and_then(|zones| zones.into_iter().next());
        let names = files.get("text").and_then(|texts| texts.get(game.names));
        let names = names.and_then(|bank| names5(bank).ok()).unwrap_or_default();
        let loaded = Arc::new(Rom {
            zones: zones.ok_or(TORN)?,
            files,
            key,
            french: is_french(&rom),
            names,
        });
        let mut memory = locked(&self.0.memory);
        memory.roms.insert(game.key, Arc::clone(&loaded));
        Ok(Some(loaded))
    }

    fn plan(&self, rom: Arc<Rom>, zone: usize, month: u8) -> Result<Option<Plan>> {
        let Some(header) = rom.header(zone) else {
            return Ok(None);
        };
        let id = usize::from(u16_at(header, 4).ok_or(TORN)?);
        let Some(raw) = rom.file("matrix").get(id) else {
            return Ok(None);
        };
        let matrix = Matrix::read(raw).ok_or(TORN)?;
        let season = matrix.zones.as_ref().map_or(0, |_| season_of(month));
        let name = format!("{}_{VERSION}_s{season}_zone_{zone}.png", rom.key);
        Ok(Some(Plan {
            zone,
            image: self.0.base.join(CACHE).join("images").join(&name),
            shown: format!("/{CACHE}/images/{name}"),
            matrix,
            season: season_of(month),
            rom,
        }))
    }

    fn image(plan: &Plan, log: &Log) -> Result<Option<Drawn>> {
        let zone = plan.zone;
        if !plan.image.exists() {
            log(&format!("[Carte N/B] rendu 3D de la zone {zone}"));
            if render(plan)?.is_none() {
                return Ok(None);
            }
        }
        let meta = beside(&plan.image);
        let crop = read_numbers(&meta, "crop").ok_or(TORN)?;
        let origin = read_numbers(&meta, "origin").ok_or(TORN)?;
        Ok(Some(drawn(plan.shown.clone(), crop, origin)))
    }

    pub fn bundle(
        &self,
        game: &'static MapGame,
        zone: usize,
        month: u8,
        folders: &[PathBuf],
        log: &Log,
        worker: Option<&Worker>,
    ) -> Result<Option<SharedBundle>> {
        let Some(rom) = self.rom(game, folders)? else {
            return Ok(None);
        };
        let Some(header) = rom.header(zone) else {
            return Ok(None);
        };
        let byte = |at: usize| header.get(at).copied().unwrap_or_default();
        let place = rom.names.get(usize::from(byte(26)));
        let place = place.map_or("", String::as_str);
        let id = usize::from(u16_at(header, 4).ok_or(TORN)?);
        let matrix = rom.file("matrix").get(id).and_then(|raw| Matrix::read(raw));
        let matrix = matrix.ok_or(TORN)?;
        let mut name = if place.is_empty() {
            format!("Zone {zone}")
        } else {
            place.to_string()
        };
        if matrix.zones.is_none() {
            let block = rom.block(*matrix.blocks.first().ok_or(TORN)?);
            let model = block.and_then(|raw| Model::read(Block::read(raw)?.model));
            let model = model.map(|model| model.name).unwrap_or_default();
            if let Some(label) = building_label(&model, rom.french) {
                if place.is_empty() {
                    name = label.to_string();
                } else if !place.to_lowercase().contains(&label.to_lowercase()) {
                    name = format!("{place} · {label}");
                }
            }
        }
        log(&format!("[Carte N/B] zone {zone} = {name}"));
        let table = usize::from(u16_at(header, 20).ok_or(TORN)?);
        let season = season_of(month);
        let label = SEASONS.get(season).copied().unwrap_or_default();
        let mut bundle = Map::new();
        for (key, value) in [
            ("name", json!(format!("G5_ZONE_{zone}"))),
            ("displayName", json!(name)),
            ("image", Value::Null),
            ("width", Value::Null),
            ("height", Value::Null),
            ("encounters", json!(encounters(&rom, table, season)?)),
            ("cave", (byte(30) & 0x1F == CAVE).into()),
            (
                "timeOfDay",
                if rom.french { label.0 } else { label.1 }.into(),
            ),
            ("season", season.into()),
            ("soulArea", zone.into()),
        ] {
            bundle.insert(key.into(), value);
        }
        let Some(plan) = self.plan(Arc::clone(&rom), zone, month)? else {
            return Ok(Some(Arc::new(Mutex::new(bundle))));
        };
        let ready = plan.image.exists();
        let (progress, failed) = (Arc::clone(log), Arc::clone(log));
        Ok(Some(fill(
            bundle,
            || ready,
            move || Self::image(&plan, &progress),
            move |error| failed(&format!("[Carte N/B] plan indisponible : {error}")),
            worker,
        )))
    }
}

fn encounters(rom: &Rom, table: usize, season: usize) -> Result<Option<Map<String, Value>>> {
    let table = table & NO_WILD;
    let Some(raw) = rom.file("enc").get(table).filter(|_| table != NO_WILD) else {
        return Ok(None);
    };
    let raw = if raw.len() >= 4 * WILD_SIZE {
        clip(raw, WILD_SIZE * season, WILD_SIZE * (season + 1))
    } else {
        raw
    };
    let slots = |at: usize, rates: &[u8]| -> Option<Value> {
        let mut out = vec![];
        for (i, rate) in rates.iter().enumerate() {
            let species = u16_at(raw, at + 4 * i)? & SPECIES;
            let [least, most] = crate::bytes::array(raw, at + 4 * i + 2)?;
            if species != 0 && least != 0 {
                out.push(json!({
                    "species": species, "minLevel": least, "maxLevel": least.max(most),
                    "rate": rate,
                }));
            }
        }
        Some(out.into())
    };
    let mut out = Map::new();
    for (i, (name, at, rates)) in [
        ("land", 8, LAND_RATES),
        ("darkGrass", 56, LAND_RATES),
        ("rustling", 104, LAND_RATES),
        ("water", 152, SURF_RATES),
        ("waterSpots", 172, SURF_RATES),
        ("fishing", 192, FISH_RATES),
        ("fishSpots", 212, FISH_RATES),
    ]
    .into_iter()
    .enumerate()
    {
        if *raw.get(i).ok_or(TORN)? != 0 {
            out.insert(name.into(), slots(at, rates).ok_or(TORN)?);
        }
    }
    out.retain(|_, slots| slots.as_array().is_some_and(|slots| !slots.is_empty()));
    Ok((!out.is_empty()).then_some(out))
}

fn render(plan: &Plan) -> Result<Option<()>> {
    let zone = plan.zone;
    let (rom, matrix) = (&plan.rom, &plan.matrix);
    let header = rom.header(zone).ok_or(TORN)?;
    let zones = matrix.zones.as_deref();
    let owner = |i: usize| match zones {
        Some(zones) => zones.get(i).map_or(zone, |zone| *zone as usize),
        None => zone,
    };
    let blocks = || matrix.blocks.iter().copied().enumerate();
    let mine = || blocks().filter(|(i, block)| owner(*i) == zone && *block != NOWHERE);
    let cells: Vec<_> = mine()
        .map(|(i, _)| (i % matrix.width, i / matrix.width))
        .collect();
    let Some(frame) = Frame::around(&cells) else {
        return Ok(None);
    };
    let (packs, sets) = if zones.is_none() {
        ("packs_int", "btex_int")
    } else {
        ("packs_ext", "btex_ext")
    };
    let textures = |key: &str, id: usize| Textures::read(rom.file(key).get(id)?);
    let ground = usize::from(u16_at(header, 2).ok_or(TORN)?);
    let plain = textures("map_tex", ground);
    let seasonal = zones.and_then(|_| textures("map_tex", ground + plan.season));
    let mut needed = HashSet::new();
    for (_, id) in mine() {
        let Some(raw) = rom.block(id).filter(|raw| raw.len() >= 8) else {
            continue;
        };
        let block = Block::read(raw).ok_or(TORN)?;
        needed.extend(block.rows().filter_map(building));
    }
    let pack = rom.pack(packs, header, &needed).ok_or(TORN)?;
    let shared = textures(sets, pack);
    let pack = rom.file(packs).get(pack).and_then(|raw| Pack::read(raw));
    let mut models: HashMap<u32, (Option<Model>, Option<Textures>)> = HashMap::new();
    let mut canvas = Canvas::new(frame.columns(), frame.lines());
    let tile = TILE as f64;
    for (column, line) in frame.cells() {
        let i = line * matrix.width + column;
        let id = matrix.blocks.get(i).copied().unwrap_or(NOWHERE);
        let Some(raw) = rom.block(id) else {
            continue;
        };
        let block = Block::read(raw).ok_or(TORN)?;
        let (cx, cz) = frame.center(column, line);
        let model = Model::read(block.model).ok_or(TORN)?;
        let mut names = model.materials.iter().map(|material| &material.texture);
        let covers = |set: &&Textures| names.all(|name| name.is_empty() || set.has(name));
        let set = seasonal.as_ref().filter(covers).or(plain.as_ref());
        canvas
            .draw(
                &model,
                &[set],
                &|x, z| {
                    (
                        (x * model.scale + cx) / 16.0 * tile,
                        (z * model.scale + cz) / 16.0 * tile,
                    )
                },
                &|y| y,
            )
            .ok_or(TORN)?;
        for row in block.rows() {
            let place = |at: usize| u32_at(row, at).map(|value| f64::from(value as i32) / 4096.0);
            let (x0, y0, z0) = (place(0), place(4), place(8));
            let (Some(x0), Some(y0), Some(z0), Some(id)) = (x0, y0, z0, building(row)) else {
                continue;
            };
            let Some(raw) = pack.as_ref().and_then(|pack| pack.model(id)) else {
                continue;
            };
            let read = || (Model::read(raw), Textures::read(raw));
            let (model, own) = models.entry(id).or_insert_with(read);
            let Some(model) = model else {
                continue;
            };
            let turn = f64::from(u16_at(row, 12).ok_or(TORN)?) / 65536.0 * 2.0 * PI;
            let (cos, sin) = (turn.cos(), turn.sin());
            canvas
                .draw(
                    model,
                    &[own.as_ref(), shared.as_ref()],
                    &|x, z| {
                        let (x, z) = (x * model.scale, z * model.scale);
                        let (turned, other) = (x * cos + z * sin, -x * sin + z * cos);
                        (
                            (turned + x0 + cx) / 16.0 * tile,
                            (other - z0 + cz) / 16.0 * tile,
                        )
                    },
                    &|y| y * model.scale + y0,
                )
                .ok_or(TORN)?;
        }
        if owner(i) != zone {
            canvas.dim(column - frame.left, line - frame.top);
        }
    }
    let (png, crop) = canvas.finish()?;
    let origin = [frame.left * CELL, frame.top * CELL];
    let meta = dumps(&json!({"crop": crop, "origin": origin}));
    write_atomic(&beside(&plan.image), &meta).map_err(shown)?;
    write_atomic(&plan.image, &png).map_err(shown)?;
    Ok(Some(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nds::tests::a_map_survives_a_failed_write;

    #[test]
    fn a_map_is_published_whole_or_not_at_all() {
        let folder = tempfile::tempdir().unwrap();
        let plan = Plan {
            zone: 0,
            image: folder.path().join("map.png"),
            shown: String::new(),
            matrix: Matrix::read(&[0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0]).unwrap(),
            season: 0,
            rom: Arc::new(Rom {
                files: Files::new(),
                zones: vec![0; ZONE],
                key: String::new(),
                french: true,
                names: vec![],
            }),
        };
        let wanted = json!({"crop": [0, 0, 32, 32], "origin": [0, 0]});
        a_map_survives_a_failed_write(&plan.image, &wanted, &|| render(&plan).map(|_| ()));
    }
}

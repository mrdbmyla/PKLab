use super::nitro::{Model, Textures};
use super::places4::{Fetch, Sources};
use super::render::{Canvas, CELL, TILE};
use super::rom::{find_rom, is_french, members, shown, Files};
use super::water::Matrix4;
use crate::bytes::{u16_at, u32_at};
use crate::gen3::maps::{building_label, write_atomic, Log};
use crate::json::dumps;
use crate::maps::{fill, locked, Drawn, SharedBundle, Worker};
use crate::tables::{
    FISH_RATES, JOHTO_RODS_RATES, LAND_RATES, MAP_GAMES, PLATINUM_AREAS, ROCKS_RATES, SURF_RATES,
};
use pklab_rom::bytes::clip;
use pklab_rom::nds::code::arm9_read;
use pklab_rom::nds::narc::Narc;
use pklab_rom::nds::text::{Charmap, Messages};
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type Result<T> = std::result::Result<T, String>;

const CACHE: &str = "map_cache";
const VERSION: &str = "3d3";
const NOWHERE: u16 = 0xFFFF;
const PLATINUM_HEADER: usize = 24;
const PLATINUM_WILD: usize = 14;
const WILD_SIZE: usize = 424;
const JOHTO_WILD_SIZE: usize = 196;
const LAST_SPECIES: i64 = 493;
const PROP: usize = 0x30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pt,
    Dp,
    Hgss,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MapGame {
    pub key: &'static str,
    pub repo: &'static str,
    pub branch: &'static str,
    pub kind: Kind,
    pub version: &'static str,
    pub files: &'static [(&'static str, &'static str)],
    pub hashed: &'static [&'static str],
    pub names: (&'static str, usize),
}

impl MapGame {
    pub fn of(key: &str) -> Option<&'static MapGame> {
        MAP_GAMES.iter().find(|game| game.key == key)
    }
}

pub fn time_of_day(hour: u8) -> (&'static str, &'static str) {
    match hour {
        4..=9 => ("morning", "Matin"),
        10..=16 => ("day", "Jour"),
        17..=19 => ("twilight", "Crépuscule"),
        _ => ("night", "Nuit"),
    }
}

pub fn display_name(header: &str) -> String {
    let word = |word: &str| {
        let digit = |glyph: char| glyph.is_ascii_digit();
        if word.starts_with(digit) && word.ends_with(char::is_alphabetic) {
            return word.to_string();
        }
        let mut glyphs = word.chars();
        let first: String = glyphs.next().into_iter().collect();
        first.to_uppercase() + &glyphs.as_str().to_lowercase()
    };
    header.split('_').map(word).collect::<Vec<_>>().join(" ")
}

pub(super) struct Rom {
    files: Files,
    key: String,
    french: bool,
    names: Vec<String>,
    wild: Option<Vec<u16>>,
}

impl Rom {
    fn file(&self, key: &str) -> &[Vec<u8>] {
        self.files.get(key).map_or(&[], Vec::as_slice)
    }
}

fn first_eight(hash: Sha1) -> String {
    let digest = crate::bytes::hex(&hash.finalize());
    digest.chars().take(10).collect()
}

pub(super) fn hashed<'a>(files: impl IntoIterator<Item = &'a Vec<u8>>) -> String {
    let mut hash = Sha1::new();
    for raw in files {
        hash.update(raw);
    }
    first_eight(hash)
}

type Prop<'a> = (Option<Model>, Option<Textures<'a>>);

#[derive(Default)]
struct Memory {
    paths: HashMap<&'static str, PathBuf>,
    roms: HashMap<&'static str, Arc<Rom>>,
}

struct Shared {
    sources: Sources,
    memory: Mutex<Memory>,
}

#[derive(Clone)]
pub struct Maps(Arc<Shared>);

fn small(raw: &[u8], at: usize) -> Option<i8> {
    raw.get(at).map(|byte| *byte as i8)
}

fn long(raw: &[u8], at: usize) -> Option<i32> {
    u32_at(raw, at).map(|word| word as i32)
}

fn longs(raw: &[u8], at: usize, count: usize) -> Option<Vec<i32>> {
    (0..count).map(|i| long(raw, at + 4 * i)).collect()
}

fn wild(raw: &[u8]) -> Option<Value> {
    let land: Option<Vec<Value>> = (0..12)
        .map(|i| Some(json!({"level": small(raw, 4 + 8 * i)?, "species": long(raw, 8 + 8 * i)?})))
        .collect();
    let mut out = json!({
        "land_rate": long(raw, 0)?, "land_encounters": land?,
        "swarms": longs(raw, 100, 2)?, "day": longs(raw, 108, 2)?,
        "night": longs(raw, 116, 2)?, "radar": longs(raw, 124, 4)?,
    });
    let rows = out.as_object_mut()?;
    for (name, at) in [
        ("surf", 204),
        ("old_rod", 292),
        ("good_rod", 336),
        ("super_rod", 380),
    ] {
        let row = |i: usize| {
            let (most, least) = (small(raw, at + 4 + 8 * i)?, small(raw, at + 5 + 8 * i)?);
            let species = long(raw, at + 8 + 8 * i)?;
            Some(json!({"level_max": most, "level_min": least, "species": species}))
        };
        let slots: Option<Vec<Value>> = (0..5).map(row).collect();
        rows.insert(format!("{name}_rate"), long(raw, at)?.into());
        rows.insert(format!("{name}_encounters"), slots?.into());
    }
    Some(out)
}

fn johto_wild(raw: &[u8]) -> Option<Value> {
    let level = |i: usize| raw.get(8 + i);
    let land = (0..12).map(|i| {
        let [morning, day, night] = [20, 44, 68].map(|at| u16_at(raw, at + 2 * i));
        let species = json!({"morn": morning?, "day": day?, "nite": night?});
        Some(json!({"level": level(i)?, "species": species}))
    });
    let land: Option<Vec<Value>> = land.collect();
    let table = |rate: usize, at: usize, count: usize| -> Option<Value> {
        let slot = |i: usize| {
            let at = at + 4 * i;
            let level = json!({"min": raw.get(at)?, "max": raw.get(at + 1)?});
            Some(json!({"level": level, "species": u16_at(raw, at + 2)?}))
        };
        let slots: Option<Vec<Value>> = (0..count).map(slot).collect();
        Some(json!({"rate": raw.get(rate)?, "mons": slots?}))
    };
    Some(json!({
        "land": {"rate": raw.first()?, "mons": land?}, "surf": table(1, 100, 5)?,
        "rock_smash": table(2, 120, 2)?,
        "fishing": {
            "old_rod": table(3, 128, 5)?, "good_rod": table(4, 148, 5)?,
            "super_rod": table(5, 168, 5)?,
        },
    }))
}

fn versioned<'a>(value: &'a Value, version: &str) -> &'a Value {
    value.get(version).unwrap_or(value)
}

fn johto_slots(table: &Value, version: &str, time: Option<&str>) -> Option<Vec<Value>> {
    let slot = |mon: &Value| {
        let mut species = versioned(mon.get("species")?, version);
        if species.is_object() {
            let key = match time {
                Some("morning") => "morn",
                Some("night") => "nite",
                _ => "day",
            };
            species = versioned(species.get(key)?, version);
        }
        let level = versioned(mon.get("level")?, version);
        let (least, most) = if level.is_object() {
            let read = |key: &str| Some(versioned(level.get(key)?, version));
            (read("min")?, read("max")?)
        } else {
            (level, level)
        };
        Some(json!({"species": species, "level_min": least, "level_max": most}))
    };
    table.get("mons")?.as_array()?.iter().map(slot).collect()
}

fn is_on(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::Bool(on)) => *on,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(list)) => !list.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

fn wild_ids(code: &[u8], zones: usize, count: usize) -> Option<Vec<u16>> {
    let last = (code.len() + 1).checked_sub(PLATINUM_HEADER * zones)?;
    let is_table = |at: &usize| {
        let mut areas = (*at..).step_by(PLATINUM_HEADER).zip(PLATINUM_AREAS);
        areas.all(|(at, area)| code.get(at) == Some(area))
    };
    (0..last).filter(is_table).find_map(|at| {
        let ids = (0..zones).map(|i| u16_at(code, at + PLATINUM_HEADER * i + PLATINUM_WILD));
        let ids: Option<Vec<u16>> = ids.collect();
        let known = |id: &u16| *id == NOWHERE || usize::from(*id) < count;
        ids.filter(|ids| ids.iter().all(known))
    })
}

const BROKEN: &str = "rencontres illisibles";

impl Maps {
    pub fn new(base: &Path, fetch: Fetch) -> Self {
        Self(Arc::new(Shared {
            sources: Sources::new(base.join(CACHE), fetch),
            memory: Mutex::default(),
        }))
    }

    pub fn set_rom(&self, game: &'static MapGame, path: Option<PathBuf>) {
        let mut memory = locked(&self.0.memory);
        if memory.paths.get(game.key) == path.as_ref() {
            return;
        }
        memory.roms.remove(game.key);
        match path {
            Some(path) => memory.paths.insert(game.key, path),
            None => memory.paths.remove(game.key),
        };
    }

    fn charmap(&self) -> Result<Charmap> {
        let game = MapGame::of("POKEMON PL").ok_or("jeu inconnu")?;
        let raw = self
            .0
            .sources
            .cached(game, "tools/msgenc/charmap.txt", "charmap.txt")?;
        let text = String::from_utf8(raw.unwrap_or_default()).map_err(shown)?;
        Ok(Charmap::parse(&text))
    }

    fn names(&self, game: &MapGame, rom: &[u8]) -> Result<Vec<String>> {
        let (path, bank) = game.names;
        let banks = members(rom, path)?;
        let bank = banks.get(bank).ok_or("textes absents")?;
        let messages = Messages::parse(bank).map_err(shown)?;
        Ok(messages.names(&self.charmap()?))
    }

    fn platinum_wild(&self, game: &MapGame, rom: &[u8], count: usize) -> Option<Vec<u16>> {
        let (code, _) = arm9_read(rom).ok()?;
        let zones = self.0.sources.platinum_headers(game).ok()?.len();
        wild_ids(&code, zones, count)
    }

    fn rom(&self, game: &'static MapGame, folders: &[PathBuf]) -> Result<Option<Arc<Rom>>> {
        let known = {
            let memory = locked(&self.0.memory);
            if let Some(rom) = memory.roms.get(game.key) {
                return Ok(Some(Arc::clone(rom)));
            }
            memory.paths.get(game.key).cloned()
        };
        let Some(path) = find_rom(game.key, known.as_deref(), folders) else {
            return Ok(None);
        };
        let rom = fs::read(path).map_err(shown)?;
        let mut raw = HashMap::new();
        for (key, path) in game.files {
            raw.insert(*key, pklab_rom::nds::file(&rom, path).map_err(shown)?);
        }
        let key = hashed(game.hashed.iter().filter_map(|key| raw.get(key)));
        let mut files = Files::new();
        for (key, raw) in raw {
            files.insert(key, Narc::parse(&raw).map_err(shown)?.members);
        }
        let count = files.get("enc").map_or(0, Vec::len);
        let wild = (game.kind == Kind::Pt).then(|| self.platinum_wild(game, &rom, count));
        let loaded = Arc::new(Rom {
            files,
            key,
            french: is_french(&rom),
            names: self.names(game, &rom).unwrap_or_default(),
            wild: wild.flatten(),
        });
        let mut memory = locked(&self.0.memory);
        memory.roms.insert(game.key, Arc::clone(&loaded));
        Ok(Some(loaded))
    }

    pub fn raw_encounters(
        &self,
        game: &'static MapGame,
        zone: usize,
        header: &str,
        folders: &[PathBuf],
    ) -> Result<Option<Value>> {
        let sources = &self.0.sources;
        match game.kind {
            Kind::Dp => {
                let Some(index) = sources.wild(game, zone)? else {
                    return Ok(None);
                };
                let rom = self.rom(game, folders)?;
                let raw = rom.as_ref().and_then(|rom| rom.file("enc").get(index));
                raw.map(|raw| wild(raw).ok_or(BROKEN.into())).transpose()
            }
            Kind::Hgss => {
                let Some((index, row)) = sources.bank(game, zone)? else {
                    return Ok(None);
                };
                let rom = self.rom(game, folders)?;
                let raw = rom.as_ref().and_then(|rom| rom.file("enc").get(index));
                match raw.filter(|raw| raw.len() >= JOHTO_WILD_SIZE) {
                    Some(raw) => johto_wild(raw).ok_or(BROKEN.into()).map(Some),
                    None => Ok(Some(row.into())),
                }
            }
            Kind::Pt => {
                let rom = self.rom(game, folders)?;
                let ids = rom.as_ref().and_then(|rom| rom.wild.as_ref());
                let id = ids.and_then(|ids| ids.get(zone));
                if id == Some(&NOWHERE) {
                    return Ok(None);
                }
                let raw = rom.as_ref().zip(id);
                let raw = raw.and_then(|(rom, id)| rom.file("enc").get(usize::from(*id)));
                if let Some(raw) = raw.filter(|raw| raw.len() >= WILD_SIZE) {
                    return wild(raw).ok_or(BROKEN.into()).map(Some);
                }
                let folder = header.to_lowercase();
                let remote = format!("res/field/maps/{folder}/encounters.json");
                let raw = sources.cached(game, &remote, &format!("encounters/{folder}.json"))?;
                raw.map(|raw| serde_json::from_slice(&raw).map_err(shown))
                    .transpose()
            }
        }
    }

    fn slots(&self, game: &MapGame, rows: &[Value], rates: &[u8]) -> Result<Value> {
        let mut out = vec![];
        for (row, rate) in rows.iter().zip(rates) {
            let species = match row.get("species").ok_or(BROKEN)? {
                Value::String(name) => self.0.sources.species(game, name)?,
                id => {
                    let id = id.as_i64().ok_or(BROKEN)?;
                    if (1..=LAST_SPECIES).contains(&id) {
                        id
                    } else {
                        0
                    }
                }
            };
            let level = |key: &str| row.get(key).or(row.get("level"));
            let least = level("level_min");
            if species > 0 && is_on(least) {
                out.push(json!({
                    "species": species, "minLevel": least, "maxLevel": level("level_max"),
                    "rate": rate,
                }));
            }
        }
        Ok(out.into())
    }

    pub fn encounters(
        &self,
        game: &MapGame,
        raw: &Value,
        hour: u8,
    ) -> Result<Option<Map<String, Value>>> {
        if !is_on(Some(raw)) {
            return Ok(None);
        }
        let (time, _) = time_of_day(hour);
        let mut out = Map::new();
        if game.kind == Kind::Hgss {
            let fishing = raw.get("fishing");
            let rod = |key: &str| fishing.and_then(|fishing| fishing.get(key));
            for (table, name, rates, time) in [
                (raw.get("land"), "land", LAND_RATES, Some(time)),
                (raw.get("surf"), "water", SURF_RATES, None),
                (raw.get("rock_smash"), "rockSmash", ROCKS_RATES, None),
                (rod("old_rod"), "oldRod", JOHTO_RODS_RATES, None),
                (rod("good_rod"), "goodRod", JOHTO_RODS_RATES, None),
                (rod("super_rod"), "superRod", JOHTO_RODS_RATES, None),
            ] {
                let Some(table) = table.filter(|table| is_on(table.get("rate"))) else {
                    continue;
                };
                let rows = johto_slots(table, game.version, time).ok_or(BROKEN)?;
                out.insert(name.into(), self.slots(game, &rows, rates)?);
            }
        } else {
            for (key, name, rates) in [
                ("land", "land", LAND_RATES),
                ("surf", "water", SURF_RATES),
                ("old_rod", "oldRod", SURF_RATES),
                ("good_rod", "goodRod", FISH_RATES),
                ("super_rod", "superRod", FISH_RATES),
            ] {
                if !is_on(raw.get(format!("{key}_rate"))) {
                    continue;
                }
                let rows = raw.get(format!("{key}_encounters"));
                let mut rows = rows.and_then(Value::as_array).cloned().unwrap_or_default();
                let other = match time {
                    "day" | "twilight" => raw.get("day"),
                    "night" => raw.get("night"),
                    _ => None,
                };
                if let (Some(other), "land") = (other.filter(|other| is_on(Some(other))), key) {
                    if let [_, _, third, fourth, ..] = rows.as_mut_slice() {
                        for (i, row) in [third, fourth].into_iter().enumerate() {
                            let species = other.get(i).ok_or(BROKEN)?.clone();
                            let row = row.as_object_mut().ok_or(BROKEN)?;
                            row.insert("species".into(), species);
                        }
                    }
                }
                out.insert(name.into(), self.slots(game, &rows, rates)?);
            }
        }
        out.retain(|_, slots| is_on(Some(slots)));
        Ok((!out.is_empty()).then_some(out))
    }

    fn place_name(
        &self,
        game: &'static MapGame,
        zone: usize,
        header: &str,
        folders: &[PathBuf],
    ) -> Option<String> {
        let place = self.0.sources.location(game, zone).ok()?;
        let rom = self.rom(game, folders).ok()??;
        let name = rom
            .names
            .get(place.index?)
            .filter(|name| !name.is_empty())?;
        if !place.interior {
            return Some(name.clone());
        }
        let (label, floor) = building_label(header, rom.french);
        let kinds = [
            "City",
            "Town",
            "Route",
            "League",
            "Area",
            "Island",
            "Lakefront",
            "Village",
            "Resort",
            "Plateau",
        ];
        let is_kind = |kind: &str| {
            place.section.contains(kind) || place.section.contains(&kind.to_uppercase())
        };
        let known = name.to_lowercase().contains(&label.to_lowercase());
        Some(match (kinds.into_iter().any(is_kind) && !known, floor) {
            (false, floor) if floor.is_empty() => name.clone(),
            (false, floor) => format!("{name} · {floor}"),
            (true, floor) if floor.is_empty() => format!("{name} · {label}"),
            (true, floor) => format!("{name} · {label} ({floor})"),
        })
    }

    pub fn zone_display_name(
        &self,
        game: &'static MapGame,
        zone: usize,
        header: &str,
        folders: &[PathBuf],
    ) -> String {
        let name = self.place_name(game, zone, header, folders);
        name.unwrap_or_else(|| display_name(header))
    }

    fn plan(
        &self,
        game: &'static MapGame,
        zone: usize,
        folders: &[PathBuf],
    ) -> Result<Option<Plan>> {
        let Some(rom) = self.rom(game, folders)? else {
            return Ok(None);
        };
        let id = self.0.sources.matrix(game, zone)?;
        let Some(raw) = id.and_then(|id| rom.file("matrix").get(id)) else {
            return Ok(None);
        };
        let matrix = Matrix4::read(raw).ok_or("plan de carte illisible")?;
        let headers = matrix.headers.as_ref();
        let mine = |i: usize| {
            headers.is_none_or(|headers| headers.get(i).copied().map(usize::from) == Some(zone))
        };
        let lands = matrix.lands.iter().enumerate();
        let cells = lands.filter(|(i, land)| mine(*i) && **land != NOWHERE);
        let cells: Vec<_> = cells
            .map(|(i, _)| (i % matrix.width, i / matrix.width))
            .collect();
        let Some(frame) = Frame::around(&cells) else {
            return Ok(None);
        };
        let folder = self.0.sources.folder(game.repo).join("images");
        let name = format!("{}_{VERSION}_zone_{zone}.png", rom.key);
        Ok(Some(Plan {
            image: folder.join(&name),
            shown: format!("/{CACHE}/{}/images/{name}", game.repo),
            count: cells.len(),
            matrix,
            frame,
            rom,
        }))
    }

    fn render(&self, game: &MapGame, zone: usize, plan: &Plan) -> Result<()> {
        const TORN: &str = "modèle de carte illisible";
        let (rom, frame) = (&plan.rom, &plan.frame);
        let mut canvas = Canvas::new(frame.columns(), frame.lines());
        let mut areas: HashMap<usize, Option<usize>> = HashMap::new();
        let mut grounds: HashMap<usize, Option<Textures>> = HashMap::new();
        let mut props: HashMap<usize, Option<Textures>> = HashMap::new();
        let mut models: HashMap<(&str, usize), Prop> = HashMap::new();
        for (column, line) in frame.cells() {
            let i = line * plan.matrix.width + column;
            let land = plan.matrix.lands.get(i).copied().unwrap_or(NOWHERE);
            let block = rom.file("land").get(usize::from(land));
            let Some(block) = block.filter(|_| land != NOWHERE) else {
                continue;
            };
            let owner = match &plan.matrix.headers {
                Some(headers) => usize::from(headers.get(i).copied().unwrap_or(NOWHERE)),
                None => zone,
            };
            let area = match areas.get(&owner) {
                Some(area) => *area,
                None => *areas
                    .entry(owner)
                    .or_insert(self.0.sources.area(game, owner)?),
            };
            let Some(area) = area.and_then(|area| rom.file("area").get(area)) else {
                continue;
            };
            let set = |at: usize| u16_at(area, at).map(usize::from).ok_or(TORN);
            let (prop_set, ground_set) = (set(0)?, set(2)?);
            let has_rooms = rom.files.contains_key("build_room");
            let builds = if has_rooms && *area.get(6).ok_or(TORN)? == 0 {
                "build_room"
            } else {
                "build"
            };
            for (key, set, known) in [
                ("map_tex", ground_set, &mut grounds),
                ("build_tex", prop_set, &mut props),
            ] {
                let read = || Textures::read(rom.file(key).get(set)?);
                known.entry(set).or_insert_with(read);
            }
            let ground = grounds.get(&ground_set).and_then(Option::as_ref);
            let prop = props.get(&prop_set).and_then(Option::as_ref);
            let head = |at: usize| u32_at(block, at).map(|word| word as usize).ok_or(TORN);
            let (tiles, objects, size) = (head(0)?, head(4)?, head(8)?);
            head(12)?;
            let base = super::water::land_base(block, game.kind == Kind::Hgss).ok_or(TORN)?;
            let start = base + tiles + objects;
            let model = Model::read(clip(block, start, start + size)).ok_or(TORN)?;
            let (cx, cz) = frame.center(column, line);
            let tile = TILE as f64;
            canvas
                .draw(
                    &model,
                    &[ground],
                    &|x, z| {
                        (
                            (x * model.scale + cx) / 16.0 * tile,
                            (z * model.scale + cz) / 16.0 * tile,
                        )
                    },
                    &|y| y,
                )
                .ok_or(TORN)?;
            for k in 0..objects / PROP {
                let at = base + tiles + PROP * k;
                let raw = longs(block, at, 10).ok_or(TORN)?;
                let [id, px, py, pz, _, _, _, sx, sy, sz] = *raw.as_slice() else {
                    continue;
                };
                let id = usize::try_from(id).ok();
                let Some((id, raw)) = id.and_then(|id| Some((id, rom.file(builds).get(id)?)))
                else {
                    continue;
                };
                let read = || (Model::read(raw), Textures::read(raw));
                let (model, own) = models.entry((builds, id)).or_insert_with(read);
                let Some(model) = model else {
                    continue;
                };
                let fixed = |value: i32| f64::from(value) / 4096.0;
                let (sx, sy, sz) = (fixed(sx), fixed(sy), fixed(sz));
                canvas
                    .draw(
                        model,
                        &[prop, own.as_ref()],
                        &|x, z| {
                            (
                                (x * model.scale * sx + fixed(px) + cx) / 16.0 * tile,
                                (z * model.scale * sz + fixed(pz) + cz) / 16.0 * tile,
                            )
                        },
                        &|y| y * model.scale * sy + fixed(py),
                    )
                    .ok_or(TORN)?;
            }
            if owner != zone {
                canvas.dim(column - frame.left, line - frame.top);
            }
        }
        let (png, crop) = canvas.finish()?;
        write_atomic(&beside(&plan.image), &dumps(&json!({"crop": crop}))).map_err(shown)?;
        write_atomic(&plan.image, &png).map_err(shown)
    }

    pub fn image(
        &self,
        game: &'static MapGame,
        zone: usize,
        folders: &[PathBuf],
        log: &Log,
    ) -> Result<Option<Drawn>> {
        let Some(plan) = self.plan(game, zone, folders)? else {
            return Ok(None);
        };
        if !plan.image.exists() {
            log(&format!(
                "[Carte DS] rendu 3D de la zone {zone} ({} bloc(s))",
                plan.count
            ));
            self.render(game, zone, &plan)?;
        }
        let frame = &plan.frame;
        let whole = [0, 0, frame.columns() * CELL, frame.lines() * CELL];
        let origin = [frame.left * CELL, frame.top * CELL];
        let crop = read_numbers(&beside(&plan.image), "crop").unwrap_or(whole);
        Ok(Some(drawn(plan.shown, crop, origin)))
    }

    pub fn bundle(
        &self,
        game: &'static MapGame,
        zone: usize,
        folders: &[PathBuf],
        log: &Log,
        worker: Option<&Worker>,
    ) -> Result<Option<SharedBundle>> {
        let Some(header) = self.0.sources.header(game, zone)? else {
            return Ok(None);
        };
        log(&format!("[Carte DS] zone {zone} = {header}"));
        let name = self.zone_display_name(game, zone, &header, folders);
        let cave = self.0.sources.is_cave(game, zone)?;
        let raw = self.raw_encounters(game, zone, &header, folders)?;
        let area = self.0.sources.location(game, zone);
        let mut bundle = Map::new();
        for (key, value) in [
            ("name", json!(header)),
            ("displayName", json!(name)),
            ("image", Value::Null),
            ("width", Value::Null),
            ("height", Value::Null),
            ("gen4Game", json!(game.key)),
            ("cave", json!(cave)),
            ("gen4Raw", json!(raw)),
            ("soulArea", json!(area.ok().and_then(|area| area.index))),
        ] {
            bundle.insert(key.into(), value);
        }
        let ready = match worker {
            None => true,
            Some(_) => self
                .plan(game, zone, folders)?
                .is_none_or(|plan| plan.image.exists()),
        };
        let (maps, folders, progress) = (self.clone(), folders.to_vec(), Arc::clone(log));
        let failed = Arc::clone(log);
        Ok(Some(fill(
            bundle,
            || ready,
            move || maps.image(game, zone, &folders, &progress),
            move |error| failed(&format!("[Carte DS] plan indisponible : {error}")),
            worker,
        )))
    }
}

struct Plan {
    image: PathBuf,
    shown: String,
    count: usize,
    matrix: Matrix4,
    frame: Frame,
    rom: Arc<Rom>,
}

pub(super) struct Frame {
    pub left: usize,
    pub top: usize,
    right: usize,
    bottom: usize,
}

impl Frame {
    pub fn around(cells: &[(usize, usize)]) -> Option<Self> {
        let columns = || cells.iter().map(|(column, _)| *column);
        let lines = || cells.iter().map(|(_, line)| *line);
        Some(Self {
            left: columns().min()?,
            top: lines().min()?,
            right: columns().max()?,
            bottom: lines().max()?,
        })
    }

    pub fn columns(&self) -> usize {
        self.right - self.left + 1
    }

    pub fn lines(&self) -> usize {
        self.bottom - self.top + 1
    }

    pub fn cells(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let columns = self.left..=self.right;
        (self.top..=self.bottom).flat_map(move |line| columns.clone().map(move |c| (c, line)))
    }

    pub fn center(&self, column: usize, line: usize) -> (f64, f64) {
        let middle = |cell: usize| ((cell * CELL + CELL / 2) * 16) as f64;
        (middle(column - self.left), middle(line - self.top))
    }
}

pub(super) fn beside(image: &Path) -> PathBuf {
    let mut path = image.as_os_str().to_owned();
    path.push(".json");
    path.into()
}

pub(super) fn read_numbers<const N: usize>(path: &Path, key: &str) -> Option<[usize; N]> {
    let meta: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let list = meta.get(key)?.as_array()?.iter();
    let list: Option<Vec<usize>> = list.map(|value| Some(value.as_u64()? as usize)).collect();
    list?.try_into().ok()
}

pub(super) fn drawn(image: String, crop: [usize; 4], [x, y]: [usize; 2]) -> Drawn {
    let [left, top, width, height] = crop;
    Drawn {
        image,
        width: width as u32,
        height: height as u32,
        origin: Some(((x + left) as u32, (y + top) as u32)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nds::tests::a_map_survives_a_failed_write;

    #[test]
    fn the_wild_table_of_platinum_is_found_without_a_download_per_zone() {
        let count = 60;
        let mut code = vec![0xAA; 101];
        for zone in 0..count {
            let mut header = [0; PLATINUM_HEADER];
            header[0] = PLATINUM_AREAS.get(zone).copied().unwrap_or(9);
            header[PLATINUM_WILD] = (zone % 7) as u8;
            code.extend(header);
        }
        code.extend([0xAA; 50]);
        let wanted = (0..count).map(|zone| (zone % 7) as u16).collect();
        assert_eq!(wild_ids(&code, count, 7), Some(wanted));
    }

    #[test]
    fn a_map_is_published_whole_or_not_at_all() {
        let folder = tempfile::tempdir().unwrap();
        let offline: Fetch = Box::new(|_| Err("hors ligne".into()));
        let maps = Maps::new(folder.path(), offline);
        let game = MapGame::of("POKEMON PL").unwrap();
        let plan = Plan {
            image: folder.path().join("map.png"),
            shown: String::new(),
            count: 1,
            matrix: Matrix4 {
                width: 1,
                height: 1,
                headers: None,
                lands: vec![NOWHERE],
            },
            frame: Frame::around(&[(0, 0)]).unwrap(),
            rom: Arc::new(Rom {
                files: Files::new(),
                key: String::new(),
                french: true,
                names: vec![],
                wild: None,
            }),
        };
        let wanted = json!({"crop": [0, 0, 32, 32]});
        a_map_survives_a_failed_write(&plan.image, &wanted, &|| maps.render(game, 0, &plan));
    }

    #[test]
    fn a_zone_is_known_before_its_map_is_drawn() {
        let folder = tempfile::tempdir().unwrap();
        let fetch: Fetch = Box::new(|url| {
            Ok(url
                .ends_with("map_headers.txt")
                .then(|| b"MAP_HEADER_ROUTE_1\n".to_vec()))
        });
        let maps = Maps::new(folder.path(), fetch);
        let game = MapGame::of("POKEMON PL").unwrap();
        let log: Log = Arc::new(|_| {});
        let bundle = maps.bundle(game, 0, &[], &log, Some(&Worker::default()));
        let bundle = bundle.unwrap().unwrap();
        let bundle = locked(&bundle);
        assert_eq!(bundle.get("image"), Some(&Value::Null));
        assert!(bundle
            .get("displayName")
            .unwrap()
            .as_str()
            .unwrap()
            .ends_with("Route 1"));
    }
}

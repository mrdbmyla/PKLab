use super::places::{charmap, folder_names, read_names, zone_name, Names};
use super::wild::{self, LAND, RODS, ROD_SLOTS, WATER};
use super::Game;
use crate::json::dumps;
use crate::maps::{fill, Drawn, SharedBundle, Worker};
use crate::paths::normal_case;
use pklab_save::data::gen3_national;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub use super::places::{building_label, display_name};

type Result<T> = std::result::Result<T, String>;
pub type Fetch = Box<dyn Fn(&str) -> Result<Vec<u8>> + Send + Sync>;
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;
type Color = [u8; 3];

const CACHE: &str = "map_cache";
const TILE: usize = 8;
const METATILE: usize = 16;
const ABSENT: Color = [255, 0, 255];
const TITLE_AT: usize = 0xA0;
const TITLE_SIZE: usize = 12;

fn repo(game: Game) -> &'static str {
    match game {
        Game::Emerald => "pokeemerald",
        Game::FireRed | Game::LeafGreen => "pokefirered",
        Game::Ruby | Game::Sapphire => "pokeruby",
    }
}

fn title(game: Game) -> &'static [u8; TITLE_SIZE] {
    match game {
        Game::Emerald => b"POKEMON EMER",
        Game::FireRed => b"POKEMON FIRE",
        Game::LeafGreen => b"POKEMON LEAF",
        Game::Ruby => b"POKEMON RUBY",
        Game::Sapphire => b"POKEMON SAPP",
    }
}

fn shown(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value
        .get(key)
        .ok_or_else(|| format!("donnée absente : {key}"))
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    let found = field(value, key)?.as_str();
    found.ok_or_else(|| format!("donnée invalide : {key}"))
}

fn list<'a>(value: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    let found = field(value, key)?.as_array();
    found.ok_or_else(|| format!("donnée invalide : {key}"))
}

fn size(value: &Value, key: &str) -> Result<u32> {
    let found = field(value, key)?.as_u64();
    let found = found.and_then(|size| size.try_into().ok());
    found.ok_or_else(|| format!("donnée invalide : {key}"))
}

fn rom_title(path: &Path) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(path).ok()?;
    file.seek(SeekFrom::Start(TITLE_AT as u64)).ok()?;
    let mut raw = vec![];
    file.take(TITLE_SIZE as u64).read_to_end(&mut raw).ok()?;
    Some(raw)
}

fn is_game(path: &Path, game: Game) -> bool {
    rom_title(path).is_some_and(|found| found == title(game))
}

fn find_rom(game: Game, known: Option<&Path>, folders: &[PathBuf]) -> Option<PathBuf> {
    if let Some(path) = known.filter(|path| is_game(path, game)) {
        return Some(path.into());
    }
    folders.iter().find_map(|folder| {
        let entries = fs::read_dir(folder).ok()?;
        let mut names: Vec<_> = entries.flatten().map(|entry| entry.file_name()).collect();
        names.sort();
        let mut paths = names
            .iter()
            .filter(|name| name.to_string_lossy().to_lowercase().ends_with(".gba"))
            .map(|name| folder.join(name));
        paths.find(|path| is_game(path, game))
    })
}

pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    let unique = NEXT.fetch_add(1, Ordering::Relaxed);
    temporary.push(format!(".{}.{unique}.tmp", std::process::id()));
    let write = || {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

struct Tileset {
    pixels: Vec<u8>,
    width: usize,
    count: usize,
    palettes: Vec<Vec<Color>>,
    metatiles: Vec<[u16; 8]>,
}

impl Tileset {
    fn index(&self, tile: usize, x: usize, y: usize) -> Option<u8> {
        let row = self.width / TILE;
        let at = (tile / row * TILE + y) * self.width + tile % row * TILE + x;
        self.pixels.get(at).copied()
    }
}

fn indexed_pixels(raw: &[u8]) -> Result<(Vec<u8>, usize, usize)> {
    let mut reader = png::Decoder::new(Cursor::new(raw))
        .read_info()
        .map_err(shown)?;
    let mut packed = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut packed).map_err(shown)?;
    let bits = info.bit_depth as usize;
    let scale = match info.color_type {
        png::ColorType::Indexed => 1,
        png::ColorType::Grayscale if bits <= 8 => 255 / ((1 << bits) - 1),
        _ => return Err("image de tuiles non indexée".into()),
    };
    let (width, height) = (info.width as usize, info.height as usize);
    let mut pixels = Vec::with_capacity(width * height);
    for line in packed.chunks(info.line_size.max(1)).take(height) {
        for x in 0..width {
            let byte = usize::from(*line.get(x * bits / 8).ok_or("image de tuiles tronquée")?);
            let shift = 8 - bits - x * bits % 8;
            pixels.push(((byte >> shift & ((1 << bits) - 1)) * scale) as u8);
        }
    }
    Ok((pixels, width, height))
}

fn palette(raw: &[u8]) -> Result<Vec<Color>> {
    let text = std::str::from_utf8(raw).map_err(shown)?;
    let mut lines = text.lines().skip(2).map(str::trim);
    let count: usize = lines.next().ok_or("palette vide")?.parse().map_err(shown)?;
    let colors: Result<Vec<Color>> = lines
        .take(count)
        .map(|line| {
            let parts: std::result::Result<Vec<u8>, _> =
                line.split_whitespace().map(str::parse).collect();
            let color = parts.map_err(shown)?.try_into();
            color.map_err(|_| "couleur de palette invalide".to_string())
        })
        .collect();
    colors.and_then(|colors| {
        let complete = colors.len() == count;
        complete.then_some(colors).ok_or("palette tronquée".into())
    })
}

fn metatiles(raw: &[u8]) -> Vec<[u16; 8]> {
    let entries = raw.as_chunks::<METATILE>().0.iter().map(|raw| {
        let (words, _) = raw.as_chunks::<2>();
        let mut words = words.iter().map(|word| u16::from_le_bytes(*word));
        std::array::from_fn(|_| words.next().unwrap_or_default())
    });
    entries.collect()
}

struct Canvas {
    pixels: Vec<u8>,
    width: usize,
}

impl Canvas {
    fn set(&mut self, x: usize, y: usize, color: Color) {
        let at = 3 * (y * self.width + x);
        if let Some(pixel) = self.pixels.get_mut(at..at + 3) {
            pixel.copy_from_slice(&color);
        }
    }

    fn png(&self) -> Result<Vec<u8>> {
        let height = self.pixels.len() / 3 / self.width.max(1);
        let side = |size: usize| u32::try_from(size).map_err(shown);
        let mut out = vec![];
        let mut encoder = png::Encoder::new(&mut out, side(self.width)?, side(height)?);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(shown)?;
        writer.write_image_data(&self.pixels).map_err(shown)?;
        writer.finish().map_err(shown)?;
        Ok(out)
    }
}

struct Pair<'a> {
    primary: &'a Tileset,
    secondary: &'a Tileset,
    tiles: usize,
    metatiles: usize,
    palettes: usize,
}

impl Pair<'_> {
    fn draw(&self, canvas: &mut Canvas, left: usize, top: usize, metatile: usize) {
        let entries = match metatile.checked_sub(self.metatiles) {
            None => self.primary.metatiles.get(metatile),
            Some(local) => self.secondary.metatiles.get(local),
        };
        for (i, word) in entries.into_iter().flatten().enumerate() {
            let x = left + i % 2 * TILE;
            let y = top + i / 2 % 2 * TILE;
            self.draw_tile(canvas, x, y, usize::from(*word), i >= 4);
        }
    }

    fn draw_tile(&self, canvas: &mut Canvas, left: usize, top: usize, word: usize, over: bool) {
        let tile = word & 0x3FF;
        let (source, tile) = match tile.checked_sub(self.tiles) {
            None => (self.primary, tile),
            Some(local) => (self.secondary, local),
        };
        if tile >= source.count {
            return;
        }
        let number = word >> 12;
        let owner = if number < self.palettes {
            self.primary
        } else {
            self.secondary
        };
        let colors = owner
            .palettes
            .get(number)
            .or_else(|| self.primary.palettes.first());
        for y in 0..TILE {
            for x in 0..TILE {
                let from_x = if word & 0x400 == 0 { x } else { TILE - 1 - x };
                let from_y = if word & 0x800 == 0 { y } else { TILE - 1 - y };
                let Some(index) = source.index(tile, from_x, from_y) else {
                    continue;
                };
                if over && index == 0 {
                    continue;
                }
                let color = colors.and_then(|colors| colors.get(usize::from(index)));
                canvas.set(left + x, top + y, color.copied().unwrap_or(ABSENT));
            }
        }
    }
}

#[derive(Default)]
struct Memory {
    json: HashMap<PathBuf, Arc<Value>>,
    tilesets: HashMap<PathBuf, Arc<Tileset>>,
    names: HashMap<&'static str, Option<Arc<Names>>>,
    species: HashMap<String, Arc<HashMap<String, u16>>>,
    wild: wild::Cache,
    rom: Option<PathBuf>,
}

struct Shared {
    root: PathBuf,
    fetch: Fetch,
    memory: Mutex<Memory>,
}

#[derive(Clone)]
pub struct Maps(Arc<Shared>);

impl Maps {
    pub fn new(base: &Path, fetch: Fetch) -> Self {
        Self(Arc::new(Shared {
            root: base.join(CACHE),
            fetch,
            memory: Mutex::default(),
        }))
    }

    pub fn set_rom(&self, path: Option<PathBuf>) {
        locked(&self.0.memory).rom = path;
    }

    fn in_cache(&self, path: &Path) -> Result<PathBuf> {
        let full = std::path::absolute(path).map_err(shown)?;
        let root = std::path::absolute(&self.0.root).map_err(shown)?;
        let plain = |path: &Path| PathBuf::from(normal_case(&path.to_string_lossy()));
        let climbs = full.components().any(|part| part == Component::ParentDir);
        if climbs || !plain(&full).starts_with(plain(&root)) {
            return Err(format!(
                "chemin hors du cache des cartes : {}",
                path.display()
            ));
        }
        Ok(full)
    }

    pub fn cached(&self, url: &str, local: &Path) -> Result<Vec<u8>> {
        let local = self.in_cache(local)?;
        if local.exists() {
            return fs::read(local).map_err(shown);
        }
        let data = (self.0.fetch)(url)?;
        write_atomic(&local, &data).map_err(shown)?;
        Ok(data)
    }

    fn asset(&self, repo: &str, remote: &str, local: &str) -> Result<Vec<u8>> {
        let url = format!("https://raw.githubusercontent.com/pret/{repo}/master/{remote}");
        self.cached(&url, &self.0.root.join(repo).join(local))
    }

    fn json(&self, repo: &str, remote: &str, local: &str) -> Result<Value> {
        serde_json::from_slice(&self.asset(repo, remote, local)?).map_err(shown)
    }

    fn kept_json(&self, repo: &str, remote: &str, local: &str) -> Result<Arc<Value>> {
        let key = Path::new(repo).join(local);
        if let Some(known) = locked(&self.0.memory).json.get(&key) {
            return Ok(Arc::clone(known));
        }
        let value = Arc::new(self.json(repo, remote, local)?);
        locked(&self.0.memory).json.insert(key, Arc::clone(&value));
        Ok(value)
    }

    pub fn map_name(&self, game: Game, group: u8, map: u8) -> Result<Option<String>> {
        let groups = self.kept_json(repo(game), "data/maps/map_groups.json", "map_groups.json")?;
        let order = list(&groups, "group_order")?;
        let Some(group) = order.get(usize::from(group)) else {
            return Ok(None);
        };
        let group = group.as_str().ok_or("donnée invalide : group_order")?;
        let names = groups.get(group).and_then(Value::as_array);
        let name = names.and_then(|names| names.get(usize::from(map)));
        Ok(name.and_then(Value::as_str).map(String::from))
    }

    fn map_json(&self, repo: &str, name: &str) -> Result<Value> {
        self.json(
            repo,
            &format!("data/maps/{name}/map.json"),
            &format!("assets/maps/{name}.json"),
        )
    }

    fn sections(&self, repo: &str) -> Result<Vec<Value>> {
        let sections = self.json(
            repo,
            "src/data/region_map/region_map_sections.json",
            "assets/region_map_sections.json",
        )?;
        list(&sections, "map_sections").cloned()
    }

    fn tileset(&self, repo: &str, symbol: &str) -> Result<Arc<Tileset>> {
        let names = folder_names(symbol);
        let places = names
            .iter()
            .flat_map(|name| [("primary", name), ("secondary", name)]);
        for (kind, name) in places {
            let remote = format!("data/tilesets/{kind}/{name}");
            let local = format!("assets/tilesets/{kind}/{name}");
            let parent = match remote.rsplit_once('/') {
                Some((parent, _)) if name.contains('/') => parent,
                _ => remote.as_str(),
            };
            let entries = self.asset(
                repo,
                &format!("{parent}/metatiles.bin"),
                &format!("{local}/metatiles.bin"),
            );
            let Ok(entries) = entries else {
                continue;
            };
            let image = self.asset(
                repo,
                &format!("{remote}/tiles.png"),
                &format!("{local}/tiles.png"),
            )?;
            let palettes: Result<Vec<Vec<u8>>> = (0..16)
                .map(|i| {
                    let file = format!("palettes/{i:02}.pal");
                    self.asset(
                        repo,
                        &format!("{remote}/{file}"),
                        &format!("{local}/{file}"),
                    )
                })
                .collect();
            let palettes = palettes?;
            let key = Path::new(repo).join(&local);
            if let Some(known) = locked(&self.0.memory).tilesets.get(&key) {
                return Ok(Arc::clone(known));
            }
            let (pixels, width, height) = indexed_pixels(&image)?;
            let palettes: Result<Vec<_>> = palettes.iter().map(|raw| palette(raw)).collect();
            let tileset = Arc::new(Tileset {
                pixels,
                width,
                count: (width / TILE) * (height / TILE),
                palettes: palettes?,
                metatiles: metatiles(&entries),
            });
            let mut memory = locked(&self.0.memory);
            memory.tilesets.insert(key, Arc::clone(&tileset));
            return Ok(tileset);
        }
        let last = names.last().map_or("", String::as_str);
        Err(format!(
            "tileset folder not found in primary or secondary: {last}"
        ))
    }

    fn image_paths(&self, repo: &str, name: &str) -> Result<(PathBuf, PathBuf)> {
        let folder = self.0.root.join(repo).join("images");
        let file = |kind: &str| self.in_cache(&folder.join(format!("{name}.{kind}")));
        Ok((file("png")?, file("json")?))
    }

    pub fn image(&self, game: Game, name: &str, log: &Log) -> Result<Drawn> {
        let repo = repo(game);
        let (image, meta) = self.image_paths(repo, name)?;
        let drawn = |width, height| Drawn {
            image: format!("/{CACHE}/{repo}/images/{name}.png"),
            width,
            height,
        };
        if image.exists() && meta.exists() {
            let meta = fs::read(meta).map_err(shown)?;
            let meta: Value = serde_json::from_slice(&meta).map_err(shown)?;
            return Ok(drawn(size(&meta, "width")?, size(&meta, "height")?));
        }
        log(&format!("Rendu de la carte {name}..."));
        let map = self.map_json(repo, name)?;
        let wanted = text(&map, "layout")?;
        let layouts = self.kept_json(repo, "data/layouts/layouts.json", "layouts.json")?;
        let mut known = list(&layouts, "layouts")?.iter().rev();
        let is_wanted = |layout: &&Value| layout.get("id").and_then(Value::as_str) == Some(wanted);
        let layout = known.find(is_wanted).ok_or("plan de carte inconnu")?;
        let (width, height) = (size(layout, "width")?, size(layout, "height")?);
        let primary = self.tileset(repo, text(layout, "primary_tileset")?)?;
        let secondary = self.tileset(repo, text(layout, "secondary_tileset")?)?;
        let blocks = text(layout, "blockdata_filepath")?;
        let cells = self.asset(repo, blocks, &format!("assets/{blocks}"))?;
        let (columns, lines) = (width as usize, height as usize);
        let count = columns.checked_mul(lines).filter(|n| *n <= cells.len() / 2);
        let count = count.ok_or("plan de carte tronqué")?;
        let (tiles, metatiles, palettes) = if repo == "pokefirered" {
            (640, 640, 7)
        } else {
            (512, 512, 6)
        };
        let pair = Pair {
            primary: &primary,
            secondary: &secondary,
            tiles,
            metatiles,
            palettes,
        };
        let mut canvas = Canvas {
            pixels: vec![0; 3 * METATILE * METATILE * count],
            width: columns * METATILE,
        };
        for i in 0..count {
            let raw = crate::bytes::u16_at(&cells, 2 * i).unwrap_or_default();
            let left = i % columns * METATILE;
            let top = i / columns * METATILE;
            pair.draw(&mut canvas, left, top, usize::from(raw & 0x3FF));
        }
        write_atomic(&image, &canvas.png()?).map_err(shown)?;
        let sides = dumps(&json!({"width": width, "height": height}));
        write_atomic(&meta, &sides).map_err(shown)?;
        Ok(drawn(width, height))
    }

    fn species(&self, repo: &str) -> Result<Arc<HashMap<String, u16>>> {
        if let Some(known) = locked(&self.0.memory).species.get(repo) {
            return Ok(Arc::clone(known));
        }
        let raw = self.asset(repo, "include/constants/species.h", "species.h")?;
        let raw = String::from_utf8(raw).map_err(shown)?;
        let pattern = Regex::new(r"#define\s+(SPECIES_\w+)\s+([0-9]+)").map_err(shown)?;
        let found = pattern.captures_iter(&raw).filter_map(|found| {
            let (_, [name, number]) = found.extract();
            Some((name.to_string(), number.parse().ok()?))
        });
        let species = Arc::new(found.collect());
        let mut memory = locked(&self.0.memory);
        memory.species.insert(repo.into(), Arc::clone(&species));
        Ok(species)
    }

    pub fn encounters(&self, game: Game, map: &str) -> Result<Option<Map<String, Value>>> {
        let repo = repo(game);
        let tables = self.kept_json(
            repo,
            "src/data/wild_encounters.json",
            "wild_encounters.json",
        )?;
        let groups = list(&tables, "wild_encounter_groups")?.iter();
        let used = groups.filter(|group| group.get("for_maps") == Some(&Value::Bool(true)));
        let mut entries = used
            .filter_map(|group| group.get("encounters")?.as_array())
            .flatten();
        let is_map = |entry: &&Value| entry.get("map").and_then(Value::as_str) == Some(map);
        let Some(entry) = entries.rfind(is_map) else {
            return Ok(None);
        };
        let species = self.species(repo)?;
        let rows = |mons: &[Value], rates: &[u8]| -> Result<Value> {
            let mut out = vec![];
            for (mon, rate) in mons.iter().zip(rates) {
                let internal = species.get(text(mon, "species")?);
                if let Some(dex) = internal.and_then(|id| gen3_national(*id)) {
                    out.push(json!({"species": dex, "minLevel": field(mon, "min_level")?,
                        "maxLevel": field(mon, "max_level")?, "rate": rate}));
                }
            }
            Ok(out.into())
        };
        let mut out = Map::new();
        for (key, name, rates) in [
            ("land_mons", "land", LAND),
            ("water_mons", "water", WATER),
            ("rock_smash_mons", "rockSmash", WATER),
        ] {
            if let Some(table) = entry.get(key) {
                out.insert(name.into(), rows(list(table, "mons")?, rates)?);
            }
        }
        if let Some(table) = entry.get("fishing_mons") {
            let mons = list(table, "mons")?;
            for (rod, first, end) in ROD_SLOTS {
                let end_known = end.min(mons.len());
                let mons = mons.get(first..end_known).unwrap_or_default();
                let rates = RODS.get(first..end).unwrap_or_default();
                out.insert(rod.into(), rows(mons, rates)?);
            }
        }
        Ok((!out.is_empty()).then_some(out))
    }

    fn read_names(&self, game: Game, folders: &[PathBuf]) -> Option<Names> {
        let known = locked(&self.0.memory).rom.clone();
        let rom = fs::read(find_rom(game, known.as_deref(), folders)?).ok()?;
        let sections = self.sections(repo(game)).ok()?;
        let glyphs = self
            .asset("pokeemerald", "charmap.txt", "charmap.txt")
            .ok()?;
        let glyphs = charmap(std::str::from_utf8(&glyphs).ok()?);
        read_names(game, &rom, &sections, &glyphs)
    }

    fn names(&self, game: Game, folders: &[PathBuf]) -> Option<Arc<Names>> {
        if let Some(known) = locked(&self.0.memory).names.get(game.key()) {
            return known.clone();
        }
        let names = self.read_names(game, folders).map(Arc::new);
        let mut memory = locked(&self.0.memory);
        memory.names.insert(game.key(), names.clone());
        names
    }

    pub fn zone_display_name(&self, game: Game, name: &str, folders: &[PathBuf]) -> String {
        let read = || {
            let map = self.map_json(repo(game), name).ok()?;
            let sections = self.sections(repo(game)).ok()?;
            let names = self.names(game, folders);
            zone_name(names.as_deref(), &sections, &map, name)
        };
        read().unwrap_or_else(|| display_name(name))
    }

    fn soul_area(&self, repo: &str, map: &Value) -> Option<usize> {
        let sections = self.sections(repo).ok()?;
        let wanted = map.get("region_map_section")?;
        let mut ids = sections.iter().map(|section| section.get("id"));
        ids.position(|id| id == Some(wanted))
    }

    pub fn bundle(
        &self,
        game: Game,
        (group, map): (u8, u8),
        folders: &[PathBuf],
        log: &Log,
        worker: Option<&Worker>,
    ) -> Result<Option<SharedBundle>> {
        let Some(name) = self.map_name(game, group, map)? else {
            return Ok(None);
        };
        let info = self.map_json(repo(game), &name)?;
        let mut encounters = self.encounters(game, text(&info, "id")?)?;
        let rom = locked(&self.0.memory).rom.clone();
        if let Some(rom) = rom.filter(|rom| is_game(rom, game)) {
            match locked(&self.0.memory).wild.load(&rom) {
                Ok(wild) => encounters = wild.encounters(group, map),
                Err(error) => log(&format!(
                    "Rencontres de la ROM aléatoire illisibles : {error}"
                )),
            }
        }
        let underwater =
            info.get("map_type").and_then(Value::as_str) == Some("MAP_TYPE_UNDERWATER");
        let mut bundle = Map::new();
        for (key, value) in [
            ("name", json!(name)),
            (
                "displayName",
                self.zone_display_name(game, &name, folders).into(),
            ),
            ("image", Value::Null),
            ("width", Value::Null),
            ("height", Value::Null),
            ("encounters", json!(encounters)),
            ("underwater", underwater.into()),
            ("soulArea", json!(self.soul_area(repo(game), &info))),
        ] {
            bundle.insert(key.into(), value);
        }
        let cached = || {
            let paths = self.image_paths(repo(game), &name);
            paths.is_ok_and(|(image, meta)| image.exists() && meta.exists())
        };
        let (maps, drawn, progress) = (self.clone(), name.clone(), Arc::clone(log));
        let draw = move || maps.image(game, &drawn, &progress);
        let (failed_name, failed) = (name.clone(), Arc::clone(log));
        let failed = move |error: String| {
            failed(&format!("Erreur rendu minimap ({failed_name}): {error}"));
        };
        Ok(Some(fill(bundle, cached, draw, failed, worker)))
    }
}

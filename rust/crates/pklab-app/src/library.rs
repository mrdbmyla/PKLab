use crate::app::{held, App};
use crate::py::{self, Broken, Outcome};
use crate::settings;
use indexmap::IndexMap;
use pklab_rom::report::{side_path, side_threshold};
use pklab_rom::rom_finder::{base_tid, identify_file};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const ENGINES: [&str; 3] = ["melonds", "mgba", "azahar"];
pub const GBC: &[&str] = &[".gbc", ".gb"];
pub const CTR: &[&str] = &[".3ds", ".cci", ".cxi"];
const GBA: [(&str, &str); 5] = [
    ("POKEMON EMER", "EMERALD"),
    ("POKEMON FIRE", "FIRERED"),
    ("POKEMON LEAF", "LEAFGREEN"),
    ("POKEMON RUBY", "RUBY"),
    ("POKEMON SAPP", "SAPPHIRE"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rom {
    pub path: String,
    pub game: String,
    pub engine: &'static str,
}

impl Rom {
    fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "game": self.game,
            "name": py::base_name(&self.path),
            "engine": self.engine,
        })
    }

    fn with_odds(&self) -> Value {
        let mut out = self.to_json();
        if let Some(out) = out.as_object_mut() {
            out.insert("odds".into(), self.odds().into());
        }
        out
    }

    fn odds(&self) -> String {
        match side_threshold(Path::new(&self.path)) {
            8 if self.engine == "azahar" => "1 / 4096".into(),
            8 => "1 / 8192".into(),
            0x10000.. => "100 %".into(),
            other => format!("1 / {}", pklab_rom::py::round(65536.0 / other as f64)),
        }
    }
}

pub fn engines() -> Value {
    let row = |key: &str, label: &str, exts: &[&str]| json!({"key": key, "label": label, "romExt": exts.first(), "romExts": exts});
    json!([
        row("melonds", "melonDS", &[".nds"]),
        row("mgba", "mGBA", &[".gba", ".gbc", ".gb"]),
        row("azahar", "Azahar", CTR),
    ])
}

fn head(path: &str, size: u64) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    File::open(path)
        .ok()?
        .take(size)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

pub fn title_id(path: &str) -> Option<u64> {
    let head = head(path, 0x120)?;
    let card = head.get(0x100..0x104) == Some(b"NCSD");
    let bytes = head.get(if card { 0x108..0x110 } else { 0x118..0x120 })?;
    let id = u64::from_le_bytes(bytes.try_into().ok()?);
    (id != 0).then_some(id)
}

pub fn nds_title(path: &str) -> Option<String> {
    head(path, 12).map(|head| pklab_rom::nds::title(&head))
}

pub fn gba_title(path: &str) -> Option<String> {
    head(path, 0xAC).map(|head| pklab_rom::gba::title(&head))
}

pub fn gba_key(title: &str) -> Option<&'static str> {
    GBA.iter()
        .find(|(known, _)| *known == title)
        .map(|(_, key)| *key)
}

pub fn gbc_key(path: &str) -> Option<&'static str> {
    if !py::ends_with(path, GBC) {
        return None;
    }
    identify_file(Path::new(path)).map(|(_, game)| game)
}

pub fn scan(app: &App, engine: &str) -> Vec<String> {
    if !ENGINES.contains(&engine) {
        return Vec::new();
    }
    let found = app.index.roms(Some(engine));
    found.into_iter().map(|rom| rom.path).collect()
}

fn scan_all(app: &App) -> Vec<String> {
    let mut out = Vec::new();
    for engine in ENGINES {
        out.extend(scan(app, engine));
    }
    out
}

fn shiny_rom(path: &str) -> Option<Rom> {
    if path.is_empty() || !Path::new(path).is_file() {
        return None;
    }
    let (game, engine) = if py::ends_with(path, &[".nds"]) {
        let key = nds_title(path)?;
        let known = pklab_rom::gen5::rom::paths(&key).is_some()
            || pklab_rom::gen4::rom::paths(&key).is_some();
        (known.then_some(key)?, "melonds")
    } else if py::ends_with(path, &[".gba"]) {
        (gba_key(&gba_title(path)?)?.to_string(), "mgba")
    } else if py::ends_with(path, GBC) {
        (gbc_key(path)?.to_string(), "mgba")
    } else if py::ends_with(path, CTR) {
        let (engine, game) = identify_file(Path::new(path))?;
        (game.to_string(), (engine == "azahar").then_some(engine)?)
    } else {
        return None;
    };
    Some(Rom {
        path: path.to_string(),
        game,
        engine,
    })
}

fn is_random_copy(path: &str) -> bool {
    static NAME: OnceLock<Option<Regex>> = OnceLock::new();
    let name = NAME.get_or_init(|| Regex::new(r"\((Aleatoire|Aleatorio|Random) \d").ok());
    let named = name
        .as_ref()
        .is_some_and(|name| name.is_match(py::base_name(path)));
    named || side_path(Path::new(py::stem(path))).is_file()
}

fn rando_rom(path: &str) -> Option<Rom> {
    let rom = shiny_rom(path)?;
    let kept = match rom.engine {
        "mgba" => !is_random_copy(path),
        "azahar" => title_id(path).is_some_and(|id| base_tid(id) == id),
        _ => true,
    };
    kept.then_some(rom)
}

fn gather(app: &App, picked: &[String], read: fn(&str) -> Option<Rom>) -> Vec<Rom> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in scan_all(app).iter().chain(picked) {
        if let Some(rom) = read(path) {
            if seen.insert(pklab_live::paths::normal_case(path)) {
                out.push(rom);
            }
        }
    }
    out
}

pub fn rando_roms(app: &App) -> Vec<Rom> {
    let picked = app.picked().rando.clone();
    gather(app, &picked, rando_rom)
}

pub fn shiny_roms(app: &App) -> Vec<Rom> {
    let picked = app.picked().shiny.clone();
    gather(app, &picked, shiny_rom)
}

pub fn known_shiny_rom(path: &str) -> Option<Rom> {
    shiny_rom(path)
}

pub fn rando_list(app: &App) -> Value {
    rando_roms(app).iter().map(Rom::to_json).collect()
}

pub fn shiny_list(app: &App) -> Value {
    shiny_roms(app).iter().map(Rom::with_odds).collect()
}

pub fn pick_rando(app: &App) -> Value {
    let Some(path) = pick_rom(app) else {
        return json!({"ok": false, "cancelled": true});
    };
    let Some(rom) = rando_rom(&path) else {
        return json!({"ok": false, "error": "Cette ROM n'est pas prise en charge (Pokémon 2G à 7G d'origine)"});
    };
    crate::app::remember(&mut app.picked().rando, &path);
    json!({"ok": true, "rom": rom.to_json()})
}

pub fn pick_shiny(app: &App) -> Value {
    let Some(path) = pick_rom(app) else {
        return json!({"ok": false, "cancelled": true});
    };
    let Some(rom) = shiny_rom(&path) else {
        return json!({"ok": false, "error": "Cette ROM n'est pas prise en charge (Pokémon 2G à 7G)"});
    };
    crate::app::remember(&mut app.picked().shiny, &path);
    json!({"ok": true, "rom": rom.with_odds()})
}

fn kinds(app: &App, label: &str, exts: &[&str]) -> Vec<(String, Vec<String>)> {
    let every = app.say("Tous les fichiers (*.*)");
    let every = every.replace("(*.*)", "").trim().to_string();
    vec![
        (
            label.to_string(),
            exts.iter()
                .map(|ext| ext.trim_start_matches('.').to_string())
                .collect(),
        ),
        (every, vec!["*".into()]),
    ]
}

pub fn ask(app: &App, label: &str, exts: &[&str], folder: Option<PathBuf>) -> crate::desktop::Ask {
    crate::desktop::Ask {
        folder,
        name: None,
        kinds: kinds(app, label, exts),
    }
}

pub fn pick_rom(app: &App) -> Option<String> {
    let exts = [".3ds", ".cci", ".cxi", ".gb", ".gba", ".gbc", ".nds"];
    let ask = ask(app, "ROM", &exts, app.paths.test_roms.clone());
    let path = app.desktop.open_file(ask)?;
    app.paths.in_test_library(&path).then_some(path)
}

pub fn is_trade_only(path: &str) -> bool {
    let side = side_path(Path::new(py::stem(path)));
    head(&py::text(&side), 18).is_some_and(|head| head == br#"{"tradeOnly":true,"#)
}

fn seed_of(report: &Path) -> Option<u64> {
    static LINE: OnceLock<Option<Regex>> = OnceLock::new();
    let line = LINE.get_or_init(|| Regex::new(r"^\s*[^\s:]+\s*:\s*([0-9]+)\b").ok());
    let rows = BufReader::new(File::open(report).ok()?).lines().take(4);
    for row in rows {
        if let Some(found) = line.as_ref()?.captures(&row.ok()?) {
            return found.get(1)?.as_str().parse().ok();
        }
    }
    None
}

pub struct Created {
    pub path: String,
    pub report: Option<String>,
    date: i64,
    json: Value,
}

fn created_rom(path: &str) -> std::io::Result<Option<Created>> {
    let stem = py::stem(path);
    let rando = side_path(Path::new(stem)).is_file();
    if !rando && !py::with(stem, ".shiny.json").is_file() {
        return Ok(None);
    }
    let Some(rom) = shiny_rom(path) else {
        return Ok(None);
    };
    let report = py::with(stem, ".txt");
    let report = (rando && report.is_file()).then_some(report);
    let info = std::fs::metadata(path)?;
    let date = info.created().or_else(|_| info.modified())?;
    let date = (py::seconds(date) * 1000.0) as i64;
    let seed = report.as_deref().and_then(seed_of);
    let report = report.map(|report| py::text(&report));
    let json = json!({
        "path": path,
        "name": py::base_name(stem),
        "game": rom.game,
        "engine": rom.engine,
        "kind": if rando { "rando" } else { "shiny" },
        "tradeOnly": rando && is_trade_only(path),
        "odds": rom.odds(),
        "seed": seed,
        "report": report,
        "date": date,
    });
    Ok(Some(Created {
        path: path.to_string(),
        report,
        date,
        json,
    }))
}

fn roms_in(folder: &str) -> std::io::Result<Vec<String>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        let known = [".nds", ".gba", ".gbc", ".gb", ".3ds", ".cci", ".cxi"];
        if py::ends_with(&name, &known) {
            out.push(py::text(&Path::new(folder).join(name)));
        }
    }
    Ok(out)
}

pub fn created_roms(app: &App) -> Vec<Created> {
    let mut paths = scan_all(app);
    {
        let picked = app.picked();
        paths.extend(picked.rando.iter().chain(&picked.shiny).cloned());
    }
    for folder in settings::created_folders(app) {
        match roms_in(&folder) {
            Ok(found) => paths.extend(found),
            Err(error) => app.log.ignored(&error),
        }
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in paths {
        if !seen.insert(py::same_file_key(&path)) {
            continue;
        }
        match created_rom(&path) {
            Ok(rom) => out.extend(rom),
            Err(error) => app.log.ignored(&error),
        }
    }
    out.sort_by_key(|rom| std::cmp::Reverse(rom.date));
    out
}

pub fn created_list(app: &App) -> Value {
    created_roms(app).into_iter().map(|rom| rom.json).collect()
}

fn trash(app: &App, path: &str) -> bool {
    let stem = py::stem(path);
    let sides = [
        side_path(Path::new(stem)),
        py::with(stem, ".shiny.json"),
        py::with(stem, ".txt"),
    ];
    let mods = [".exefsdir", ".romfsdir"].map(|suffix| py::with(path, suffix));
    let sides = sides.into_iter().filter(|side| side.is_file());
    let mods = mods.into_iter().filter(|folder| folder.is_dir());
    let mut files = vec![py::absolute(path)];
    files.extend(sides.chain(mods).map(|side| py::absolute(&py::text(&side))));
    app.desktop.trash(&files)
}

pub fn delete_created(app: &App, data: &Value) -> Value {
    const MISSING: &str = "ROM introuvable";
    let several = data.get("paths").is_some();
    let one = [py::field(data, "path").clone()];
    let wanted = match data.get("paths") {
        Some(Value::Array(paths)) => paths.as_slice(),
        Some(_) => &[],
        None => one.as_slice(),
    };
    let paths: Option<Vec<&str>> = wanted
        .iter()
        .map(|path| path.as_str().filter(|path| !path.is_empty()))
        .collect();
    let Some(paths) = paths.filter(|paths| !paths.is_empty()) else {
        return json!({"ok": false, "error": MISSING});
    };
    let requested: IndexMap<String, &str> = paths
        .into_iter()
        .map(|path| (py::same_file_key(path), path))
        .collect();
    let (mut deleted, mut failed) = (Vec::new(), Vec::new());
    let alone = held(&app.deleting);
    let created = created_roms(app);
    let playing = app
        .live
        .playing()
        .map(|playing| py::same_file_key(&playing.rom));
    for (key, path) in requested {
        let target = created
            .iter()
            .find(|rom| py::same_file_key(&rom.path) == key);
        match target {
            None => failed.push((path, MISSING)),
            Some(rom) if playing.as_ref() != Some(&key) && trash(app, &rom.path) => {
                deleted.push(path);
            }
            Some(_) => failed.push((
                path,
                "Impossible de la mettre à la corbeille (ROM ouverte ?)",
            )),
        }
    }
    drop(alone);
    if several {
        let rows: Vec<Value> = failed
            .iter()
            .map(|(path, error)| json!({"path": path, "error": error}))
            .collect();
        return json!({"ok": rows.is_empty(), "deleted": deleted, "failed": rows});
    }
    match failed.first() {
        Some((_, error)) => json!({"ok": false, "error": error}),
        None => json!({"ok": true}),
    }
}

pub fn act_on_created(app: &App, data: &Value) -> Outcome<bool> {
    let path = py::path_field(data)?;
    if path.is_empty() {
        return Ok(false);
    }
    let key = py::same_file_key(path);
    let found = created_roms(app)
        .into_iter()
        .find(|rom| py::same_file_key(&rom.path) == key);
    let Some(rom) = found else {
        return Ok(false);
    };
    let failed = |error: std::io::Error| Broken(error.to_string());
    match (py::field(data, "what").as_str(), &rom.report) {
        (Some("folder"), _) => app.desktop.reveal(&rom.path).map_err(failed)?,
        (Some("report"), Some(report)) => {
            app.desktop.open(report).map_err(failed)?;
            true
        }
        _ => return Ok(false),
    };
    Ok(true)
}

pub fn open_report(app: &App, data: &Value) -> Outcome<bool> {
    let path = py::path_field(data)?;
    if !path.ends_with(".txt") || !Path::new(path).is_file() {
        return Ok(false);
    }
    let folder = py::folder(path);
    if !rando_roms(app)
        .iter()
        .any(|rom| py::folder(&rom.path) == folder)
    {
        return Ok(false);
    }
    app.desktop
        .open(path)
        .map_err(|error| Broken(error.to_string()))?;
    Ok(true)
}

pub fn used_title_ids(app: &App, paths: &[&str]) -> Vec<u64> {
    let mut files: BTreeSet<String> = scan(app, "azahar").into_iter().collect();
    let mut folders: BTreeSet<String> = settings::created_folders(app).into_iter().collect();
    folders.extend(
        paths
            .iter()
            .map(|path| py::folder(&py::absolute(path)).to_string()),
    );
    for folder in folders {
        let found = roms_in(&folder).unwrap_or_default();
        files.extend(found.into_iter().filter(|path| py::ends_with(path, CTR)));
    }
    let used: BTreeSet<u64> = files.iter().filter_map(|path| title_id(path)).collect();
    used.into_iter().collect()
}

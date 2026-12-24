use crate::app::{held, remember, App};
use crate::library::{self, title_id, Rom};
use crate::py::{self, Broken, Outcome};
use crate::{files, saves, settings, states};
use pklab_rom::ctr::Azahar;
use pklab_rom::report::side_path;
use pklab_rom::{shiny_patch, trade_rom};
use serde_json::{json, Map, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

const UNKNOWN: &str = "ROM introuvable ou non prise en charge";

fn refused(error: impl std::fmt::Display) -> Value {
    json!({"ok": false, "error": error.to_string()})
}

fn sheet_number(game: &str) -> u8 {
    match game {
        "POKEMON B2" | "POKEMON W2" => 14,
        "POKEMON D" | "POKEMON P" => 8,
        "POKEMON PL" => 9,
        "POKEMON HG" | "POKEMON SS" => 10,
        "RUBY" | "SAPPHIRE" => 5,
        "EMERALD" => 6,
        "FIRERED" | "LEAFGREEN" => 7,
        "GOLD" | "SILVER" => 3,
        "CRYSTAL" => 4,
        "POKEMON X" | "POKEMON Y" => 15,
        "POKEMON OR" | "POKEMON AS" => 16,
        "POKEMON S" | "POKEMON M" => 17,
        "POKEMON US" | "POKEMON UM" => 18,
        _ => 11,
    }
}

fn sheet_path(app: &App, game: &str) -> PathBuf {
    let name = format!("data/fiche/vg_{}.json", sheet_number(game));
    app.paths.resource(&name)
}

fn read_json(path: &Path) -> io::Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn wanted_name(data: &Value) -> String {
    let name: String = py::words(data, "name")
        .chars()
        .filter(|c| !r#"<>:"/\|?*"#.contains(*c) && *c >= ' ')
        .collect();
    name.trim().trim_end_matches('.').to_string()
}

fn new_path(source: &str, data: &Value) -> Result<Option<String>, &'static str> {
    let name = wanted_name(data);
    if name.is_empty() {
        return Ok(None);
    }
    if name.chars().count() > 100 {
        return Err("Nom trop long (100 caractères maximum)");
    }
    let name = name + py::split_ext(source).1;
    let out = py::text(&Path::new(py::folder(source)).join(name));
    if py::same_file_key(&out) == py::same_file_key(source) {
        return Err("Ce nom est celui de la ROM d'origine : choisis-en un autre");
    }
    if Path::new(&out).exists() {
        return Err("Une ROM porte déjà ce nom dans ce dossier : choisis-en un autre");
    }
    Ok(Some(out))
}

fn copy_save(source: &str, out: &str) -> io::Result<bool> {
    let [from, to] = [source, out].map(|rom| py::with(py::stem(rom), ".sav"));
    if !from.is_file() || to.exists() {
        return Ok(false);
    }
    files::copy(&from, &to)?;
    Ok(true)
}

fn copy_azahar_save(app: &App, source: &str, out: &str) -> io::Result<bool> {
    let folder = |rom: &str| {
        let save = states::azahar_save(app, title_id(rom)?);
        Some((save.parent()?.parent()?.to_path_buf(), save))
    };
    let (Some((from, save)), Some((to, _))) = (folder(source), folder(out)) else {
        return Err(io::Error::other("ROM 3DS illisible"));
    };
    if !save.is_file() || to.exists() {
        return Ok(false);
    }
    files::copy_folder(&from, &to)?;
    Ok(true)
}

fn copy_any_save(app: &App, rom: &Rom, out: &str) -> io::Result<bool> {
    if rom.engine == "azahar" {
        copy_azahar_save(app, &rom.path, out)
    } else {
        copy_save(&rom.path, out)
    }
}

fn known_path(data: &Value) -> Outcome<&str> {
    match py::given(data, "path") {
        Some(Value::String(path)) => Ok(path),
        Some(Value::Array(_) | Value::Object(_)) => Err(Broken::kind("chemin")),
        _ => Ok(""),
    }
}

fn number(value: Option<&Value>) -> Outcome<Option<i128>> {
    match value {
        None => Ok(Some(0)),
        Some(value @ (Value::Array(_) | Value::Object(_))) => {
            Err(Broken(format!("nombre attendu : {}", py::shown(value))))
        }
        Some(value) => Ok(py::int(value)),
    }
}

fn whole(number: i128) -> Value {
    i64::try_from(number).map_or_else(
        |_| u64::try_from(number).map_or_else(|_| json!(number as f64), Value::from),
        Value::from,
    )
}

fn options(data: &Value) -> Outcome<Option<Value>> {
    let mut options = match py::given(data, "options") {
        None => Map::new(),
        Some(Value::Object(options)) => options.clone(),
        Some(_) => return Err(Broken::kind("options")),
    };
    let seed = options
        .get("seed")
        .filter(|seed| py::truthy(seed) && !py::shown(seed).trim().is_empty());
    let seed = match seed {
        None => Value::Null,
        seed => match number(seed)? {
            Some(seed) => whole(seed),
            None => return Ok(None),
        },
    };
    options.insert("seed".into(), seed);
    for key in ["wildLevels", "trainerLevels"] {
        let level = options.get(key).filter(|level| py::truthy(level));
        let Some(level) = number(level)? else {
            return Ok(None);
        };
        options.insert(key.into(), whole(level));
    }
    Ok(Some(Value::Object(options)))
}

pub fn randomize(app: &App, data: &Value) -> Outcome<Value> {
    let path = known_path(data)?;
    let rom = library::rando_roms(app)
        .into_iter()
        .find(|rom| rom.path == path);
    let Some(rom) = rom else {
        return Ok(refused(UNKNOWN));
    };
    let Some(options) = options(data)? else {
        return Ok(refused(
            "La graine et les pourcentages doivent être des nombres",
        ));
    };
    let sheet = read_json(&sheet_path(app, &rom.game))
        .map_err(|error| app.log.ignored(&error))
        .ok();
    let out = match new_path(path, data) {
        Ok(out) => out,
        Err(error) => return Ok(refused(error)),
    };
    let out = out.map(PathBuf::from);
    let resources = app.rom_resources();
    let made = if rom.engine == "azahar" {
        let wanted = out.as_deref().map(py::text).unwrap_or_default();
        let used = library::used_title_ids(app, &[path, &wanted]);
        let azahar = Azahar {
            folder: &app.paths.azahar(),
            used: &used,
        };
        let source = Path::new(path);
        pklab_rom::randomize_ctr(&resources, source, &options, out.as_deref(), sheet, &azahar)
    } else {
        pklab_rom::randomize(&resources, Path::new(path), &options, out.as_deref(), sheet)
    };
    let (out, report, summary) = match made {
        Ok(made) => made,
        Err(error) => return Ok(refused(error)),
    };
    let out = py::text(&out);
    let mut copied = false;
    if py::given(data, "copySave").is_some() {
        copied = copy_any_save(app, &rom, &out).map_err(|error| Broken(error.to_string()))?;
    }
    settings::remember_created(app, &out);
    if py::given(data, "nuzlocke").is_some() {
        let mut tracker = held(&app.tracker);
        if let Err(error) = tracker.edit(&out, Some(true), None, py::now()) {
            app.log.ignored(&error);
        }
    }
    remember(&mut app.picked().shiny, &out);
    Ok(json!({
        "ok": true,
        "out": out,
        "report": py::text(&report),
        "saveCopied": copied,
        "engine": rom.engine,
        "seed": whole(summary.seed),
        "game": rom.game,
        "changes": summary.changes,
        "starters": summary.starters,
    }))
}

pub fn make_shiny(app: &App, data: &Value) -> Outcome<Value> {
    let path = known_path(data)?;
    let rom = library::shiny_roms(app)
        .into_iter()
        .find(|rom| rom.path == path);
    let Some(rom) = rom else {
        return Ok(refused(UNKNOWN));
    };
    let value = py::words(data, "value");
    let value = value.trim();
    let ctr = rom.engine == "azahar";
    let label = if ctr {
        shiny_patch::ctr_resolve(value).map(|odds| odds.label)
    } else {
        shiny_patch::resolve(value, py::ends_with(path, &[".nds"])).map(|odds| odds.label)
    };
    let label = match label {
        Ok(label) => label,
        Err(error) => return Ok(refused(error)),
    };
    let out = match new_path(path, data) {
        Ok(Some(out)) => out,
        Ok(None) => {
            let (stem, ext) = py::split_ext(path);
            let label = label.replace(" / ", "-").replace(" %", "pc");
            let out = format!("{stem} (Shiny {label}){ext}");
            if Path::new(&out).exists() {
                return Ok(refused(
                    "Une ROM porte déjà ce nom dans ce dossier : donne-lui un nom",
                ));
            }
            out
        }
        Err(error) => return Ok(refused(error)),
    };
    let used = if ctr {
        library::used_title_ids(app, &[path, &out])
    } else {
        Vec::new()
    };
    let azahar = Azahar {
        folder: &app.paths.azahar(),
        used: &used,
    };
    let made = shiny_patch::make_shiny_rom(Path::new(path), Path::new(&out), value, &azahar);
    let change = match made {
        Ok(change) => change,
        Err(error) => return Ok(refused(error)),
    };
    let mut copied = false;
    if py::given(data, "copySave").is_some() {
        copied = copy_any_save(app, &rom, &out).map_err(|error| Broken(error.to_string()))?;
    }
    settings::remember_created(app, &out);
    Ok(json!({
        "ok": true,
        "out": out,
        "change": change,
        "saveCopied": copied,
        "engine": rom.engine,
        "game": rom.game,
    }))
}

fn trade_stem(stem: &str, engine: &str) -> String {
    if !cfg!(windows) || engine != "melonds" {
        return format!("{stem} (Sans échange)");
    }
    let name: String = py::base_name(stem).nfkd().filter(char::is_ascii).collect();
    let name = name.trim_matches([' ', '.']);
    let name = if name.is_empty() { "Pokemon" } else { name };
    let folder = Path::new(py::folder(stem));
    py::text(&folder.join(format!("{name} (Sans echange)")))
}

struct Targets {
    rom: PathBuf,
    sheet: PathBuf,
    save: PathBuf,
    exefs: PathBuf,
    romfs: PathBuf,
    state: PathBuf,
}

impl Targets {
    fn new(stem: &str, ext: &str) -> Self {
        let rom = format!("{stem}{ext}");
        Self {
            sheet: side_path(Path::new(stem)),
            save: py::with(stem, ".sav"),
            exefs: py::with(&rom, ".exefsdir"),
            romfs: py::with(&rom, ".romfsdir"),
            state: py::with(stem, ".ml1"),
            rom: rom.into(),
        }
    }

    fn free(&self) -> bool {
        ![
            &self.rom,
            &self.sheet,
            &self.save,
            &self.exefs,
            &self.romfs,
            &self.state,
        ]
        .into_iter()
        .any(|path| files::exists(path))
    }
}

fn move_all(stages: &[(PathBuf, PathBuf)]) -> io::Result<()> {
    let mut moved: Vec<(&PathBuf, &PathBuf)> = Vec::new();
    for (from, to) in stages {
        let done = if files::exists(to) {
            Err(io::Error::from(io::ErrorKind::AlreadyExists))
        } else {
            fs::rename(from, to)
        };
        if let Err(error) = done {
            for (from, to) in moved.into_iter().rev() {
                fs::rename(to, from)?;
            }
            return Err(error);
        }
        moved.push((from, to));
    }
    Ok(())
}

fn make_trade(app: &App, rom: &Rom, save: &str) -> Result<Value, String> {
    let said = |error: io::Error| error.to_string();
    let (stem, ext) = py::split_ext(&rom.path);
    let own = side_path(Path::new(stem));
    let sheet = if own.is_file() {
        own
    } else {
        sheet_path(app, &rom.game)
    };
    let sheet = match read_json(&sheet).map_err(said)? {
        Value::Object(sheet) => sheet,
        _ => return Err("fiche illisible".into()),
    };
    let ctr = rom.engine == "azahar";
    let _alone = held(&app.trading);
    let base = trade_stem(stem, rom.engine);
    let mut targets = Targets::new(&base, ext);
    let mut number = 2;
    while !targets.free() {
        targets = Targets::new(&format!("{base} {number}"), ext);
        number += 1;
    }
    let out = py::text(&targets.rom);
    let used = if ctr {
        library::used_title_ids(app, &[&rom.path, &out])
    } else {
        Vec::new()
    };
    let azahar = Azahar {
        folder: &app.paths.azahar(),
        used: &used,
    };
    let temp = tempfile::Builder::new()
        .prefix(".pklab-evo-")
        .tempdir_in(py::folder(&py::absolute(&out)))
        .map_err(said)?;
    let staged = py::text(&temp.path().join(py::base_name(&out)));
    let source = Path::new(&rom.path);
    let count = trade_rom::make_trade_rom(source, Path::new(&staged), &rom.game, sheet, &azahar)
        .map_err(|error| error.to_string())?;
    let mut stages = vec![(side_path(Path::new(py::stem(&staged))), targets.sheet)];
    let mut copied = false;
    if ctr {
        for (suffix, to) in [(".exefsdir", targets.exefs), (".romfsdir", targets.romfs)] {
            let from = py::with(&rom.path, suffix);
            if from.is_dir() {
                let stage = py::with(&staged, suffix);
                files::copy_folder(&from, &stage).map_err(said)?;
                stages.push((stage, to));
            }
        }
    } else {
        let from = if save.is_empty() {
            py::with(stem, ".sav")
        } else {
            save.into()
        };
        if from.is_file() {
            let stage = py::with(py::stem(&staged), ".sav");
            files::copy(&from, &stage).map_err(said)?;
            stages.push((stage, targets.save));
            copied = true;
        }
    }
    stages.push((staged.into(), targets.rom));
    move_all(&stages).map_err(said)?;
    drop(temp);
    let mut warning = false;
    if ctr {
        copied = copy_azahar_save(app, &rom.path, &out).unwrap_or_else(|error| {
            app.log.ignored(&error);
            warning = true;
            false
        });
    }
    settings::remember_created(app, &out);
    Ok(json!({
        "ok": true,
        "out": out,
        "count": count,
        "saveCopied": copied,
        "saveWarning": warning,
        "engine": rom.engine,
        "game": rom.game,
    }))
}

pub fn trade(app: &App, data: &Value) -> Outcome<Value> {
    let save = match py::given(data, "save") {
        None => "",
        Some(Value::String(save)) => save,
        Some(_) => return Err(Broken::kind("chemin")),
    };
    let rom = if save.is_empty() {
        let path = py::given(data, "path").and_then(Value::as_str);
        library::rando_roms(app)
            .into_iter()
            .find(|rom| Some(rom.path.as_str()) == path)
    } else {
        if !saves::allowed(app, save) {
            return Ok(refused("Sauvegarde introuvable"));
        }
        let path = saves::rom_of(app, save).path;
        path.and_then(|path| library::known_shiny_rom(&path))
    };
    let Some(rom) = rom else {
        return Ok(refused(UNKNOWN));
    };
    Ok(make_trade(app, &rom, save).unwrap_or_else(refused))
}

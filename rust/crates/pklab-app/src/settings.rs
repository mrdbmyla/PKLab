use crate::app::{held, App};
use crate::files;
use crate::log::Log;
use crate::paths::Paths;
use crate::py;
use pklab_data::pyjson::dumps;
use serde_json::{json, Map, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

fn read(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn collision(app: &App) -> bool {
    let data = read(&app.paths.file("coop_collision.json"));
    data.is_none_or(|data| data.get("enabled") != Some(&Value::Bool(false)))
}

pub fn set_collision(app: &App, enabled: bool) -> io::Result<()> {
    let text = dumps(&json!({"enabled": enabled}));
    files::write(&app.paths.file("coop_collision.json"), text.as_bytes())
}

pub fn season(app: &App, game: &str) -> Option<u8> {
    let data = read(&app.paths.file("saison5.json"))?;
    let season = u8::try_from(data.get(game)?.as_u64()?).ok()?;
    (season <= 3).then_some(season)
}

pub fn set_season(app: &App, game: &str, season: Option<u8>) -> io::Result<()> {
    let path = app.paths.file("saison5.json");
    let mut data = match read(&path) {
        Some(Value::Object(data)) => data,
        _ => Map::new(),
    };
    match season {
        Some(season) => data.insert(game.into(), season.into()),
        None => data.shift_remove(game),
    };
    files::write(&path, dumps(&Value::Object(data)).as_bytes())
}

pub fn created_folders(app: &App) -> Vec<String> {
    let data = read(&app.paths.file("created_roms_dirs.json"));
    let rows = data.as_ref().and_then(Value::as_array);
    rows.into_iter()
        .flatten()
        .filter_map(|row| row.as_str().map(str::to_string))
        .collect()
}

pub fn remember_created(app: &App, rom: &str) {
    if let Err(error) = held(&app.tracker).renew(rom) {
        app.log.ignored(&error);
    }
    let full = py::absolute(rom);
    let folder = py::folder(&full).to_string();
    let mut known = created_folders(app);
    let key = pklab_live::paths::normal_case(&folder);
    if known
        .iter()
        .any(|other| pklab_live::paths::normal_case(other) == key)
    {
        return;
    }
    known.push(folder);
    let text = json!(known).to_string();
    let path = app.paths.file("created_roms_dirs.json");
    if let Err(error) = files::write(&path, text.as_bytes()) {
        app.log.ignored(&error);
    }
}

fn save_key(path: &str) -> String {
    pklab_live::paths::normal_case(&py::real(path))
}

pub struct Edits {
    path: PathBuf,
    log: Log,
    known: Mutex<Option<Map<String, Value>>>,
}

impl Edits {
    pub fn new(paths: &Paths) -> Self {
        Self {
            path: paths.file("save-editor-edits.json"),
            log: Log::new(paths.file("detection.log")),
            known: Mutex::default(),
        }
    }

    fn load(&self) -> Map<String, Value> {
        match read(&self.path) {
            Some(Value::Object(edits)) => edits,
            _ => Map::new(),
        }
    }

    pub fn at(&self, save: &str) -> u64 {
        let mut edits = held(&self.known);
        let edits = edits.get_or_insert_with(|| self.load());
        let at = edits.get(&save_key(save)).and_then(Value::as_u64);
        at.unwrap_or(0)
    }

    pub fn record(&self, save: &str) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let now = now.map_or(0, |since| since.as_nanos() as u64);
        let mut edits = held(&self.known);
        let edits = edits.get_or_insert_with(|| self.load());
        edits.insert(save_key(save), now.into());
        let text = dumps(&Value::Object(edits.clone()));
        if let Err(error) = files::write(&self.path, text.as_bytes()) {
            self.log.ignored(&error);
        }
    }
}

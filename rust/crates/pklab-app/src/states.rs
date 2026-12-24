use crate::app::App;
use crate::library::title_id;
use crate::live::AZAHAR;
use crate::py;
use crate::{files, settings};
use pklab_save::{melonds_states, repair};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub fn azahar_save(app: &App, id: u64) -> PathBuf {
    let zeros = "0".repeat(32);
    let mut path = app.paths.azahar();
    for part in ["user", "sdmc", "Nintendo 3DS", &zeros, &zeros, "title"] {
        path.push(part);
    }
    path.push("00040000");
    path.push(format!("{:08x}", id & 0xFFFF_FFFF));
    for part in ["data", "00000001", "main"] {
        path.push(part);
    }
    path
}

pub fn azahar_status(app: &App) -> Value {
    let total = if cfg!(windows) {
        69_427_557
    } else {
        103_684_600
    };
    json!({
        "state": "idle",
        "done": 0,
        "total": total,
        "error": null,
        "installed": app.paths.azahar().join(AZAHAR).is_file(),
    })
}

pub fn battery(app: &App, engine: &str, rom: &str) -> Option<PathBuf> {
    if rom.is_empty() {
        None
    } else if engine == "azahar" {
        title_id(rom).map(|id| azahar_save(app, id))
    } else {
        Some(py::with(py::stem(rom), ".sav"))
    }
}

pub fn state1(app: &App, engine: &str, rom: &str) -> Option<PathBuf> {
    if rom.is_empty() {
        return None;
    }
    match engine {
        "melonds" => melonds_states::slot(&app.paths.base, Path::new(rom), false)
            .ok()
            .flatten(),
        "azahar" => {
            let name = format!("{:016X}.00.cst", title_id(rom)?);
            Some(app.paths.azahar().join("user").join("states").join(name))
        }
        "mgba" => Some(py::with(py::stem(rom), ".ss1")),
        _ => None,
    }
}

fn recover(state: &Path) -> Option<()> {
    let backup = py::with(&py::text(state), ".avant_jit");
    if !backup.is_file() || !state.is_file() || melonds_states::matches(Some(state)) {
        return None;
    }
    let (now, old) = (fs::metadata(state).ok()?, fs::metadata(&backup).ok()?);
    if (now.len(), now.modified().ok()?) != (old.len(), old.modified().ok()?) {
        return None;
    }
    let sealed = fs::read(state.with_extension("ml1.pklab.json")).ok()?;
    let sealed: Value = serde_json::from_slice(&sealed).ok()?;
    let digest = repair::sha256(&fs::read(&backup).ok()?);
    if sealed.get("state").and_then(Value::as_str) == Some(digest.as_str()) {
        files::copy(&backup, state).ok()?;
    }
    Some(())
}

fn stamp(path: &Path) -> Option<u64> {
    let since = fs::metadata(path).ok()?.modified().ok()?;
    let since = since.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_nanos()).ok()
}

pub fn resume(app: &App, engine: &str, rom: &str) -> Option<PathBuf> {
    let state = state1(app, engine, rom);
    let _alone = app.launching();
    let state = if engine == "melonds" {
        if let Some(state) = &state {
            recover(state);
        }
        if melonds_states::matches(state.as_deref()) {
            state?
        } else if state.is_some_and(|state| state.exists()) {
            return None;
        } else {
            melonds_states::legacy((!rom.is_empty()).then_some(Path::new(rom)))?
        }
    } else {
        state?
    };
    let stamp = stamp(&state)?;
    let save = py::text(&battery(app, engine, rom)?);
    let edited = settings::edited_at(app, &save);
    (stamp >= edited || !Path::new(&save).is_file()).then_some(state)
}

pub fn batch(app: &App, data: &Value) -> py::Outcome<Value> {
    let items = match py::given(data, "items") {
        None => &[],
        Some(Value::Array(items)) => items.as_slice(),
        Some(_) => return Err(py::Broken::kind("liste")),
    };
    let row = |item: &Value| {
        let text = |key: &str| item.get(key).map_or_else(String::new, py::shown);
        let state = item
            .is_object()
            .then(|| resume(app, &text("engine"), &text("rom")))
            .flatten();
        let time = state.and_then(|state| py::modified(&fs::metadata(state).ok()?).ok());
        json!({"exists": time.is_some(), "mtime": time})
    };
    let rows: Vec<Value> = items.iter().take(200).map(row).collect();
    Ok(json!({"items": rows}))
}

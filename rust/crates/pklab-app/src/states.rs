use crate::app::App;
use crate::library::title_id;
use crate::live::azahar_installed;
use crate::py;
use pklab_save::bw2_coop_state::recover_state;
use pklab_save::melonds_states;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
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

#[cfg(test)]
#[test]
fn mac_external_install_never_waits_for_an_appimage() {
    let missing = mac_azahar_status(false);
    assert_eq!(missing["state"], "error");
    assert!(missing["error"].as_str().unwrap().contains("Azahar.app"));
    assert_eq!(mac_azahar_status(true)["installed"], true);
}

#[cfg(any(test, target_os = "macos"))]
fn mac_azahar_status(installed: bool) -> Value {
    let error = (!installed).then_some("Place Azahar.app dans Applications puis réessaie.");
    json!({"state": if installed { "done" } else { "error" }, "installed": installed, "error": error, "done": 0, "total": 0})
}

pub fn azahar_status(app: &App) -> Value {
    #[cfg(target_os = "macos")]
    return mac_azahar_status(azahar_installed(app));
    #[cfg(not(target_os = "macos"))]
    {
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
            "installed": azahar_installed(app),
        })
    }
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

pub fn is_own(state: &[u8]) -> bool {
    state.starts_with(b"PKLABNDS") || state.starts_with(b"PKLAB3DS")
}

pub fn made_here(state: &Path) -> bool {
    let mut head = [0; 8];
    let read = fs::File::open(state).and_then(|mut file| file.read_exact(&mut head));
    read.is_ok() && is_own(&head)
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
        recover_state(state.as_deref());
        state.filter(|state| made_here(state))?
    } else if engine == "azahar" {
        state.filter(|state| made_here(state))?
    } else {
        state?
    };
    let stamp = stamp(&state)?;
    let save = py::text(&battery(app, engine, rom)?);
    let edited = app.edits.at(&save);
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

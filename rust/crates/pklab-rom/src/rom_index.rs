use crate::report::with_suffix;
use crate::rom_finder::identify_file;
use crate::tables::finder::*;
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashSet};
use std::fs::{self, DirEntry, Metadata};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LINK: u32 = 0x400;
const ONLINE_ONLY: u32 = 0x44_1000;
const SEP: &str = std::path::MAIN_SEPARATOR_STR;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    path: String,
    engine: String,
    game: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RomEntry {
    pub path: String,
    pub engine: String,
    pub game: String,
    pub modified: bool,
}

#[derive(Default)]
struct State {
    items: IndexMap<String, Found>,
    scanned_at: f64,
    scanning: bool,
}

pub struct RomIndex {
    cache: PathBuf,
    quick: Vec<PathBuf>,
    drives: Vec<PathBuf>,
    state: Mutex<State>,
}

fn normal(path: &str) -> String {
    if cfg!(windows) {
        path.replace('/', "\\").to_lowercase()
    } else {
        path.to_string()
    }
}

#[cfg(windows)]
fn attributes(info: &Metadata) -> u32 {
    std::os::windows::fs::MetadataExt::file_attributes(info)
}

#[cfg(not(windows))]
fn attributes(_: &Metadata) -> u32 {
    0
}

fn candidate(entry: &DirEntry) -> bool {
    let path = entry.path();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    let ext = ext.map_or(String::new(), |e| format!(".{e}"));
    if !ROM_EXTS.contains(&ext.as_str()) {
        return false;
    }
    let Ok(info) = fs::metadata(&path) else {
        return false;
    };
    let most = if CTR_EXTS.contains(&ext.as_str()) {
        MAX_SIZE_CTR
    } else {
        MAX_SIZE
    };
    attributes(&info) & ONLINE_ONLY == 0 && (MIN_SIZE..=most).contains(&info.len())
}

fn skipped(entry: &DirEntry) -> bool {
    #[cfg(target_os = "macos")]
    if std::env::home_dir().is_some_and(|home| crate::system::cloud_folder(&entry.path(), &home)) {
        return true;
    }
    let name = entry.file_name().to_string_lossy().into_owned();
    SKIP_DIRS.contains(&name.to_lowercase().as_str())
        || name.starts_with('$')
        || !cfg!(windows) && name.starts_with('.')
}

fn sorted(texts: impl Iterator<Item = &'static str>) -> Vec<&'static str> {
    let mut out: Vec<&str> = texts.collect();
    out.sort_unstable();
    out
}

fn now() -> f64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0.0, |d| d.as_secs_f64())
}

fn read(cache: &Path) -> Option<State> {
    let data: Value = serde_json::from_slice(&fs::read(cache).ok()?).ok()?;
    let fresh = data.get("exts") == Some(&json!(sorted(ROM_EXTS.iter().copied())))
        && data.get("ctr") == Some(&json!(sorted(CTR_TITLES.iter().map(|t| t.1))));
    let mut out = State::default();
    if fresh {
        out.scanned_at = data.get("scannedAt").map_or(Some(0.0), Value::as_f64)?;
    }
    for row in data
        .get("roms")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let text = |key: &str| Some(row.get(key)?.as_str()?.to_string());
        let found = Found {
            path: text("path")?,
            engine: text("engine")?,
            game: text("game")?,
        };
        out.items.insert(normal(&found.path), found);
    }
    Some(out)
}

impl RomIndex {
    pub fn new(cache: PathBuf, quick: Vec<PathBuf>, drives: Vec<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(read(&cache).unwrap_or_default()),
            cache,
            quick,
            drives,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn scanning(&self) -> bool {
        self.lock().scanning
    }

    fn save(&self) {
        let data = {
            let state = self.lock();
            let row = |f: &Found| json!({"path": f.path, "engine": f.engine, "game": f.game});
            json!({
                "scannedAt": state.scanned_at,
                "exts": sorted(ROM_EXTS.iter().copied()),
                "ctr": sorted(CTR_TITLES.iter().map(|t| t.1)),
                "roms": state.items.values().map(row).collect::<Vec<Value>>(),
            })
        };
        let text = data.to_string();
        let _ = crate::report::write_file(&self.cache, text.as_bytes());
    }

    fn add(&self, path: &Path, seen: &mut HashSet<String>) {
        let hit = identify_file(path);
        let path = path.to_string_lossy().into_owned();
        let key = normal(&path);
        seen.insert(key.clone());
        let mut state = self.lock();
        match hit {
            Some((engine, game)) => {
                let (engine, game) = (engine.to_string(), game.to_string());
                state.items.insert(key, Found { path, engine, game });
            }
            None => {
                state.items.shift_remove(&key);
            }
        }
    }

    fn walk(&self, root: &Path, seen: &mut HashSet<String>, depth: usize) {
        let mut todo = vec![(root.to_path_buf(), 0)];
        let mut done = 0_u32;
        while let Some((folder, level)) = todo.pop() {
            let Ok(entries) = fs::read_dir(folder) else {
                continue;
            };
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    let linked = |m: Metadata| attributes(&m) & LINK != 0;
                    let refused = skipped(&entry) || entry.metadata().map_or(true, linked);
                    if !refused && level < depth {
                        todo.push((entry.path(), level + 1));
                    }
                } else if candidate(&entry) {
                    self.add(&entry.path(), seen);
                }
            }
            done += 1;
            if done.is_multiple_of(200) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    pub fn quick_refresh(&self) {
        for folder in &self.quick {
            let Ok(entries) = fs::read_dir(folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let key = normal(&path.to_string_lossy());
                if path.is_file() && candidate(&entry) && !self.lock().items.contains_key(&key) {
                    self.add(&path, &mut HashSet::new());
                }
            }
        }
        self.lock()
            .items
            .retain(|_, f| Path::new(&f.path).is_file());
    }

    pub fn start(self: &Arc<Self>, force: bool) {
        {
            let mut state = self.lock();
            let recent = now() - state.scanned_at < FULL_SCAN_MAX_AGE as f64;
            if state.scanning || !force && !state.items.is_empty() && recent {
                return;
            }
            state.scanning = true;
        }
        let mine = Arc::clone(self);
        let scan = move || mine.full_scan();
        if std::thread::Builder::new().spawn(scan).is_err() {
            self.lock().scanning = false;
        }
    }

    pub fn full_scan(&self) {
        let mut seen = HashSet::new();
        for folder in &self.quick {
            self.walk(folder, &mut seen, 4);
        }
        for drive in &self.drives {
            self.walk(drive, &mut seen, usize::MAX);
        }
        {
            let mut state = self.lock();
            state.items.retain(|key, _| seen.contains(key));
            state.scanned_at = now();
        }
        self.save();
        self.lock().scanning = false;
    }

    pub fn roms(&self, engine: Option<&str>) -> Vec<RomEntry> {
        self.quick_refresh();
        let quick: Vec<String> = self
            .quick
            .iter()
            .map(|d| normal(&d.to_string_lossy()) + SEP)
            .collect();
        let mut found: Vec<Found> = self
            .lock()
            .items
            .values()
            .filter(|f| engine.is_none_or(|e| e == f.engine))
            .cloned()
            .collect();
        found.sort_by_cached_key(|f| {
            let low = normal(&f.path);
            let place = quick.iter().position(|q| low.starts_with(q));
            let depth = low.matches(SEP).count();
            (place.unwrap_or(quick.len()), depth, low)
        });
        let modified = |path: &str| {
            let stem = Path::new(path).with_extension("");
            let sides = [".pklab.json", ".pwh.json"];
            sides.iter().any(|s| with_suffix(&stem, s).is_file())
        };
        found
            .into_iter()
            .map(|f| RomEntry {
                modified: modified(&f.path),
                path: f.path,
                engine: f.engine,
                game: f.game,
            })
            .collect()
    }

    pub fn dirs(&self) -> Vec<String> {
        let folder = |f: &Found| {
            let parent = Path::new(&f.path).parent();
            parent.map(|p| p.to_string_lossy().into_owned())
        };
        let extra: BTreeSet<String> = self.lock().items.values().filter_map(folder).collect();
        let quick = self.quick.iter().map(|d| d.to_string_lossy().into_owned());
        let mut out: Vec<String> = quick.collect();
        let known: HashSet<String> = out.iter().map(|d| normal(d)).collect();
        out.extend(extra.into_iter().filter(|d| !known.contains(&normal(d))));
        out
    }
}

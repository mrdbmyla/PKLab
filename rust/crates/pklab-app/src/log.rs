use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::Location;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

const FULL: u64 = 2_000_000;

pub struct Log {
    path: PathBuf,
    seen: Mutex<HashSet<&'static Location<'static>>>,
}

impl Log {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            seen: Mutex::default(),
        }
    }

    fn append(&self, text: &str) -> std::io::Result<()> {
        let now = chrono::Local::now().format("%H:%M:%S");
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(format!("[{now}] {text}\n").as_bytes())?;
        let full = file.metadata()?.len() > FULL;
        drop(file);
        if full {
            let mut old = self.path.clone().into_os_string();
            old.push(".old");
            fs::rename(&self.path, old)?;
        }
        Ok(())
    }

    pub fn write(&self, text: &str) {
        eprintln!("{text}");
        let _ = self.append(text);
    }

    #[track_caller]
    pub fn ignored(&self, error: &dyn std::fmt::Display) {
        let place = Location::caller();
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.insert(place) {
            let error: String = error.to_string().chars().take(160).collect();
            let file = place.file().rsplit(['/', '\\']).next().unwrap_or_default();
            let _ = self.append(&format!("[Erreur ignorée] {file}:{} {error}", place.line()));
        }
    }
}

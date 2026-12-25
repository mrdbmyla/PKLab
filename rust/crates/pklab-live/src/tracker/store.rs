use crate::json::dumps;
use crate::paths::normal_case;
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

const LONGEST_WAIT: f64 = 10.0;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Damaged(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(error) => error.fmt(f),
            Error::Damaged(field) => write!(f, "journal illisible : {field}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Error::Io(error)
    }
}

pub struct Journal(pub Map<String, Value>);

pub fn set(target: &mut Value, key: &str, value: Value) {
    if let Value::Object(map) = target {
        map.insert(key.into(), value);
    }
}

impl Journal {
    fn blank(rom: &str) -> Self {
        let blank = json!({
            "rom": rom, "play": 0, "encounters": 0, "trainers": 0, "captures": 0, "shiny": 0,
            "kos": 0, "events": [], "seen": [], "areas": [], "nuzlocke": false, "routes": {},
            "battles": [], "updated": 0,
        });
        match blank {
            Value::Object(blank) => Self(blank),
            _ => Self(Map::new()),
        }
    }

    pub fn list(&mut self, key: &'static str) -> Result<&mut Vec<Value>> {
        let found = self.0.get_mut(key).and_then(Value::as_array_mut);
        found.ok_or(Error::Damaged(key))
    }

    pub fn map(&mut self, key: &'static str) -> Result<&mut Map<String, Value>> {
        let found = self.0.get_mut(key).and_then(Value::as_object_mut);
        found.ok_or(Error::Damaged(key))
    }

    pub fn count(&mut self, key: &'static str, more: i64) -> Result<()> {
        let before = self.0.get(key).and_then(Value::as_i64);
        let after = before.ok_or(Error::Damaged(key))?.saturating_add(more);
        let after = if more < 0 { after.max(0) } else { after };
        self.0.insert(key.into(), after.into());
        Ok(())
    }

    pub fn add_play(&mut self, more: f64) -> Result<()> {
        let before = self.0.get("play").ok_or(Error::Damaged("play"))?;
        let after = match before.as_i64() {
            Some(before) if more > LONGEST_WAIT => json!(before + LONGEST_WAIT as i64),
            _ => {
                let before = before.as_f64().ok_or(Error::Damaged("play"))?;
                json!(before + more.min(LONGEST_WAIT))
            }
        };
        self.0.insert("play".into(), after);
        Ok(())
    }

    pub fn nuzlocke(&self) -> bool {
        self.0.get("nuzlocke") == Some(&Value::Bool(true))
    }
}

pub fn path(folder: &Path, rom: &str) -> io::Result<PathBuf> {
    let full = std::path::absolute(rom)?;
    let digest = Sha1::digest(normal_case(&full.to_string_lossy()));
    let key = crate::bytes::hex(digest.get(..8).unwrap_or_default());
    Ok(folder.join(key + ".json"))
}

pub fn set_aside(path: &Path, kind: &str) -> io::Result<()> {
    let mut number = 0;
    loop {
        let ending = if number == 0 {
            kind.to_string()
        } else {
            format!("{number}.{kind}")
        };
        let target = path.with_extension(ending);
        if !target.exists() {
            return fs::rename(path, target);
        }
        number += 1;
    }
}

pub fn load(folder: &Path, rom: &str) -> Result<Journal> {
    let path = path(folder, rom)?;
    let raw = match fs::read(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Journal::blank(rom)),
        raw => raw?,
    };
    let mut journal = Journal::blank(rom);
    match serde_json::from_slice(&raw) {
        Ok(Value::Object(found)) => journal.0.extend(found),
        _ => set_aside(&path, "corrompu")?,
    }
    Ok(journal)
}

pub fn write(folder: &Path, rom: &str, data: &Journal) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let path = path(folder, rom)?;
    let temporary = path.with_extension("json.tmp");
    let mut file = File::create(&temporary)?;
    file.write_all(&dumps(&Value::Object(data.0.clone())))?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, path)
}

use crate::error::{Error, Result};
use crate::save::Save;
use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone};
use std::collections::hash_map::RandomState;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub fn random_word() -> u64 {
    RandomState::new().build_hasher().finish()
}

pub fn system_random() -> pklab_data::pyrand::PyRandom {
    let seed: String = (0..4).map(|_| format!("{:016x}", random_word())).collect();
    pklab_data::pyrand::PyRandom::from_text(&seed)
}

pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

fn folder(path: &Path) -> &Path {
    path.parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

pub fn temporary_file(folder: &Path, prefix: &str, suffix: &str) -> io::Result<(File, PathBuf)> {
    const LETTERS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    for _ in 0..10_000 {
        let word = random_word();
        let name: String = (0..8)
            .filter_map(|k| LETTERS.get((word >> (5 * k) & 31) as usize))
            .map(|letter| char::from(*letter))
            .collect();
        let path = folder.join(format!("{prefix}{name}{suffix}"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            opened => return opened.map(|file| (file, path)),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "No usable temporary file name found",
    ))
}

pub struct Pending {
    path: PathBuf,
}

impl Pending {
    pub fn write(target: &Path, raw: &[u8]) -> io::Result<Self> {
        let (mut file, path) = temporary_file(folder(target), ".pklab-", "")?;
        let pending = Self { path };
        file.write_all(raw)?;
        file.sync_all()?;
        Ok(pending)
    }

    pub fn replace(self, target: &Path) -> io::Result<()> {
        fs::rename(&self.path, target)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if self.path.exists() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub fn atomic_write(path: &Path, raw: &[u8]) -> Result<()> {
    Ok(Pending::write(path, raw)?.replace(path)?)
}

pub fn write_save(save: &mut Save, path: &Path) -> Result<()> {
    write_bytes(path, |old| save.to_bytes(old))
}

pub fn write_bytes(path: &Path, build: impl FnOnce(&[u8]) -> Result<Vec<u8>>) -> Result<()> {
    let old = fs::read(path)?;
    let raw = build(&old)?;
    let backup = with_suffix(path, ".bak");
    if !backup.exists() {
        atomic_write(&backup, &old)?;
    }
    atomic_write(path, &raw)
}

pub fn open_save(path: &Path, key: Option<&str>) -> Result<Save> {
    Save::open(&fs::read(path)?, key)
}

const LAST_TIMESTAMP: i64 = 32_536_850_399;

pub(crate) fn local_timestamp(stamp: &str) -> Option<i64> {
    let number = |start: usize, end: usize| stamp.get(start..end)?.parse::<u32>().ok();
    let year = i32::try_from(number(0, 4)?).ok()?;
    let date = NaiveDate::from_ymd_opt(year, number(4, 6)?, number(6, 8)?)?;
    let seconds = number(13, 15).filter(|seconds| *seconds <= 61)?;
    let time = date.and_hms_opt(number(9, 11)?, number(11, 13)?, 0)?
        + Duration::seconds(i64::from(seconds));
    let hour = Duration::hours(1);
    let found = Local
        .from_local_datetime(&time)
        .latest()
        .or_else(|| Some(Local.from_local_datetime(&(time + hour)).latest()? - hour))?
        .timestamp();
    (0..=LAST_TIMESTAMP).contains(&found).then_some(found)
}

fn write_new(path: &Path, raw: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let written = file.write_all(raw).and_then(|()| file.sync_all());
    if written.is_err() {
        drop(file);
        fs::remove_file(path)?;
    }
    written
}

pub fn create_dated(prefix: &Path, suffix: &str, raw: &[u8], now: Option<i64>) -> Result<PathBuf> {
    let time = match now {
        None => Local::now(),
        Some(seconds) => DateTime::from_timestamp(seconds, 0)
            .ok_or_else(|| Error::system("date invalide"))?
            .with_timezone(&Local),
    };
    let base = with_suffix(prefix, &time.format("%Y%m%d-%H%M%S").to_string());
    let mut number = 1u32;
    loop {
        let path = if number == 1 {
            with_suffix(&base, suffix)
        } else {
            with_suffix(&base, &format!("-{number}{suffix}"))
        };
        match write_new(&path, raw) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            written => return Ok(written.map(|()| path)?),
        }
    }
}

use crate::Emulator;
use pklab_save::file::{clean_temporary, create_dated, Pending};
use std::fmt::Display;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const PERIOD: u32 = 30;
const PATIENCE: u32 = 20;

#[derive(Debug, PartialEq, Eq)]
pub enum Saved {
    Unchanged,
    Written,
    Recreated,
    Conflict(Vec<PathBuf>),
}

pub struct SaveFile {
    path: PathBuf,
    disk: Option<Vec<u8>>,
    backups: Vec<PathBuf>,
    written: Vec<u8>,
    seen: Vec<u8>,
    frames: u32,
    waited: u32,
    backup: Option<PathBuf>,
}

fn text(error: impl Display) -> String {
    error.to_string()
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(text(error)),
    }
}

impl SaveFile {
    pub fn open(path: &Path, core: &mut dyn Emulator) -> Result<Self, String> {
        let _ = clean_temporary(path);
        let disk = read(path)?;
        if let Some(data) = &disk {
            core.load_save_data(data).map_err(text)?;
        }
        let written = core.save_data().unwrap_or_default();
        Ok(Self {
            path: path.to_owned(),
            disk,
            backups: Vec::new(),
            seen: written.clone(),
            written,
            frames: 0,
            waited: 0,
            backup: None,
        })
    }

    pub fn back_up_first(&mut self, backup: PathBuf) {
        self.backup = Some(backup);
    }

    pub fn after_frame(&mut self, core: &mut dyn Emulator) -> Result<Saved, String> {
        self.frames += 1;
        if self.frames < PERIOD {
            return Ok(Saved::Unchanged);
        }
        self.frames = 0;
        let Some(data) = core.save_data() else {
            return Ok(Saved::Unchanged);
        };
        if data == self.written {
            self.waited = 0;
            self.seen = data;
            return Ok(Saved::Unchanged);
        }
        self.waited += 1;
        if !core.saves_at_once() && data != self.seen && self.waited < PATIENCE {
            self.seen = data;
            return Ok(Saved::Unchanged);
        }
        self.write(data)
    }

    pub fn flush(&mut self, core: &mut dyn Emulator) -> Result<Saved, String> {
        let Some(data) = core.save_data() else {
            return Ok(Saved::Unchanged);
        };
        let missing = self.disk.is_some() && !self.path.try_exists().map_err(text)?;
        if data == self.written && !missing {
            return Ok(Saved::Unchanged);
        }
        self.write(data)
    }

    fn write(&mut self, data: Vec<u8>) -> Result<Saved, String> {
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder).map_err(text)?;
        }
        let pending = Pending::write(&self.path, &data).map_err(text)?;
        let found = read(&self.path)?;
        if let Some((backup, old)) = self.backup.as_ref().zip(found.as_ref()) {
            let kept = Pending::write(backup, old).and_then(|pending| pending.replace(backup));
            kept.map_err(text)?;
            self.backup = None;
        }
        let missing = found.is_none() && self.disk.is_some();
        if let Some(other) = found.filter(|found| self.disk.as_ref() != Some(found)) {
            if other != data {
                let mut prefix = self.path.with_extension("").into_os_string();
                prefix.push(".secours-");
                let backup =
                    create_dated(Path::new(&prefix), ".sav", &other, None).map_err(text)?;
                self.backups.push(backup);
            }
            self.disk = Some(other);
        }
        pending.replace(&self.path).map_err(text)?;
        self.waited = 0;
        self.seen.clone_from(&data);
        self.written.clone_from(&data);
        self.disk = Some(data);
        Ok(if !self.backups.is_empty() {
            Saved::Conflict(std::mem::take(&mut self.backups))
        } else if missing {
            Saved::Recreated
        } else {
            Saved::Written
        })
    }
}

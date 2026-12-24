use crate::Emulator;
use pklab_save::file::atomic_write;
use std::fmt::Display;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const PERIOD: u32 = 30;
const PATIENCE: u32 = 20;

pub struct SaveFile {
    path: PathBuf,
    written: Vec<u8>,
    seen: Vec<u8>,
    frames: u32,
    waited: u32,
}

fn text(error: impl Display) -> String {
    error.to_string()
}

impl SaveFile {
    pub fn open(path: &Path, core: &mut dyn Emulator) -> Result<Self, String> {
        match std::fs::read(path) {
            Ok(data) => core.load_save_data(&data).map_err(text)?,
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(text(error)),
        }
        let written = core.save_data().unwrap_or_default();
        Ok(Self {
            path: path.to_owned(),
            seen: written.clone(),
            written,
            frames: 0,
            waited: 0,
        })
    }

    pub fn after_frame(&mut self, core: &mut dyn Emulator) -> Result<bool, String> {
        self.frames += 1;
        if self.frames < PERIOD {
            return Ok(false);
        }
        self.frames = 0;
        let data = core.save_data().unwrap_or_default();
        if data == self.written {
            self.waited = 0;
            self.seen = data;
            return Ok(false);
        }
        self.waited += 1;
        if data != self.seen && self.waited < PATIENCE {
            self.seen = data;
            return Ok(false);
        }
        self.write(data)
    }

    pub fn flush(&mut self, core: &mut dyn Emulator) -> Result<bool, String> {
        let data = core.save_data().unwrap_or_default();
        if data == self.written {
            return Ok(false);
        }
        self.write(data)
    }

    fn write(&mut self, data: Vec<u8>) -> Result<bool, String> {
        atomic_write(&self.path, &data).map_err(text)?;
        self.waited = 0;
        self.seen.clone_from(&data);
        self.written = data;
        Ok(true)
    }
}

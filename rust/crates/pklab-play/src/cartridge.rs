use pklab_emu::{gb::GameBoy, gba::GameBoyAdvance, nds::NintendoDs, Emulator};
use pklab_live::console::Console;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Model {
    GameBoy,
    GameBoyAdvance,
    NintendoDs,
}

impl Model {
    pub fn of(path: &Path) -> Result<Self, String> {
        let kind = path.extension().and_then(|kind| kind.to_str());
        match kind.unwrap_or_default().to_ascii_lowercase().as_str() {
            "gb" | "gbc" => Ok(Self::GameBoy),
            "gba" => Ok(Self::GameBoyAdvance),
            "nds" => Ok(Self::NintendoDs),
            "3ds" | "cci" | "cxi" => Err("Les jeux 3DS ne sont pas encore branchés".into()),
            _ => Err("Type de jeu inconnu".into()),
        }
    }

    pub fn frames_per_second(self) -> f64 {
        match self {
            Self::GameBoy => 4_194_304.0 / 70_224.0,
            Self::GameBoyAdvance => 16_777_216.0 / 280_896.0,
            Self::NintendoDs => 33_513_982.0 / 560_190.0,
        }
    }
}

pub trait Core: Emulator {
    fn console(&mut self) -> Option<&mut dyn Console> {
        None
    }

    fn is_stopped(&self) -> bool {
        false
    }

    fn is_sleeping(&self) -> bool {
        false
    }

    fn set_lid_closed(&mut self, _closed: bool) {}
}

impl Core for GameBoy {
    fn console(&mut self) -> Option<&mut dyn Console> {
        Some(self)
    }
}

impl Core for GameBoyAdvance {
    fn console(&mut self) -> Option<&mut dyn Console> {
        Some(self)
    }
}

impl Core for NintendoDs {
    fn is_stopped(&self) -> bool {
        NintendoDs::is_stopped(self)
    }

    fn is_sleeping(&self) -> bool {
        NintendoDs::is_sleeping(self)
    }

    fn set_lid_closed(&mut self, closed: bool) {
        NintendoDs::set_lid_closed(self, closed);
    }
}

type Build = Arc<dyn Fn() -> Result<Box<dyn Core>, String> + Send + Sync>;

#[derive(Clone)]
pub struct Cartridge {
    pub model: Model,
    pub path: Option<PathBuf>,
    build: Build,
}

fn boxed<T: Core + 'static>(core: Result<T, pklab_emu::Error>) -> Result<Box<dyn Core>, String> {
    match core {
        Ok(core) => Ok(Box::new(core)),
        Err(error) => Err(error.to_string()),
    }
}

impl Cartridge {
    pub fn open(path: &Path) -> Result<Self, String> {
        let model = Model::of(path)?;
        let rom = Arc::new(std::fs::read(path).map_err(|error| error.to_string())?);
        let build: Build = match model {
            Model::GameBoy => Arc::new(move || boxed(GameBoy::new(rom.to_vec()))),
            Model::GameBoyAdvance => Arc::new(move || boxed(GameBoyAdvance::new(rom.to_vec()))),
            Model::NintendoDs => Arc::new(move || boxed(NintendoDs::new(Arc::clone(&rom)))),
        };
        Ok(Self {
            model,
            path: Some(path.to_owned()),
            build,
        })
    }

    pub fn with_core(
        model: Model,
        build: impl Fn() -> Result<Box<dyn Core>, String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            model,
            path: None,
            build: Arc::new(build),
        }
    }

    pub(crate) fn build(&self) -> Result<Box<dyn Core>, String> {
        (self.build)()
    }
}

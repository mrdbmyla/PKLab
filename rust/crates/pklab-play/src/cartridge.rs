use pklab_coop::ds::depth::Depth;
use pklab_coop::gb::device::Device;
use pklab_emu::ctr::{use_fast_cores, Nintendo3Ds, Options};
use pklab_emu::{gb::GameBoy, gba::GameBoyAdvance, nds::NintendoDs, Emulator, Error};
use pklab_live::console::Console;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Once};

const CONSOLES: usize = 8;
const HEADER: u64 = 0x200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Model {
    GameBoy,
    GameBoyAdvance,
    NintendoDs,
    Nintendo3Ds,
}

impl Model {
    pub fn of(path: &Path) -> Result<Self, String> {
        let kind = path.extension().and_then(|kind| kind.to_str());
        match kind.unwrap_or_default().to_ascii_lowercase().as_str() {
            "gb" | "gbc" => Ok(Self::GameBoy),
            "gba" => Ok(Self::GameBoyAdvance),
            "nds" => Ok(Self::NintendoDs),
            "3ds" | "cci" | "cxi" => Ok(Self::Nintendo3Ds),
            _ => Err("Type de jeu inconnu".into()),
        }
    }

    pub fn frames_per_second(self) -> f64 {
        match self {
            Self::GameBoy => 4_194_304.0 / 70_224.0,
            Self::GameBoyAdvance => 16_777_216.0 / 280_896.0,
            Self::NintendoDs => 33_513_982.0 / 560_190.0,
            Self::Nintendo3Ds => 59.83,
        }
    }
}

pub trait Core: Emulator {
    fn console(&mut self) -> Option<&mut dyn Console> {
        None
    }

    fn device(&mut self) -> Option<&mut dyn Device> {
        None
    }

    fn is_stopped(&self) -> bool {
        false
    }

    fn is_sleeping(&self) -> bool {
        false
    }

    fn is_resting(&self) -> bool {
        true
    }

    fn set_lid_closed(&mut self, _closed: bool) {}

    fn title(&self) -> Option<u64> {
        None
    }

    fn is_mapped(&self, _address: u32, _size: usize) -> bool {
        true
    }

    fn with_depth(&self, work: &mut dyn FnMut(Option<Depth>)) {
        work(None);
    }

    fn save_format(&self) -> Option<[u8; 16]> {
        None
    }

    fn stand_for(&mut self, _header: &[u8]) {}

    fn outside(&self) -> Option<PathBuf> {
        None
    }

    fn copy_outside(&mut self, _from: &Path) -> Result<(), Error> {
        Ok(())
    }

    fn wipe_save(&mut self) -> Result<(), Error> {
        Ok(())
    }

    fn adopt_save(&mut self, _exists: bool, _format: Option<[u8; 16]>) -> Result<(), Error> {
        Ok(())
    }
}

impl Core for GameBoy {
    fn console(&mut self) -> Option<&mut dyn Console> {
        Some(self)
    }

    fn device(&mut self) -> Option<&mut dyn Device> {
        Some(self)
    }
}

impl Core for GameBoyAdvance {
    fn console(&mut self) -> Option<&mut dyn Console> {
        Some(self)
    }

    fn device(&mut self) -> Option<&mut dyn Device> {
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

    fn is_resting(&self) -> bool {
        NintendoDs::is_resting(self)
    }

    fn set_lid_closed(&mut self, closed: bool) {
        NintendoDs::set_lid_closed(self, closed);
    }

    fn stand_for(&mut self, header: &[u8]) {
        NintendoDs::stand_for(self, header);
    }

    fn with_depth(&self, work: &mut dyn FnMut(Option<Depth>)) {
        let scene = self.scene();
        work(Some(Depth {
            colors: &scene.colors,
            values: &scene.depths,
        }));
    }
}

impl Core for Nintendo3Ds {
    fn is_stopped(&self) -> bool {
        Nintendo3Ds::is_stopped(self)
    }

    fn title(&self) -> Option<u64> {
        Some(self.title_id())
    }

    fn is_mapped(&self, address: u32, size: usize) -> bool {
        Nintendo3Ds::is_mapped(self, address, size)
    }

    fn save_format(&self) -> Option<[u8; 16]> {
        Nintendo3Ds::save_format(self)
    }

    fn outside(&self) -> Option<PathBuf> {
        Some(Nintendo3Ds::outside(self).to_owned())
    }

    fn copy_outside(&mut self, from: &Path) -> Result<(), Error> {
        Nintendo3Ds::copy_outside(self, from)
    }

    fn wipe_save(&mut self) -> Result<(), Error> {
        Nintendo3Ds::wipe_save(self)
    }

    fn adopt_save(&mut self, exists: bool, format: Option<[u8; 16]>) -> Result<(), Error> {
        if !exists {
            return self.forget_save();
        }
        format.map_or(Ok(()), |format| self.set_save_format(format))
    }
}

fn open_3ds(rom: &Path, folder: &Path) -> Result<Nintendo3Ds, Error> {
    let consoles = (1..=CONSOLES).map(|number| folder.join(number.to_string()));
    consoles
        .map(|console| Nintendo3Ds::open(rom, Options::new(console)))
        .find(|opened| !matches!(opened, Err(Error::SaveInUse)))
        .unwrap_or(Err(Error::SaveInUse))
}

type Build = Arc<dyn Fn() -> Result<Box<dyn Core>, String> + Send + Sync>;

#[derive(Clone)]
pub struct Cartridge {
    pub model: Model,
    pub path: Option<PathBuf>,
    build: Build,
}

fn boxed<T: Core + 'static>(core: Result<T, Error>) -> Result<Box<dyn Core>, String> {
    match core {
        Ok(core) => Ok(Box::new(core)),
        Err(error) => Err(error.to_string()),
    }
}

impl Cartridge {
    pub fn open(path: &Path, consoles: &Path) -> Result<Self, String> {
        static FAST: Once = Once::new();
        let model = Model::of(path)?;
        FAST.call_once(|| {
            use_fast_cores(true);
        });
        if model == Model::Nintendo3Ds {
            std::fs::File::open(path).map_err(|error| error.to_string())?;
            let (rom, folder) = (path.to_owned(), consoles.to_owned());
            return Ok(Self {
                model,
                path: Some(path.to_owned()),
                build: Arc::new(move || boxed(open_3ds(&rom, &folder))),
            });
        }
        let rom = Arc::new(std::fs::read(path).map_err(|error| error.to_string())?);
        let build: Build = match model {
            Model::GameBoy => Arc::new(move || boxed(GameBoy::new(rom.to_vec()))),
            Model::GameBoyAdvance => Arc::new(move || boxed(GameBoyAdvance::new(rom.to_vec()))),
            _ => Arc::new(move || boxed(NintendoDs::new(Arc::clone(&rom)))),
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

    pub fn standing_for(self, original: &Path) -> Result<Self, String> {
        let mut header = Vec::new();
        std::fs::File::open(original)
            .and_then(|rom| rom.take(HEADER).read_to_end(&mut header))
            .map_err(|error| error.to_string())?;
        let build = Arc::clone(&self.build);
        Ok(Self {
            build: Arc::new(move || {
                let mut core = build()?;
                core.stand_for(&header);
                Ok(core)
            }),
            ..self
        })
    }

    pub(crate) fn build(&self) -> Result<Box<dyn Core>, String> {
        (self.build)()
    }
}

use pklab_coop::ds::depth::Depth;
use pklab_coop::gb::device::Device;
use pklab_emu::ctr::{native, use_fast_cores, Nintendo3Ds, Options};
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

    fn rest(&mut self) -> bool {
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

    fn rest(&mut self) -> bool {
        NintendoDs::rest(self)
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

fn open_with_guests(rom: &Path, console: &Path) -> Result<Nintendo3Ds, Error> {
    match native::open_avatar(rom, Options::new(console)) {
        Ok(core) => Ok(core),
        Err(native::Refusal::Open(error)) => Err(error),
        Err(_) => Nintendo3Ds::open(rom, Options::new(console)),
    }
}

fn open_3ds(rom: &Path, folder: &Path, guests: bool) -> Result<Nintendo3Ds, Error> {
    let consoles = (1..=CONSOLES).map(|number| folder.join(number.to_string()));
    consoles
        .map(|console| match guests {
            true => open_with_guests(rom, &console),
            false => Nintendo3Ds::open(rom, Options::new(console)),
        })
        .find(|opened| !matches!(opened, Err(Error::SaveInUse)))
        .unwrap_or(Err(Error::SaveInUse))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{create_dir_all, write};
    use tempfile::TempDir;

    const ORAS_ROOT: &str = r"C:\pkmn\_3dstest\exe2m\ctr23";
    const ORAS_TITLE: u64 = 0x0004_0000_0011_C400;
    const CODE_BASE: u32 = 0x0010_0000;
    const PATCH_AT: u32 = 0x0014_E348;

    fn number(mut value: usize, out: &mut Vec<u8>) {
        loop {
            let byte = (value & 0x7F) as u8;
            value >>= 7;
            if value == 0 {
                out.push(byte | 0x80);
                return;
            }
            out.push(byte);
            value -= 1;
        }
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        !crc
    }

    fn bps(source: &[u8], offset: usize, replacement: &[u8]) -> Vec<u8> {
        let mut target = source.to_vec();
        target[offset..offset + replacement.len()].copy_from_slice(replacement);
        let mut patch = b"BPS1".to_vec();
        number(source.len(), &mut patch);
        number(target.len(), &mut patch);
        number(0, &mut patch);
        number((offset - 1) << 2, &mut patch);
        number(((replacement.len() - 1) << 2) | 1, &mut patch);
        patch.extend_from_slice(replacement);
        let after = source.len() - offset - replacement.len();
        number((after - 1) << 2, &mut patch);
        patch.extend_from_slice(&crc32(source).to_le_bytes());
        patch.extend_from_slice(&crc32(&target).to_le_bytes());
        let checksum = crc32(&patch);
        patch.extend_from_slice(&checksum.to_le_bytes());
        patch
    }

    #[test]
    #[ignore = "requires copied ORAS ROM C:\\pkmn\\_3dstest\\exe2m\\ctr23\\roms\\RO.3ds"]
    fn cartridge_open_uses_the_bps_mod_in_the_first_available_console_slot() {
        let root = Path::new(ORAS_ROOT);
        let rom = root.join("roms/RO.3ds");
        let source = zakuro_fs::Title::load(&rom).unwrap().code().unwrap();
        let consoles = TempDir::new_in(root).unwrap();
        let console1 = consoles.path().join("1");
        let console2 = consoles.path().join("2");
        let slot2_mod = console2.join("mods").join(format!("{ORAS_TITLE:016X}"));
        create_dir_all(&slot2_mod).unwrap();

        let expected = 0x1111_1111u32;
        let offset = (PATCH_AT - CODE_BASE) as usize;
        write(
            slot2_mod.join("code.bps"),
            bps(&source, offset, &expected.to_le_bytes()),
        )
        .unwrap();

        let held = Nintendo3Ds::open(&rom, Options::new(console1)).unwrap();
        let cartridge = Cartridge::open(&rom, consoles.path()).unwrap();
        let mut core = (cartridge.build)().unwrap();
        let mut bytes = [0; 4];
        core.read(PATCH_AT, &mut bytes);
        assert_eq!(u32::from_le_bytes(bytes), expected);
        drop(core);
        drop(held);
    }
}

type Build = Arc<dyn Fn() -> Result<Box<dyn Core>, String> + Send + Sync>;

#[derive(Clone)]
pub struct Cartridge {
    pub model: Model,
    pub path: Option<PathBuf>,
    build: Build,
    guests: Option<Build>,
    pub(crate) rom: Option<Arc<Vec<u8>>>,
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
            let build = |guests| -> Build {
                let (rom, folder) = (path.to_owned(), consoles.to_owned());
                Arc::new(move || boxed(open_3ds(&rom, &folder, guests)))
            };
            return Ok(Self {
                model,
                path: Some(path.to_owned()),
                build: build(false),
                guests: Some(build(true)),
                rom: None,
            });
        }
        let rom = Arc::new(std::fs::read(path).map_err(|error| error.to_string())?);
        let kept = (model == Model::NintendoDs).then(|| Arc::clone(&rom));
        let build: Build = match model {
            Model::GameBoy => Arc::new(move || boxed(GameBoy::new(rom.to_vec()))),
            Model::GameBoyAdvance => Arc::new(move || boxed(GameBoyAdvance::new(rom.to_vec()))),
            _ => Arc::new(move || boxed(NintendoDs::new(Arc::clone(&rom)))),
        };
        Ok(Self {
            model,
            path: Some(path.to_owned()),
            build,
            guests: None,
            rom: kept,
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
            guests: None,
            rom: None,
        }
    }

    pub fn with_guests(mut self) -> Self {
        self.build = self.guests.take().unwrap_or(self.build);
        self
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

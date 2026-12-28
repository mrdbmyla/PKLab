use super::{patch_beside, Nintendo3Ds, Options};
use crate::{Emulator, Error};
use sha2::{Digest, Sha256};
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use zakuro_core::memory::{MemoryState, Permission};
use zakuro_core::mods;
use zakuro_fs::ncch::ExHeader;
use zakuro_fs::{lz77, Title};

const PAGE: u64 = 0x1000;
const LARGEST: u64 = 64 << 20;
const MODS: [&str; 9] = [
    "code.bin",
    "code.ips",
    "code.bps",
    "exefs/code.bin",
    "exefs/code.ips",
    "exefs/code.bps",
    "exheader.bin",
    "romfs",
    "romfs_ext",
];

pub struct Build {
    pub title: u64,
    pub text: [u32; 3],
    pub rodata: [u32; 3],
    pub data: [u32; 3],
    pub bss: u32,
    pub code_size: u32,
    pub sha256: [u8; 32],
    pub words: &'static [(u32, u32)],
}

pub const ORAS_RUBY: Build = Build {
    title: 0x0004_0000_0011_C400,
    text: [0x0010_0000, 0x47A, 0x0047_9604],
    rodata: [0x0057_A000, 0x72, 0x0007_1A14],
    data: [0x005E_C000, 0x44, 0x0004_39F4],
    bss: 0x0007_EC2C,
    code_size: 0x0053_0000,
    sha256: [
        0xD5, 0x87, 0xC9, 0x8A, 0xC5, 0xC4, 0xDE, 0xDA, 0xCF, 0x9B, 0xE4, 0xBA, 0xF2, 0xD6, 0xB7,
        0xD1, 0x01, 0x69, 0xE6, 0xA6, 0x3F, 0x8B, 0xC3, 0x5B, 0x13, 0x20, 0x02, 0xCC, 0x27, 0xBC,
        0x1A, 0x37,
    ],
    words: &[
        (0x0014_E348, 0xE59F_0004),
        (0x0014_E34C, 0xE590_0000),
        (0x0014_E350, 0xE12F_FF1E),
        (0x0014_E354, 0x0062_F7C4),
        (0x0010_8A48, 0xE92D_4070),
        (0x0010_8A4C, 0xE1A0_4000),
    ],
};

pub const ALPHA_SAPPHIRE: Build = Build {
    title: 0x0004_0000_0011_C500,
    text: [0x0010_0000, 0x47A, 0x0047_95FC],
    sha256: [
        0xB7, 0xF9, 0xCE, 0x60, 0x36, 0x1F, 0x37, 0x09, 0xED, 0x0C, 0xE8, 0x79, 0x65, 0x8A, 0xFE,
        0x10, 0xA7, 0x12, 0xF7, 0xDB, 0x06, 0x06, 0x40, 0xFA, 0x72, 0xBB, 0xA8, 0x26, 0x30, 0x1B,
        0x7C, 0x16,
    ],
    ..ORAS_RUBY
};

pub const Y: Build = Build {
    title: 0x0004_0000_0005_5E00,
    text: [0x0010_0000, 0x43C, 0x0043_BEDC],
    rodata: [0x0053_C000, 0x6A, 0x0006_9A44],
    data: [0x005A_6000, 0x45, 0x0004_40C0],
    bss: 0x0007_6858,
    code_size: 0x004E_B000,
    sha256: [
        0x62, 0x55, 0x4A, 0xC3, 0xD4, 0x94, 0xF6, 0xA3, 0x33, 0xD9, 0x2B, 0x15, 0x6A, 0xD2, 0x39,
        0x01, 0x71, 0x14, 0xEC, 0xF9, 0x53, 0x67, 0xA9, 0x7D, 0xB5, 0x7E, 0x25, 0x14, 0x56, 0x69,
        0x2F, 0xE7,
    ],
    words: &[(0x0010_8A88, 0xE92D_4070), (0x0010_8A8C, 0xE1A0_4000)],
};

pub const SUN: Build = Build {
    title: 0x0004_0000_0016_4800,
    text: [0x0010_0000, 0x496, 0x0049_57A0],
    rodata: [0x0059_6000, 0xA0, 0x0009_FE88],
    data: [0x0063_6000, 0x3D, 0x0003_C430],
    bss: 0x0003_00F4,
    code_size: 0x0057_3000,
    sha256: [
        0xCB, 0x56, 0x3B, 0xA5, 0x6E, 0xCA, 0xEE, 0xD2, 0xA9, 0x2F, 0x91, 0x03, 0x72, 0x24, 0xAB,
        0x45, 0x9C, 0x9E, 0x1E, 0xDA, 0x5E, 0xCF, 0xD5, 0xCA, 0x6C, 0xF3, 0x60, 0x51, 0x75, 0xB5,
        0x97, 0xE3,
    ],
    words: &[(0x003A_3958, 0xE92D_4070), (0x003A_395C, 0xE1A0_5000)],
};

pub const MOON: Build = Build {
    title: 0x0004_0000_0017_5E00,
    sha256: [
        0xFB, 0xE0, 0xCE, 0x6D, 0xA2, 0x15, 0x42, 0x54, 0x2F, 0x49, 0x64, 0x5F, 0xFF, 0x78, 0xBA,
        0x1B, 0x7E, 0x5E, 0x7C, 0xC1, 0x72, 0xCE, 0x4D, 0xAC, 0xEE, 0xB5, 0xC2, 0x6A, 0xB5, 0x4A,
        0xDB, 0xA1,
    ],
    ..SUN
};

pub const ULTRA_SUN: Build = Build {
    title: 0x0004_0000_001B_5000,
    text: [0x0010_0000, 0x4BA, 0x004B_99F0],
    rodata: [0x005B_A000, 0xAD, 0x000A_C948],
    data: [0x0066_7000, 0x3D, 0x0003_CD48],
    bss: 0x0003_01BC,
    code_size: 0x005A_4000,
    sha256: [
        0xB5, 0x38, 0x8F, 0x75, 0x00, 0xD9, 0x1B, 0xE0, 0x14, 0x99, 0xA9, 0x9C, 0xA0, 0x07, 0xC9,
        0x82, 0x12, 0x06, 0x86, 0x08, 0xED, 0x7C, 0x83, 0xC4, 0x39, 0x52, 0xE1, 0xD5, 0x14, 0x8E,
        0x9E, 0x09,
    ],
    words: &[(0x003B_2AE0, 0xE92D_4070), (0x003B_2AE4, 0xE1A0_5000)],
};

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Unreadable,
    Profile,
    Title,
    Layout,
    Code,
    Cheats,
    Layer,
    Mod(PathBuf),
    Image(u32),
    Open(Error),
}

impl Build {
    fn segments(&self) -> [[u32; 3]; 3] {
        [self.text, self.rodata, self.data]
    }

    fn mapped(&self) -> u64 {
        let pages = self.segments().map(|[_, pages, _]| u64::from(pages));
        pages.iter().sum::<u64>() * PAGE
    }

    fn is_complete(&self) -> bool {
        let fits = |[address, pages, size]: [u32; 3]| {
            let room = u64::from(pages) * PAGE;
            size > 0 && u64::from(size) <= room && u64::from(address) + room <= u64::from(u32::MAX)
        };
        let [address, _, size] = self.data.map(u64::from);
        self.title != 0
            && !self.words.is_empty()
            && self.sha256 != [0; 32]
            && self.segments().into_iter().all(fits)
            && self.code_size > 0
            && u64::from(self.code_size) <= self.mapped()
            && self.mapped() <= LARGEST
            && u64::from(self.bss) <= LARGEST
            && address + size + u64::from(self.bss) <= u64::from(u32::MAX)
    }

    fn describes(&self, header: &ExHeader) -> bool {
        let segments = [header.text, header.rodata, header.data]
            .map(|segment| [segment.address, segment.num_pages, segment.size]);
        segments == self.segments() && header.bss_size == self.bss
    }

    fn matches(&self, code: &[u8]) -> bool {
        code.len() as u64 == u64::from(self.code_size) && Sha256::digest(code)[..] == self.sha256
    }
}

pub fn open(rom: &Path, options: Options, build: &Build) -> Result<Nintendo3Ds, Refusal> {
    if !build.is_complete() {
        return Err(Refusal::Profile);
    }
    let title = catch_unwind(|| zakuro_fs::Title::load(rom))
        .ok()
        .and_then(Result::ok)
        .ok_or(Refusal::Unreadable)?;
    if title.program_id() != build.title {
        return Err(Refusal::Title);
    }
    if !build.describes(&title.exheader) {
        return Err(Refusal::Layout);
    }
    if unpacked_size(&title) != Some(build.code_size as usize) {
        return Err(Refusal::Code);
    }
    let code = catch_unwind(|| title.code())
        .ok()
        .and_then(Result::ok)
        .ok_or(Refusal::Unreadable)?;
    if !build.matches(&code) {
        return Err(Refusal::Code);
    }
    drop((title, code));
    let data_dir = std::path::absolute(&options.data_dir)
        .map_err(|error| Refusal::Open(Error::Storage(error.to_string())))?;
    if let Some(path) = patch_beside(rom).or_else(|| mod_file(&data_dir, build.title)) {
        return Err(Refusal::Mod(path));
    }
    let title = Some(build.title);
    let mut console = Nintendo3Ds::open_as(rom, options, title).map_err(Refusal::Open)?;
    check(&mut console, build)?;
    Ok(console)
}

fn mod_file(data_dir: &Path, title: u64) -> Option<PathBuf> {
    let folder = mods::dir(data_dir, title);
    let mut places = MODS.iter().map(|name| folder.join(name));
    places.find(|path| !matches!(path.try_exists(), Ok(false)))
}

struct Avatar {
    build: &'static Build,
    page: u32,
    hook: u32,
    image: &'static [u8],
}

const AVATARS: [Avatar; 6] = [
    Avatar {
        build: &ORAS_RUBY,
        page: 0x006A_F000,
        hook: 0x0010_8A48,
        image: include_bytes!("avatar/or.bin"),
    },
    Avatar {
        build: &ALPHA_SAPPHIRE,
        page: 0x006A_F000,
        hook: 0x0010_8A48,
        image: include_bytes!("avatar/as.bin"),
    },
    Avatar {
        build: &Y,
        page: 0x0066_1000,
        hook: 0x0010_8A88,
        image: include_bytes!("avatar/y.bin"),
    },
    Avatar {
        build: &SUN,
        page: 0x006A_4000,
        hook: 0x003A_3958,
        image: include_bytes!("avatar/s.bin"),
    },
    Avatar {
        build: &MOON,
        page: 0x006A_4000,
        hook: 0x003A_3958,
        image: include_bytes!("avatar/s.bin"),
    },
    Avatar {
        build: &ULTRA_SUN,
        page: 0x006D_5000,
        hook: 0x003B_2AE0,
        image: include_bytes!("avatar/us.bin"),
    },
];

pub fn open_avatar(rom: &Path, options: Options) -> Result<Nintendo3Ds, Refusal> {
    let title = catch_unwind(|| zakuro_fs::Title::load(rom).map(|title| title.program_id()))
        .ok()
        .and_then(Result::ok)
        .ok_or(Refusal::Unreadable)?;
    let avatar = AVATARS.iter().find(|avatar| avatar.build.title == title);
    let Avatar {
        build,
        page,
        hook,
        image,
    } = avatar.ok_or(Refusal::Title)?;
    let mut core = open(rom, options, build)?;
    let region = core.system.kernel.memory_region;
    let memory = &mut core.system.memory;
    for (at, permission) in [(*page, Permission::RX), (page + 4096, Permission::RW)] {
        if memory.mapping_at(at).is_some() {
            return Err(Refusal::Layout);
        }
        let block = memory.phys.allocate_top(region, 4096);
        let block = block.ok_or(Refusal::Layout)?;
        if !memory.zero_physical(block.addr, 4096) {
            return Err(Refusal::Layout);
        }
        memory.map(at, block.addr, 4096, permission, MemoryState::Private);
    }
    let branch = (0xEA00_0000 | ((page - hook - 8) >> 2)).to_le_bytes();
    for (address, bytes) in [(*page, *image), (*hook, branch.as_slice())] {
        core.write(address, bytes);
        if read(&mut core, address, bytes.len() as u64).as_deref() != Some(bytes) {
            return Err(Refusal::Image(address));
        }
    }
    Ok(core)
}

fn unpacked_size(title: &Title) -> Option<usize> {
    let raw = title.exefs_file(".code")?;
    if title.exheader.compress_code {
        lz77::decompressed_size(raw).ok()
    } else {
        Some(raw.len())
    }
}

fn read(console: &mut Nintendo3Ds, address: u32, size: u64) -> Option<Vec<u8>> {
    let mut found = vec![0; usize::try_from(size).ok()?];
    if size > 0 && !console.is_mapped(address, found.len()) {
        return None;
    }
    console.read(address, &mut found);
    Some(found)
}

fn check(console: &mut Nintendo3Ds, build: &Build) -> Result<(), Refusal> {
    if console.title_id() != build.title {
        return Err(Refusal::Title);
    }
    let title = console.system.title.as_ref().ok_or(Refusal::Layout)?;
    if !build.describes(&title.exheader) {
        return Err(Refusal::Layout);
    }
    if unpacked_size(title) != Some(build.code_size as usize) {
        return Err(Refusal::Code);
    }
    if title.layered.is_some() {
        return Err(Refusal::Layer);
    }
    let config = &console.system.config;
    let data_dir = config.data_dir.as_deref();
    let appeared = data_dir.and_then(|data_dir| mod_file(data_dir, build.title));
    if let Some(path) = config.code_patch.clone().or(appeared) {
        return Err(Refusal::Mod(path));
    }
    let permissions = [Permission::RX, Permission::READ, Permission::RW];
    let mut code = Vec::new();
    for ([address, pages, _], permission) in build.segments().into_iter().zip(permissions) {
        let size = u64::from(pages) * PAGE;
        let mut mappings = console.system.memory.mappings();
        let is_there = mappings.any(|mapping| {
            mapping.base == address
                && u64::from(mapping.size) == size
                && mapping.permission == permission
        });
        if !is_there {
            return Err(Refusal::Layout);
        }
        drop(mappings);
        code.extend(read(console, address, size).ok_or(Refusal::Layout)?);
    }
    let (image, rest) = code
        .split_at_checked(build.code_size as usize)
        .ok_or(Refusal::Profile)?;
    if !build.matches(image) || rest.iter().any(|&byte| byte != 0) {
        return Err(Refusal::Code);
    }
    for &(address, word) in build.words {
        if read(console, address, 4).is_none_or(|found| found != word.to_le_bytes()) {
            return Err(Refusal::Image(address));
        }
    }
    let [address, pages, size] = build.text;
    check_empty(
        console,
        address + size,
        u64::from(pages) * PAGE - u64::from(size),
    )?;
    let [address, pages, size] = build.data.map(u64::from);
    let slack = (pages * PAGE - size).min(u64::from(build.bss));
    check_empty(console, (address + size) as u32, slack)?;
    let start = address + pages * PAGE;
    let past = (address + size + u64::from(build.bss)).saturating_sub(start);
    let extra = past.next_multiple_of(PAGE);
    for offset in (0..extra).step_by(PAGE as usize) {
        let mapping = console.system.memory.mapping_at((start + offset) as u32);
        if mapping.is_none_or(|m| m.permission != Permission::RW) {
            return Err(Refusal::Layout);
        }
    }
    check_empty(console, start as u32, extra)?;
    if console.system.cheats.iter().any(|cheat| cheat.enabled) {
        return Err(Refusal::Cheats);
    }
    Ok(())
}

fn check_empty(console: &mut Nintendo3Ds, address: u32, size: u64) -> Result<(), Refusal> {
    let is_empty = read(console, address, size).is_some_and(|found| found.iter().all(|&b| b == 0));
    is_empty.then_some(()).ok_or(Refusal::Image(address))
}

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../tests/native_rom/mod.rs"]
mod native_rom;
#[cfg(test)]
mod tests;

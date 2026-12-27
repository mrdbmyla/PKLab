use super::{patch_beside, Nintendo3Ds, Options};
use crate::{Emulator, Error};
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use zakuro_core::mods;

const PAGE: u32 = 0x1000;
const MODS: [&str; 7] = [
    "code.bin",
    "code.ips",
    "code.bps",
    "exefs/code.bin",
    "exefs/code.ips",
    "exefs/code.bps",
    "exheader.bin",
];

pub struct Build {
    pub title: u64,
    pub text: [u32; 3],
    pub words: &'static [(u32, u32)],
}

pub const ORAS_RUBY: Build = Build {
    title: 0x0004_0000_0011_C400,
    text: [0x0010_0000, 0x47A, 0x0047_9604],
    words: &[
        (0x0014_E348, 0xE59F_0004),
        (0x0014_E34C, 0xE590_0000),
        (0x0014_E350, 0xE12F_FF1E),
        (0x0014_E354, 0x0062_F7C4),
        (0x0010_8A48, 0xE92D_4070),
        (0x0010_8A4C, 0xE1A0_4000),
    ],
};

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Unreadable,
    Title,
    Layout,
    Mod(PathBuf),
    Image(u32),
    Open(Error),
}

pub fn open(rom: &Path, options: Options, build: &Build) -> Result<Nintendo3Ds, Refusal> {
    let title = catch_unwind(|| zakuro_fs::Title::load(rom))
        .ok()
        .and_then(Result::ok)
        .ok_or(Refusal::Unreadable)?;
    if title.program_id() != build.title {
        return Err(Refusal::Title);
    }
    let text = title.exheader.text;
    if [text.address, text.num_pages, text.size] != build.text {
        return Err(Refusal::Layout);
    }
    drop(title);
    let data_dir = std::path::absolute(&options.data_dir)
        .map_err(|error| Refusal::Open(Error::Storage(error.to_string())))?;
    let folder = mods::dir(&data_dir, build.title);
    let mut places = MODS.iter().map(|name| folder.join(name));
    if let Some(path) = patch_beside(rom).or_else(|| places.find(|path| path.exists())) {
        return Err(Refusal::Mod(path));
    }
    let mut console = Nintendo3Ds::open(rom, options).map_err(Refusal::Open)?;
    check(&mut console, build)?;
    Ok(console)
}

fn check(console: &mut Nintendo3Ds, build: &Build) -> Result<(), Refusal> {
    for &(address, word) in build.words {
        let mut found = [0; 4];
        let mapped = console.is_mapped(address, found.len());
        console.read(address, &mut found);
        if !mapped || u32::from_le_bytes(found) != word {
            return Err(Refusal::Image(address));
        }
    }
    let [address, pages, size] = build.text;
    let hole = address + size;
    let mut found = vec![0xFF; (pages * PAGE).saturating_sub(size) as usize];
    let mapped = console.is_mapped(hole, found.len());
    console.read(hole, &mut found);
    if !mapped || found.iter().any(|&byte| byte != 0) {
        return Err(Refusal::Image(hole));
    }
    Ok(())
}

use crate::bw2_coop_rom::{arm9, verified_bw2_rom, version};
use crate::bytes::{clip, find, off_at, pack32, part, put, put32, u16_at};
use crate::error::{refuse, Res};
use crate::nds::{blz, crc16};
use crate::tables::coop_patch::*;
use std::collections::hash_map::RandomState;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const LOAD: usize = 0x0200_4000;
const RAM: usize = 0x0200_0000;
const RAM_SIZE: usize = 0x40_0000;
const MODULE: usize = 0xFB0;
const SECTION: usize = 0x100;
const STORED: usize = 0x7_7800;
const CODE_AT: usize = 0x4000;
const TITLE_AT: usize = 0x3F_FE00;
const STATE_HEAD: usize = 0x40_1000;

pub fn static_arm9(code: &[u8], module: usize) -> Res<Vec<u8>> {
    let word = |k: usize| off_at(code, module.saturating_add(4 * k));
    let (start, end, source, bss) = (word(0)?, word(1)?, word(2)?, word(3)?);
    let body = code.len().checked_sub(AUTOLOAD.len());
    let known = module == MODULE
        && end == LOAD + code.len()
        && Some(start) == end.checked_sub(AUTOLOAD.len())
        && Some(source) == start.checked_sub(0x1480)
        && source == bss;
    let call = FRAME_CALL - LOAD;
    let body = match body.map(|size| code.split_at(size)) {
        Some((body, AUTOLOAD)) if known && clip(code, call, call + 4) == ORIGINAL_FRAME_CALL => {
            body
        }
        _ => return refuse("Unexpected BW2 ARM9 autoload layout"),
    };
    let mut out = body.to_vec();
    put(&mut out, call, PARTNER_FRAME_CALL)?;
    out.extend(STATIC_CODE);
    out.resize(body.len() + SECTION, 0);
    out.extend(AUTOLOAD);
    out.extend(pack32(&[SCRATCH as u32, SECTION as u32, 0, 0x700]));
    put32(&mut out, module, (start + SECTION) as u32)?;
    put32(&mut out, module + 4, (end + SECTION + 0x10) as u32)?;
    Ok(out)
}

pub fn static_state(ram: &[u8]) -> bool {
    let (call, hook) = (FRAME_CALL - RAM, SCRATCH - RAM);
    clip(ram, call, call + 4) == PARTNER_FRAME_CALL
        && clip(ram, hook, hook + STATIC_CODE.len()) == STATIC_CODE
}

fn known_game(rom: &Path) -> Res<Option<&'static str>> {
    let mut title = Vec::new();
    File::open(rom)?.take(12).read_to_end(&mut title)?;
    let end = title.iter().rposition(|b| !matches!(b, 0 | b' '));
    title.truncate(end.map_or(0, |at| at + 1));
    let found = REVISIONS.iter().find(|(game, _)| game.as_bytes() == title);
    Ok(found.map(|(game, _)| *game))
}

fn ram_at(state: &[u8], game: &str) -> Option<usize> {
    let title = [game.as_bytes(), b"\0"].concat();
    let at = find(clip(state, TITLE_AT, STATE_HEAD), &title)?;
    (at <= 0x1000 && state.len() >= at + RAM_SIZE).then_some(at)
}

pub fn patched_state(rom: &Path, state: &Path) -> Res<bool> {
    let Some(game) = known_game(rom)? else {
        return Ok(false);
    };
    let mut head = Vec::new();
    let read = File::open(state).and_then(|f| f.take(STATE_HEAD as u64).read_to_end(&mut head));
    let ram = read.ok().and_then(|_| ram_at(&head, game));
    Ok(ram.is_some_and(|at| static_state(clip(&head, at, at + RAM_SIZE))))
}

pub fn upgraded_state(rom: &Path, state: &Path) -> Res<Option<Vec<u8>>> {
    let Some(game) = known_game(rom)? else {
        return Ok(None);
    };
    Ok(upgraded(fs::read(state)?, game))
}

pub fn static_hook(ram: &[u8]) -> Option<[(usize, Vec<u8>); 2]> {
    let (call, hook) = (FRAME_CALL - RAM, SCRATCH - RAM);
    let area = part(ram, hook, SCRATCH_SIZE).ok()?;
    let convertible = match part(ram, call, 4).ok()? {
        ORIGINAL_FRAME_CALL => area.iter().all(|b| *b == 0),
        PARTNER_FRAME_CALL => area.starts_with(LIVE_HOOK),
        _ => false,
    };
    let mut fixed = STATIC_CODE.to_vec();
    fixed.resize(SCRATCH_SIZE, 0);
    convertible.then(|| [(hook, fixed), (call, PARTNER_FRAME_CALL.to_vec())])
}

fn upgraded(mut state: Vec<u8>, game: &str) -> Option<Vec<u8>> {
    let sound = state.starts_with(b"MELN")
        && matches!(u16_at(&state, 4), Ok(12 | 13))
        && off_at(&state, 8).ok()? == state.len();
    let ram = ram_at(&state, game).filter(|_| sound)?;
    for (at, code) in static_hook(clip(&state, ram, ram + RAM_SIZE))? {
        put(&mut state, ram + at, &code).ok()?;
    }
    Some(state)
}

fn stored(file: &mut File, size: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    file.take(size as u64).read_to_end(&mut out)?;
    Ok(out)
}

pub fn patch_copy(path: &Path) -> Res<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let mut image = stored(&mut file, STORED)?;
    let word = |k: usize| off_at(&image, 0x20 + 4 * k);
    let (offset, entry, load, size) = (word(0)?, word(1)?, word(2)?, word(3)?);
    let sound = (offset, entry, load) == (CODE_AT, 0x0200_4800, LOAD)
        && size > 0
        && offset + size <= image.len()
        && off_at(&image, 0x50)? == image.len()
        && clip(&image, offset + size, image.len())
            .iter()
            .all(|b| *b == 0xFF);
    if !sound {
        return refuse("Unexpected BW2 ARM9 storage");
    }
    let boot = arm9(&image)?;
    let mut expected = static_arm9(&boot.code, boot.module)?;
    let room = image.len() - offset;
    let packed = blz::compress(&expected, CODE_AT)?;
    let Some(packed) = packed.filter(|packed| packed.len() <= room) else {
        return refuse("BW2 ARM9 does not fit");
    };
    let end = (LOAD + packed.len()) as u32;
    put32(&mut expected, boot.module + 0x14, end)?;
    image.truncate(offset);
    image.extend(&packed);
    image.resize(offset + room, 0xFF);
    put32(&mut image, offset + boot.module + 0x14, end)?;
    put32(&mut image, 0x2C, packed.len() as u32)?;
    let sum = crc16(clip(&image, 0, 0x15E));
    put(&mut image, 0x15E, &sum.to_le_bytes())?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&image)?;
    file.sync_all()?;
    let actual = stored(&mut file, image.len())?;
    if actual != image || arm9(&actual)?.code != expected {
        return refuse("Invalid BW2 ARM9 readback");
    }
    Ok(())
}

#[derive(Debug)]
pub struct Prepared {
    folder: PathBuf,
    rom: PathBuf,
}

impl Prepared {
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn rom(&self) -> &Path {
        &self.rom
    }

    fn new(base: &Path, rom: &Path) -> Res<Self> {
        loop {
            let word = RandomState::new().build_hasher().finish();
            let folder = base.join(format!("bw2-{word:016x}"));
            match fs::create_dir(&folder) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
                Ok(()) => {
                    let rom = folder.join(rom.file_name().unwrap_or_default());
                    return Ok(Self { folder, rom });
                }
            }
        }
    }
}

impl Drop for Prepared {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

pub fn prepare(rom: &Path, base: &Path) -> Res<Prepared> {
    let fingerprint = version(rom)?;
    let revision = verified_bw2_rom(rom)?.filter(|found| {
        REVISIONS
            .iter()
            .any(|(game, code)| found.game == *game && found.code == **code)
    });
    let Some(revision) = revision else {
        return refuse("Unsupported BW2 revision");
    };
    let copy = Prepared::new(base, rom)?;
    io::copy(&mut File::open(rom)?, &mut File::create_new(copy.rom())?)?;
    if version(rom)? != fingerprint || verified_bw2_rom(copy.rom())? != Some(revision) {
        return refuse("BW2 ROM changed during preparation");
    }
    patch_copy(copy.rom())?;
    Ok(copy)
}

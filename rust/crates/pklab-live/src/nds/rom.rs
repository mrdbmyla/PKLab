use crate::bytes::{u16_at, u32_at};
use pklab_rom::nds::narc::Narc;
use pklab_rom::nds::{file, title};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const HEAD: u64 = 12;
const FRENCH: Option<&u8> = Some(&b'F');
const LANGUAGE: usize = 15;
const PACKED: u16 = 0xF100;
const PACKED_END: u32 = 0x1FF;

pub(super) type Files = HashMap<&'static str, Vec<Vec<u8>>>;

pub(super) fn shown(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn has_title(path: &Path, key: &str) -> bool {
    let mut head = vec![];
    let read = fs::File::open(path).and_then(|file| file.take(HEAD).read_to_end(&mut head));
    read.is_ok() && title(&head) == key
}

pub(super) fn find_rom(key: &str, known: Option<&Path>, folders: &[PathBuf]) -> Option<PathBuf> {
    if let Some(path) = known.filter(|path| has_title(path, key)) {
        return Some(path.into());
    }
    folders.iter().find_map(|folder| {
        let entries = fs::read_dir(folder).ok()?;
        let mut names: Vec<_> = entries.flatten().map(|entry| entry.file_name()).collect();
        names.sort();
        let is_ds =
            |name: &&std::ffi::OsString| name.to_string_lossy().to_lowercase().ends_with(".nds");
        let mut paths = names.iter().filter(is_ds).map(|name| folder.join(name));
        paths.find(|path| has_title(path, key))
    })
}

pub(super) fn is_french(rom: &[u8]) -> bool {
    rom.get(LANGUAGE) == FRENCH
}

pub(super) fn members(rom: &[u8], path: &str) -> Result<Vec<Vec<u8>>, String> {
    let raw = file(rom, path).map_err(shown)?;
    Ok(Narc::parse(&raw).map_err(shown)?.members)
}

fn unpack9(words: &[u16]) -> Vec<u16> {
    let (mut bits, mut held, mut out) = (0_u32, 0, vec![]);
    for word in words {
        bits |= u32::from(*word) << held;
        held += 16;
        while held >= 9 {
            let glyph = bits & PACKED_END;
            bits >>= 9;
            held -= 9;
            if glyph == PACKED_END {
                return out;
            }
            out.push(glyph as u16);
        }
    }
    out
}

pub(super) fn text_units(bank: &[u8], block: usize, index: usize) -> Option<Vec<u16>> {
    let head = block + 4 + 8 * index;
    let start = block + u32_at(bank, head)? as usize;
    let length = usize::from(u16_at(bank, head + 4)?);
    u16_at(bank, head + 6)?;
    let raw = bank.get(start..start + 2 * length)?.as_chunks::<2>().0;
    let mut units: Vec<u16> = raw.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    let mut key = units.last()? ^ 0xFFFF;
    for unit in units.iter_mut().rev() {
        *unit ^= key;
        key = key.rotate_right(3);
    }
    Some(match units.split_first() {
        Some((&PACKED, rest)) => unpack9(rest),
        _ => units,
    })
}

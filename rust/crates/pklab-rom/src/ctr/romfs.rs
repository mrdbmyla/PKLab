use super::disk::Disk;
use crate::bytes::{part, u32_at};
use crate::error::{refuse, Res, RomError};
use std::collections::{HashMap, HashSet};

const MEDIA: u64 = 0x200;
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub at: u64,
    pub size: u64,
    pub meta: u64,
}

#[derive(Debug)]
pub struct RomFs {
    pub files: HashMap<String, Entry>,
    start: u64,
    end: u64,
    lv3: u64,
    data_off: u64,
}

pub fn partition(head: &[u8]) -> Res<u64> {
    match head.get(0x100..0x104) {
        Some(b"NCSD") => Ok(u64::from(u32_at(head, 0x120)?) * MEDIA),
        Some(b"NCCH") => Ok(0),
        _ => refuse("ROM 3DS non reconnue"),
    }
}

fn u64_at(data: &[u8], at: usize) -> Res<u64> {
    Ok(u64::from(u32_at(data, at)?) | u64::from(u32_at(data, at + 4)?) << 32)
}

fn wide(data: &[u8]) -> String {
    String::from_utf16_lossy(&crate::bytes::words(data))
}

impl RomFs {
    pub fn open(disk: &Disk) -> Res<Self> {
        let part_at = partition(&disk.read(0, 0x200)?)?;
        let ncch = disk.read(part_at, 0x200)?;
        if ncch.get(0x100..0x104) != Some(b"NCCH") {
            return refuse("partition NCCH absente");
        }
        if ncch.get(0x18F).copied().unwrap_or(0) & 4 == 0 {
            return refuse("ROM chiffrée (non prise en charge)");
        }
        let start = part_at + u64::from(u32_at(&ncch, 0x1B0)?) * MEDIA;
        let ivfc = disk.read(start, 0x60)?;
        if ivfc.get(..4) != Some(b"IVFC") {
            return refuse("RomFS invalide");
        }
        let master = u64::from(u32_at(&ivfc, 8)?);
        let block = 1_u64.checked_shl(u32_at(&ivfc, 0x4C)?);
        let block = block.filter(|b| *b <= 1 << 32).ok_or(RomError::Truncated)?;
        let lv3 = start + (0x60 + master).div_ceil(block) * block;
        let head = disk.read(lv3, 0x28)?;
        let word = |i: usize| u32_at(&head, 4 * i).map(u64::from);
        let mut out = Self {
            files: HashMap::new(),
            start,
            end: start + u64::from(u32_at(&ncch, 0x1B4)?) * MEDIA,
            lv3,
            data_off: word(9)?,
        };
        let folders = disk.read(lv3 + word(3)?, word(4)?)?;
        let files = disk.read(lv3 + word(7)?, word(8)?)?;
        out.walk(&folders, &files, lv3 + word(7)?)?;
        Ok(out)
    }

    fn walk(&mut self, folders: &[u8], files: &[u8], meta: u64) -> Res<()> {
        let (mut seen, mut known) = (HashSet::new(), HashSet::new());
        let mut todo = vec![(0_u32, String::new())];
        while let Some((at, prefix)) = todo.pop() {
            if !seen.insert(at) {
                return Err(RomError::Truncated);
            }
            let d = at as usize;
            let name = wide(part(
                folders,
                d + 0x18,
                u32_at(folders, d + 0x14)? as usize,
            )?);
            let path = if at == 0 {
                String::new()
            } else {
                format!("{prefix}{name}/")
            };
            let mut file = u32_at(folders, d + 12)?;
            while file != NONE {
                if !known.insert(file) {
                    return Err(RomError::Truncated);
                }
                let f = file as usize;
                let name = part(files, f + 0x20, u32_at(files, f + 0x1C)? as usize)?;
                let at = self.lv3 + self.data_off;
                let entry = Entry {
                    at: at
                        .checked_add(u64_at(files, f + 8)?)
                        .ok_or(RomError::Truncated)?,
                    size: u64_at(files, f + 16)?,
                    meta: meta + u64::from(file),
                };
                self.files.insert(format!("{path}{}", wide(name)), entry);
                file = u32_at(files, f + 4)?;
            }
            let mut child = u32_at(folders, d + 8)?;
            let mut brothers = HashSet::new();
            while child != NONE && brothers.insert(child) {
                todo.push((child, path.clone()));
                child = u32_at(folders, child as usize + 4)?;
            }
        }
        Ok(())
    }

    pub fn entry(&self, name: &str) -> Res<Entry> {
        let found = self.files.get(name).copied();
        found.ok_or_else(|| RomError::Missing(name.into()))
    }

    pub fn read(&self, disk: &Disk, name: &str) -> Res<Vec<u8>> {
        let entry = self.entry(name)?;
        disk.read(entry.at, entry.size)
    }
}

pub fn put(disk: &mut Disk, name: &str, data: Vec<u8>) -> Res<u64> {
    let fs = RomFs::open(disk)?;
    let entry = fs.entry(name)?;
    let size = data.len() as u64;
    let mut at = entry.at;
    if size > entry.size {
        let ends = fs.files.values().map(|e| e.at.saturating_add(e.size));
        at = ends.max().unwrap_or(0).saturating_add(0xF) & !0xF;
        if at.saturating_add(size) > fs.end {
            return refuse(format!("Pas assez de place dans la RomFS ({name})"));
        }
        let level = (at + size - fs.lv3).to_le_bytes().to_vec();
        disk.write(fs.start + 0x44, level);
    }
    let mut place = (at - fs.lv3 - fs.data_off).to_le_bytes().to_vec();
    place.extend(size.to_le_bytes());
    disk.write(entry.meta + 8, place);
    disk.write(at, data);
    Ok(at)
}

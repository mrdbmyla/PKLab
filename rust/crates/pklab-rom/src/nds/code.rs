use super::{
    blz, fat, fat_entry, fix_header, keep_readable, new_place, next_start, overlay_entry, set_span,
};
use crate::bytes::{clip, fill, find, off_at, part, put, put32, u32_at};
use crate::error::{refuse, Res, RomError};

const PARAMS_MARK: [u8; 4] = 0xDEC0_0621_u32.to_le_bytes();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Arm9,
    Overlay(usize),
}

pub struct Arm9Head {
    pub at: usize,
    pub load: usize,
    pub size: usize,
}

pub fn arm9_head(rom: &[u8]) -> Res<Arm9Head> {
    Ok(Arm9Head {
        at: off_at(rom, 0x20)?,
        load: off_at(rom, 0x28)?,
        size: off_at(rom, 0x2C)?,
    })
}

fn params(code: &[u8]) -> Option<usize> {
    find(code, &PARAMS_MARK)?.checked_sub(0x1C)
}

pub fn arm9_read(rom: &[u8]) -> Res<(Vec<u8>, usize)> {
    let head = arm9_head(rom)?;
    let raw = clip(rom, head.at, head.at + head.size);
    let Some(module) = params(raw) else {
        return refuse("ARM9 : paramètres introuvables");
    };
    let end = off_at(raw, module + 0x14)?;
    if end == 0 {
        return Ok((raw.to_vec(), module));
    }
    let cut = end.checked_sub(head.load).ok_or(RomError::Truncated)?;
    let mut code = blz::decompress(clip(raw, 0, cut))?;
    code.extend(clip(raw, cut, raw.len()));
    Ok((code, module))
}

pub fn arm9_write(rom: &mut Vec<u8>, code: &[u8], module: usize) -> Res<()> {
    let head = arm9_head(rom)?;
    let current = clip(rom, head.at, head.at + head.size).to_vec();
    let end = off_at(&current, module + 0x14)?;
    let (min_prefix, tail) = if end != 0 {
        let cut = end.checked_sub(head.load).ok_or(RomError::Truncated)?;
        let packed = clip(&current, 0, cut);
        let mark = packed.len().checked_sub(8).ok_or(RomError::Truncated)?;
        let encoded = off_at(packed, mark)? & 0xFF_FFFF;
        (
            packed.len().saturating_sub(encoded),
            clip(&current, cut, current.len()),
        )
    } else {
        (module + 0x20, &[][..])
    };
    let body = code
        .len()
        .checked_sub(tail.len())
        .ok_or(RomError::Truncated)?;
    let Some(mut data) = blz::compress(&code[..body], min_prefix.max(module + 0x20))? else {
        return refuse("ARM9 : compression impossible");
    };
    let packed_end = u32::try_from(head.load + data.len()).map_err(|_| RomError::Truncated)?;
    put32(&mut data, module + 0x14, packed_end)?;
    data.extend(tail);
    let old_end = head.at + head.size;
    let limit = fat(rom)?
        .1
        .iter()
        .filter(|(s, e)| *s >= old_end && e > s)
        .map(|(s, _)| *s)
        .min()
        .unwrap_or(usize::MAX)
        .min(off_at(rom, 0x50)?);
    fill(rom, head.at, old_end, 0xFF);
    let at = if head.at + data.len() > limit {
        new_place(rom, data.len())?
    } else {
        head.at
    };
    put(rom, at, &data)?;
    put32(rom, 0x20, at as u32)?;
    put32(rom, 0x2C, data.len() as u32)?;
    fix_header(rom)?;
    keep_readable(rom, at + data.len())
}

pub fn overlay_read(rom: &[u8], index: usize) -> Res<Vec<u8>> {
    let entry = overlay_entry(rom, index)?;
    let (start, end) = fat_entry(&fat(rom)?.1, entry.file)?;
    let raw = clip(rom, start, end);
    if entry.packed() {
        blz::decompress(raw)
    } else {
        Ok(raw.to_vec())
    }
}

pub fn overlay_write(rom: &mut Vec<u8>, index: usize, raw: &[u8]) -> Res<()> {
    let Some(data) = blz::compress(raw, 0)? else {
        return refuse(format!("overlay {index} : compression impossible"));
    };
    let entry = overlay_entry(rom, index)?;
    let (fat_at, spans) = fat(rom)?;
    let (start, end) = fat_entry(&spans, entry.file)?;
    let limit = next_start(rom, &spans, end)?;
    fill(rom, start, end, 0xFF);
    let at = if start + data.len() > limit {
        new_place(rom, data.len())?
    } else {
        start
    };
    put(rom, at, &data)?;
    set_span(rom, fat_at, entry.file, at, at + data.len())?;
    keep_readable(rom, at + data.len())?;
    let flags =
        u32_at(rom, entry.at + 28)? & 0xFF00_0000 | data.len() as u32 & 0xFF_FFFF | 0x0100_0000;
    put32(rom, entry.at + 28, flags)
}

pub fn overlay_patch(rom: &mut [u8], index: usize, at: usize, new: &[u8]) -> Res<bool> {
    let entry = overlay_entry(rom, index)?;
    if !entry.packed() {
        return Ok(false);
    }
    let (start, end) = fat_entry(&fat(rom)?.1, entry.file)?;
    let size = end.checked_sub(start).ok_or(RomError::Truncated)?;
    match blz::patch(part(rom, start, size)?, at, new)? {
        Some(data) => put(rom, start, &data).map(|()| true),
        None => Ok(false),
    }
}

pub fn read(rom: &[u8], place: Place) -> Res<Vec<u8>> {
    match place {
        Place::Arm9 => Ok(arm9_read(rom)?.0),
        Place::Overlay(index) => overlay_read(rom, index),
    }
}

pub fn set_bytes(rom: &mut Vec<u8>, place: Place, at: usize, new: &[u8]) -> Res<()> {
    let index = match place {
        Place::Overlay(index) => index,
        Place::Arm9 => {
            let head = arm9_head(rom)?;
            let raw = clip(rom, head.at, head.at + head.size);
            let packed = match params(raw) {
                Some(module) => u32_at(raw, module + 0x14)? != 0,
                None => false,
            };
            if !packed {
                return put(rom, head.at + at, new);
            }
            let (mut code, module) = arm9_read(rom)?;
            put(&mut code, at, new)?;
            return arm9_write(rom, &code, module);
        }
    };
    let entry = overlay_entry(rom, index)?;
    if !entry.packed() {
        let (start, _) = fat_entry(&fat(rom)?.1, entry.file)?;
        return put(rom, start + at, new);
    }
    if overlay_patch(rom, index, at, new)? {
        return Ok(());
    }
    let mut raw = overlay_read(rom, index)?;
    put(&mut raw, at, new)?;
    overlay_write(rom, index, &raw)
}

pub fn set_changed(rom: &mut Vec<u8>, place: Place, old: &[u8], new: &[u8]) -> Res<()> {
    match crate::bytes::diff_span(old, new) {
        Some((start, end)) => set_bytes(rom, place, start, part(new, start, end - start)?),
        None => Ok(()),
    }
}

pub mod blz;
pub mod code;
pub mod gfx;
pub mod narc;
pub mod text;

use crate::bytes::{fill, off_at, part, put, put16, put32, u16_at, u32_at, u8_at};
use crate::error::{refuse, Res, RomError};

const ROM_LIMIT: usize = 0x4000_0000;
const HEADER_ZONES: [(usize, usize); 6] = [
    (0x20, 0x2C),
    (0x30, 0x3C),
    (0x40, 0x44),
    (0x48, 0x4C),
    (0x50, 0x54),
    (0x58, 0x5C),
];

pub type Span = (usize, usize);

pub fn title(rom: &[u8]) -> String {
    let raw = &rom[..rom.len().min(12)];
    let raw = raw.split(|b| *b == 0).next().unwrap_or(&[]);
    let text: String = raw.iter().map(|b| char::from(*b)).collect();
    text.trim_end_matches(' ').to_string()
}

pub fn has_title(rom: &[u8], key: &str) -> bool {
    let raw = &rom[..rom.len().min(12)];
    let end = raw
        .iter()
        .rposition(|b| *b != 0 && *b != b' ')
        .map_or(0, |i| i + 1);
    &raw[..end] == key.as_bytes()
}

pub fn file_id(rom: &[u8], path: &str) -> Res<usize> {
    let table = off_at(rom, 0x40)?;
    let mut folder = 0xF000;
    let mut parts = path.split('/').peekable();
    while let Some(name) = parts.next() {
        let entry = table + 8 * (folder & 0xFFF);
        let mut at = table + off_at(rom, entry)?;
        let mut next = usize::from(u16_at(rom, entry + 4)?);
        let found = loop {
            let head = u8_at(rom, at)?;
            if head == 0 {
                return Err(RomError::Missing(path.into()));
            }
            let len = usize::from(head & 0x7F);
            let same = part(rom, at + 1, len)? == name.as_bytes();
            at += 1 + len;
            let id = if head & 0x80 != 0 {
                at += 2;
                usize::from(u16_at(rom, at - 2)?)
            } else {
                next += 1;
                next - 1
            };
            if same {
                break id;
            }
        };
        if parts.peek().is_none() {
            return Ok(found);
        }
        folder = found;
    }
    Err(RomError::Missing(path.into()))
}

pub fn file_span(rom: &[u8], path: &str) -> Res<Span> {
    let entry = off_at(rom, 0x48)? + 8 * file_id(rom, path)?;
    Ok((off_at(rom, entry)?, off_at(rom, entry + 4)?))
}

pub fn file(rom: &[u8], path: &str) -> Res<Vec<u8>> {
    let (start, end) = file_span(rom, path)?;
    Ok(crate::bytes::clip(rom, start, end).to_vec())
}

pub fn fat(rom: &[u8]) -> Res<(usize, Vec<Span>)> {
    let (at, size) = (off_at(rom, 0x48)?, off_at(rom, 0x4C)?);
    let spans = part(rom, at, size / 8 * 8)?
        .as_chunks::<8>()
        .0
        .iter()
        .map(|e| {
            let word = |i: usize| u32::from_le_bytes([e[i], e[i + 1], e[i + 2], e[i + 3]]) as usize;
            (word(0), word(4))
        })
        .collect();
    Ok((at, spans))
}

pub fn fat_entry(spans: &[Span], id: usize) -> Res<Span> {
    spans.get(id).copied().ok_or(RomError::Truncated)
}

pub fn content_end(rom: &[u8]) -> Res<usize> {
    let mut end = off_at(rom, 0x80)?;
    for (start, stop) in fat(rom)?.1 {
        if stop > start {
            end = end.max(stop);
        }
    }
    for (at, size) in HEADER_ZONES {
        end = end.max(off_at(rom, at)? + off_at(rom, size)?);
    }
    if u8_at(rom, 0x12)? & 2 != 0 {
        end = end.max(off_at(rom, 0x210)?);
    }
    Ok(end)
}

pub fn next_start(rom: &[u8], spans: &[Span], end: usize) -> Res<usize> {
    let after = spans.iter().filter(|(s, e)| *s >= end && e > s);
    Ok(after
        .map(|(s, _)| *s)
        .min()
        .unwrap_or(usize::MAX)
        .min(content_end(rom)?))
}

pub fn grow(rom: &mut Vec<u8>, needed: usize) -> Res<()> {
    let mut total = rom.len().max(1);
    while total < needed {
        total *= 2;
        if total > ROM_LIMIT {
            return refuse("ROM trop grande");
        }
    }
    rom.resize(total.max(rom.len()), 0xFF);
    Ok(())
}

pub fn new_place(rom: &mut Vec<u8>, size: usize) -> Res<usize> {
    let new = (content_end(rom)? + 0x1FF) & !0x1FF;
    grow(rom, new + size)?;
    Ok(new)
}

pub fn crc16(data: &[u8]) -> u16 {
    data.iter().fold(0xFFFF, |crc, b| {
        (0..8).fold(crc ^ u16::from(*b), |c, _| {
            if c & 1 != 0 {
                c >> 1 ^ 0xA001
            } else {
                c >> 1
            }
        })
    })
}

pub fn fix_header(rom: &mut [u8]) -> Res<()> {
    let crc = crc16(part(rom, 0, 0x15E)?);
    put16(rom, 0x15E, crc)
}

pub fn keep_readable(rom: &mut [u8], end: usize) -> Res<()> {
    if u8_at(rom, 0x12)? & 2 == 0 {
        return Ok(());
    }
    let units = end.div_ceil(0x80000);
    let limits = [u16_at(rom, 0x90)?, u16_at(rom, 0x92)?];
    if units > usize::from(limits[0].min(limits[1])) {
        let units = u16::try_from(units).map_err(|_| RomError::Truncated)?;
        put16(rom, 0x90, limits[0].max(units))?;
        put16(rom, 0x92, limits[1].max(units))?;
        fix_header(rom)?;
    }
    Ok(())
}

pub fn set_span(rom: &mut [u8], fat_at: usize, id: usize, start: usize, end: usize) -> Res<()> {
    let word = |v: usize| u32::try_from(v).map_err(|_| RomError::Truncated);
    put32(rom, fat_at + 8 * id, word(start)?)?;
    put32(rom, fat_at + 8 * id + 4, word(end)?)
}

pub fn replace_file(rom: &mut Vec<u8>, path: &str, data: &[u8]) -> Res<&'static str> {
    let id = file_id(rom, path)?;
    let (fat_at, spans) = fat(rom)?;
    let (start, end) = fat_entry(&spans, id)?;
    if start + data.len() <= next_start(rom, &spans, end)? {
        put(rom, start, data)?;
        fill(rom, start + data.len(), end, 0xFF);
        set_span(rom, fat_at, id, start, start + data.len())?;
        keep_readable(rom, start + data.len())?;
        return Ok("en place");
    }
    let new = new_place(rom, data.len())?;
    put(rom, new, data)?;
    fill(rom, start, end, 0xFF);
    set_span(rom, fat_at, id, new, new + data.len())?;
    keep_readable(rom, new + data.len())?;
    Ok("déplacé")
}

pub struct OverlayEntry {
    pub at: usize,
    pub file: usize,
    pub flags: u32,
}

impl OverlayEntry {
    pub fn packed(&self) -> bool {
        self.flags >> 24 & 1 != 0
    }
}

pub fn overlay_entry(rom: &[u8], index: usize) -> Res<OverlayEntry> {
    let at = off_at(rom, 0x50)? + 32 * index;
    Ok(OverlayEntry {
        at,
        file: off_at(rom, at + 24)?,
        flags: u32_at(rom, at + 28)?,
    })
}

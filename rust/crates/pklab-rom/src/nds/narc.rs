use super::{file_span, Span};
use crate::bytes::{clip, off_at, part, u16_at};
use crate::error::{refuse, Res, RomError};

pub struct Narc {
    pub members: Vec<Vec<u8>>,
    names: Vec<u8>,
}

fn layout(data: &[u8], base: usize) -> Res<Option<(Vec<Span>, Span, usize)>> {
    let mut at = base + usize::from(u16_at(data, base + 0xC)?);
    if part(data, base, 4)? != b"NARC" || part(data, at, 4)? != b"BTAF" {
        return Ok(None);
    }
    let (size, count) = (off_at(data, at + 4)?, usize::from(u16_at(data, at + 8)?));
    let entries = (0..count)
        .map(|i| {
            Ok((
                off_at(data, at + 12 + 8 * i)?,
                off_at(data, at + 16 + 8 * i)?,
            ))
        })
        .collect::<Res<Vec<_>>>()?;
    at += size;
    let names = (at, off_at(data, at + 4)?);
    at += names.1;
    if part(data, at, 4)? != b"GMIF" {
        return Ok(None);
    }
    Ok(Some((entries, names, at + 8)))
}

pub fn spans(rom: &[u8], path: &str) -> Res<Vec<Span>> {
    let (base, _) = file_span(rom, path)?;
    match layout(rom, base)? {
        Some((entries, _, image)) => Ok(entries
            .into_iter()
            .map(|(s, e)| (image + s, image + e))
            .collect()),
        None => refuse(format!("{path} : NARC invalide")),
    }
}

impl Narc {
    pub fn parse(data: &[u8]) -> Res<Self> {
        let Some((entries, names, image)) = layout(data, 0)? else {
            return refuse("NARC invalide");
        };
        Ok(Self {
            members: entries
                .into_iter()
                .map(|(s, e)| clip(data, image + s, image + e).to_vec())
                .collect(),
            names: clip(data, names.0, names.0 + names.1).to_vec(),
        })
    }

    pub fn open(rom: &[u8], path: &str) -> Res<Self> {
        let (start, end) = file_span(rom, path)?;
        Self::parse(clip(rom, start, end))
    }

    pub fn member(&self, index: usize) -> Res<&[u8]> {
        self.members
            .get(index)
            .map(Vec::as_slice)
            .ok_or(RomError::Truncated)
    }

    pub fn set(&mut self, index: usize, data: Vec<u8>) -> Res<()> {
        *self.members.get_mut(index).ok_or(RomError::Truncated)? = data;
        Ok(())
    }

    pub fn pack(&self) -> Vec<u8> {
        let (mut table, mut image) = (Vec::new(), Vec::new());
        for member in &self.members {
            table.extend((image.len() as u32).to_le_bytes());
            table.extend(((image.len() + member.len()) as u32).to_le_bytes());
            image.extend(member);
            image.resize(image.len().next_multiple_of(4), 0xFF);
        }
        let total = 16 + 12 + table.len() + self.names.len() + 8 + image.len();
        let mut out = Vec::with_capacity(total);
        out.extend(b"NARC\xFE\xFF\x00\x01");
        out.extend((total as u32).to_le_bytes());
        out.extend([16, 0, 3, 0]);
        out.extend(b"BTAF");
        out.extend((12 + table.len() as u32).to_le_bytes());
        out.extend((self.members.len() as u32).to_le_bytes());
        out.extend(table);
        out.extend(&self.names);
        out.extend(b"GMIF");
        out.extend((8 + image.len() as u32).to_le_bytes());
        out.extend(image);
        out
    }
}

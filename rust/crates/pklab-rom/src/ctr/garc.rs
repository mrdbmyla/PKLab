use super::disk::Disk;
use super::romfs::RomFs;
use crate::bytes::{clip, off_at, part, put, put32, u16_at, u32_at};
use crate::error::{refuse, Res, RomError};
use std::collections::BTreeMap;

const PAD_LIMIT: usize = 0x1_0000;

pub type Changes = BTreeMap<usize, Vec<u8>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub len: usize,
}

struct Index {
    head: Vec<u8>,
    data_off: usize,
    entries: Vec<usize>,
    fimb: usize,
}

impl Index {
    fn parse(head: Vec<u8>) -> Res<Self> {
        if head.get(..4) != Some(b"CRAG") {
            return refuse("GARC invalide");
        }
        let fato = off_at(&head, 4)?;
        if head.get(fato..fato + 4) != Some(b"OTAF") {
            return refuse("FATO absent");
        }
        let fatb = fato + off_at(&head, fato + 4)?;
        let count = usize::from(u16_at(&head, fato + 8)?);
        let entries = (0..count)
            .map(|i| Ok(fatb + 0xC + off_at(&head, fato + 0xC + 4 * i)?))
            .collect::<Res<_>>()?;
        Ok(Self {
            data_off: off_at(&head, 0x10)?,
            fimb: fatb.saturating_add(off_at(&head, fatb + 4).unwrap_or(0)),
            entries,
            head,
        })
    }

    fn bits(&self, i: usize) -> Res<u32> {
        let at = self.entries.get(i).ok_or(RomError::Truncated)?;
        u32_at(&self.head, *at)
    }

    fn span(&self, i: usize) -> Res<Span> {
        let at = self.entries.get(i).ok_or(RomError::Truncated)? + 4;
        let word = |k: usize| off_at(&self.head, at + 4 * k);
        Ok(Span {
            start: word(0)?,
            end: word(1)?,
            len: word(2)?,
        })
    }
}

pub struct Garc {
    raw: Vec<u8>,
    index: Index,
}

impl Garc {
    pub fn new(raw: Vec<u8>) -> Res<Self> {
        let data_off = off_at(&raw, 0x10)?;
        let index = Index::parse(clip(&raw, 0, data_off).to_vec())?;
        for i in 0..index.entries.len() {
            if index.bits(i)? != 0 {
                index.span(i)?;
            }
        }
        Ok(Self { raw, index })
    }

    pub fn read(disk: &Disk, fs: &RomFs, name: &str) -> Res<Self> {
        Self::new(fs.read(disk, name)?)
    }

    pub fn len(&self) -> usize {
        self.index.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.entries.is_empty()
    }

    pub fn single(&self, i: usize) -> bool {
        self.index.bits(i).is_ok_and(|b| b.count_ones() == 1)
    }

    pub fn get(&self, i: usize) -> &[u8] {
        match self.index.span(i) {
            Ok(span) if self.single(i) => {
                let at = self.index.data_off;
                clip(
                    &self.raw,
                    at.saturating_add(span.start),
                    at.saturating_add(span.end),
                )
            }
            _ => &[],
        }
    }

    pub fn members(&self) -> Vec<Vec<u8>> {
        (0..self.len()).map(|i| self.get(i).to_vec()).collect()
    }

    pub fn build(&self, changes: &Changes) -> Res<Vec<u8>> {
        let version = u16_at(&self.raw, 10)?;
        let pad = match version {
            0x0400 => 4,
            0x0600 => off_at(&self.raw, 0x20)?,
            _ => return refuse("version de GARC non prise en charge"),
        };
        if !(1..=PAD_LIMIT).contains(&pad) {
            return Err(RomError::Truncated);
        }
        let mut head = self.index.head.clone();
        let mut body = Vec::with_capacity(self.raw.len());
        let (mut largest, mut largest_pad) = (0, 0);
        for i in 0..self.len() {
            if self.index.bits(i)? != 1 {
                return refuse("GARC à sous-fichiers multiples non pris en charge");
            }
            let old = self.get(i);
            let new = changes.get(&i).map(Vec::as_slice).filter(|x| *x != old);
            let blob = match new {
                Some(new) => new,
                None => clip(old, 0, self.index.span(i)?.len),
            };
            let size = new.map_or(self.index.span(i)?.len, <[u8]>::len);
            let start = body.len();
            body.extend_from_slice(blob);
            body.resize(body.len().next_multiple_of(pad), 0xFF);
            let words = [start, body.len(), size].map(|v| v as u32);
            put(
                &mut head,
                self.index.entries[i] + 4,
                &crate::bytes::pack32(&words),
            )?;
            largest = largest.max(size);
            largest_pad = largest_pad.max(body.len() - start);
        }
        put32(&mut head, self.index.fimb + 8, body.len() as u32)?;
        put32(&mut head, 0x14, (self.index.data_off + body.len()) as u32)?;
        if version == 0x0600 {
            put32(&mut head, 0x18, largest_pad as u32)?;
            put32(&mut head, 0x1C, largest as u32)?;
        } else {
            put32(&mut head, 0x18, largest as u32)?;
        }
        head.extend(body);
        Ok(head)
    }
}

pub struct GarcFile {
    pub name: String,
    base: u64,
    index: Index,
}

impl GarcFile {
    pub fn open(disk: &Disk, fs: &RomFs, name: &str) -> Res<Self> {
        let base = fs.entry(name)?.at;
        let head = disk.read(base, 0x1C)?;
        if head.get(..4) != Some(b"CRAG") {
            return refuse(format!("GARC invalide ({name})"));
        }
        let head = disk.read(base, u64::from(u32_at(&head, 0x10)?))?;
        Ok(Self {
            name: name.to_string(),
            base,
            index: Index::parse(head)?,
        })
    }

    pub fn len(&self) -> usize {
        self.index.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.entries.is_empty()
    }

    pub fn span(&self, i: usize) -> Option<Span> {
        if self.index.bits(i).ok()? != 1 {
            return None;
        }
        self.index.span(i).ok()
    }

    pub fn room(&self, i: usize) -> Option<usize> {
        self.span(i).map(|s| s.end.saturating_sub(s.start))
    }

    fn at(&self, span: Span) -> u64 {
        self.base + (self.index.data_off + span.start) as u64
    }

    pub fn read(&self, disk: &Disk, i: usize) -> Res<Option<Vec<u8>>> {
        let Some(span) = self.span(i) else {
            return Ok(None);
        };
        disk.read(self.at(span), span.len as u64).map(Some)
    }

    pub fn patch(&self, disk: &mut Disk, i: usize, data: Vec<u8>) -> Res<()> {
        let Some(span) = self
            .span(i)
            .filter(|s| data.len() <= s.end.saturating_sub(s.start))
        else {
            let name = &self.name;
            return refuse(format!("Données trop grandes pour la ROM ({name} n°{i})"));
        };
        let entry = self.base + self.index.entries[i] as u64 + 12;
        disk.write(entry, (data.len() as u32).to_le_bytes().to_vec());
        disk.write(self.at(span), data);
        Ok(())
    }
}

pub type Mini = (Vec<u8>, Vec<Vec<u8>>, Vec<u8>);

pub fn mini_split(blob: &[u8]) -> Res<Mini> {
    let count = usize::from(u16_at(blob, 2)?);
    let ends = (0..=count)
        .map(|i| off_at(blob, 4 + 4 * i))
        .collect::<Res<Vec<usize>>>()?;
    let pieces = ends.windows(2).map(|w| clip(blob, w[0], w[1]).to_vec());
    Ok((
        part(blob, 0, ends[0])?.to_vec(),
        pieces.collect(),
        clip(blob, ends[count], blob.len()).to_vec(),
    ))
}

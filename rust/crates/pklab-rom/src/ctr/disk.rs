use crate::error::Res;
use std::cell::RefCell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

pub trait Source: Read + Seek {}

impl<T: Read + Seek> Source for T {}

pub struct Disk {
    source: RefCell<Box<dyn Source>>,
    len: u64,
    edits: Vec<(u64, Vec<u8>)>,
}

impl Disk {
    pub fn new(mut source: impl Source + 'static) -> Res<Self> {
        let len = source.seek(SeekFrom::End(0))?;
        Ok(Self {
            source: RefCell::new(Box::new(source)),
            len,
            edits: Vec::new(),
        })
    }

    pub fn open(path: &Path) -> Res<Self> {
        Self::new(File::open(path)?)
    }

    pub fn original(&self, at: u64, size: u64) -> Res<Vec<u8>> {
        let size = size.min(self.len.saturating_sub(at));
        let mut out = vec![0; size as usize];
        let mut source = self.source.borrow_mut();
        source.seek(SeekFrom::Start(at))?;
        source.read_exact(&mut out)?;
        Ok(out)
    }

    pub fn read(&self, at: u64, size: u64) -> Res<Vec<u8>> {
        let mut out = self.original(at, size)?;
        let end = at + out.len() as u64;
        for (start, data) in &self.edits {
            let (low, high) = (at.max(*start), end.min(start + data.len() as u64));
            if low < high {
                let from = &data[(low - start) as usize..(high - start) as usize];
                out[(low - at) as usize..(high - at) as usize].copy_from_slice(from);
            }
        }
        Ok(out)
    }

    pub fn write(&mut self, at: u64, data: Vec<u8>) {
        self.edits.push((at, data));
    }

    pub fn edits(&self) -> &[(u64, Vec<u8>)] {
        &self.edits
    }

    pub fn apply(&self, file: &mut File) -> Res<()> {
        for (at, data) in &self.edits {
            file.seek(SeekFrom::Start(*at))?;
            file.write_all(data)?;
        }
        Ok(())
    }

    pub fn same_as(&self, copy: &Self) -> Res<bool> {
        for (at, data) in &self.edits {
            let size = data.len() as u64;
            if self.read(*at, size)? != copy.read(*at, size)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

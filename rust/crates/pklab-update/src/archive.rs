use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};
use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom, Write};

const END: &[u8; 4] = b"PK\x05\x06";
const ENTRY: &[u8; 4] = b"PK\x01\x02";
const LOCAL: &[u8; 4] = b"PK\x03\x04";
const END_SIZE: usize = 22;
const ENTRY_SIZE: usize = 46;
const LOCAL_SIZE: usize = 30;
const UTF8: u16 = 0x800;
const ENCRYPTED: u16 = 1;
const DATE: u16 = 0x21;

#[derive(Clone, Debug)]
struct Entry {
    raw: Vec<u8>,
    method: u16,
    flags: u16,
    crc: u32,
    packed: u64,
    size: u64,
    at: u64,
    mode: u32,
}

pub struct Archive<R> {
    source: R,
    entries: HashMap<String, Entry>,
}

fn broken(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn short(data: &[u8], at: usize) -> io::Result<u16> {
    let bytes = data.get(at..at + 2).ok_or_else(|| broken("court"))?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn long(data: &[u8], at: usize) -> io::Result<u32> {
    Ok(u32::from(short(data, at)?) | u32::from(short(data, at + 2)?) << 16)
}

fn name(raw: &[u8], flags: u16) -> io::Result<String> {
    let text = if flags & UTF8 != 0 {
        String::from_utf8(raw.to_vec()).map_err(|_| broken("nom"))?
    } else {
        raw.iter()
            .map(|&byte| {
                if byte.is_ascii() {
                    byte as char
                } else {
                    char::REPLACEMENT_CHARACTER
                }
            })
            .collect()
    };
    let text = text.split('\0').next().unwrap_or("").to_string();
    Ok(if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text
    })
}

fn end(tail: &[u8]) -> io::Result<usize> {
    (0..=tail.len().saturating_sub(END_SIZE))
        .rev()
        .find(|&at| {
            tail[at..].starts_with(END)
                && short(tail, at + 20)
                    .is_ok_and(|comment| at + END_SIZE + usize::from(comment) <= tail.len())
        })
        .ok_or_else(|| broken("fin"))
}

impl<R: Read + Seek> Archive<R> {
    pub fn open(mut source: R) -> io::Result<Self> {
        let length = source.seek(SeekFrom::End(0))?;
        let start = length.saturating_sub((END_SIZE + usize::from(u16::MAX)) as u64);
        source.seek(SeekFrom::Start(start))?;
        let mut tail = Vec::new();
        source
            .by_ref()
            .take(length - start)
            .read_to_end(&mut tail)?;
        let at = end(&tail)?;
        let size = u64::from(long(&tail, at + 12)?);
        let offset = u64::from(long(&tail, at + 16)?);
        let directory = (start + at as u64)
            .checked_sub(size)
            .ok_or_else(|| broken("table"))?;
        let shift = directory
            .checked_sub(offset)
            .ok_or_else(|| broken("table"))?;
        source.seek(SeekFrom::Start(directory))?;
        let mut table = Vec::new();
        source.by_ref().take(size).read_to_end(&mut table)?;
        let mut entries = HashMap::new();
        let mut at = 0;
        while at < table.len() {
            if !table[at..].starts_with(ENTRY) {
                return Err(broken("entrée"));
            }
            let flags = short(&table, at + 8)?;
            let sizes = [28, 30, 32].map(|field| short(&table, at + field).map(usize::from));
            let [named, extra, comment] = sizes;
            let (named, rest) = (named?, extra? + comment?);
            let raw = table
                .get(at + ENTRY_SIZE..at + ENTRY_SIZE + named)
                .ok_or_else(|| broken("nom"))?
                .to_vec();
            let entry = Entry {
                method: short(&table, at + 10)?,
                flags,
                crc: long(&table, at + 16)?,
                packed: long(&table, at + 20)?.into(),
                size: long(&table, at + 24)?.into(),
                at: shift + u64::from(long(&table, at + 42)?),
                mode: long(&table, at + 38)? >> 16,
                raw,
            };
            entries.insert(name(&entry.raw, flags)?, entry);
            at += ENTRY_SIZE + named + rest;
        }
        Ok(Self { source, entries })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub fn has(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    pub fn size(&self, name: &str) -> Option<u64> {
        self.entries.get(name).map(|entry| entry.size)
    }

    pub fn mode(&self, name: &str) -> Option<u32> {
        self.entries.get(name).map(|entry| entry.mode)
    }

    pub fn read(&mut self, name: &str) -> io::Result<Vec<u8>> {
        let entry = self.entries.get(name).ok_or_else(|| broken("absent"))?;
        self.source.seek(SeekFrom::Start(entry.at))?;
        let mut head = [0; LOCAL_SIZE];
        self.source.read_exact(&mut head)?;
        let mut raw = vec![0; usize::from(short(&head, 26)?)];
        let extra = i64::from(short(&head, 28)?);
        self.source.read_exact(&mut raw)?;
        if !head.starts_with(LOCAL) || raw != entry.raw || entry.flags & ENCRYPTED != 0 {
            return Err(broken("en-tête"));
        }
        self.source.seek(SeekFrom::Current(extra))?;
        let packed = self.source.by_ref().take(entry.packed);
        let mut data = Vec::new();
        match entry.method {
            0 => packed.take(entry.size).read_to_end(&mut data)?,
            8 => DeflateDecoder::new(packed)
                .take(entry.size)
                .read_to_end(&mut data)?,
            _ => return Err(broken("méthode")),
        };
        let mut crc = Crc::new();
        crc.update(&data);
        if data.len() as u64 != entry.size || crc.sum() != entry.crc {
            return Err(broken("contenu"));
        }
        Ok(data)
    }
}

pub struct Writer<W> {
    out: W,
    table: Vec<u8>,
    count: u16,
    at: u32,
    packed: bool,
}

impl<W: Write> Writer<W> {
    pub fn new(out: W, packed: bool) -> Self {
        Self {
            out,
            table: Vec::new(),
            count: 0,
            at: 0,
            packed,
        }
    }

    pub fn add(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        self.add_mode(name, data, 0)
    }

    pub fn add_mode(&mut self, name: &str, data: &[u8], mode: u32) -> io::Result<()> {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        let body = if self.packed {
            encoder.write_all(data)?;
            encoder.finish()?
        } else {
            data.to_vec()
        };
        let mut crc = Crc::new();
        crc.update(data);
        let size = |value: usize| u32::try_from(value).map_err(|_| broken("trop gros"));
        let named = u16::try_from(name.len()).map_err(|_| broken("nom"))?;
        let mut common = Vec::new();
        let method = if self.packed { 8 } else { 0 };
        for value in [20, UTF8, method, 0, DATE] {
            common.extend(value.to_le_bytes());
        }
        for value in [crc.sum(), size(body.len())?, size(data.len())?] {
            common.extend(value.to_le_bytes());
        }
        common.extend(named.to_le_bytes());
        common.extend([0; 2]);
        self.table.extend(ENTRY);
        let made: u16 = if mode == 0 { 20 } else { 0x0314 };
        self.table.extend(made.to_le_bytes());
        self.table.extend(&common);
        self.table.extend([0; 6]);
        self.table.extend((mode << 16).to_le_bytes());
        self.table.extend(self.at.to_le_bytes());
        self.table.extend(name.as_bytes());
        self.out.write_all(LOCAL)?;
        self.out.write_all(&common)?;
        self.out.write_all(name.as_bytes())?;
        self.out.write_all(&body)?;
        let length = size(LOCAL_SIZE + name.len() + body.len())?;
        self.at = self
            .at
            .checked_add(length)
            .ok_or_else(|| broken("trop gros"))?;
        self.count = self
            .count
            .checked_add(1)
            .ok_or_else(|| broken("trop de fichiers"))?;
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<W> {
        let size = u32::try_from(self.table.len()).map_err(|_| broken("trop gros"))?;
        self.out.write_all(&self.table)?;
        self.out.write_all(END)?;
        self.out.write_all(&[0; 4])?;
        self.out.write_all(&self.count.to_le_bytes())?;
        self.out.write_all(&self.count.to_le_bytes())?;
        self.out.write_all(&size.to_le_bytes())?;
        self.out.write_all(&self.at.to_le_bytes())?;
        self.out.write_all(&[0; 2])?;
        Ok(self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample(packed: bool) -> Vec<u8> {
        let mut writer = Writer::new(b"MZ devant".to_vec(), packed);
        writer.add("data/é.json", &[7; 5000]).unwrap();
        writer.add("vide", b"").unwrap();
        writer.finish().unwrap()
    }

    #[test]
    fn a_zip_glued_after_an_exe_is_read_back() {
        for packed in [true, false] {
            let mut archive = Archive::open(Cursor::new(sample(packed))).unwrap();
            assert_eq!(archive.read("data/é.json").unwrap(), [7; 5000]);
            assert_eq!(archive.read("vide").unwrap(), b"");
            assert_eq!(archive.names().count(), 2);
            assert!(archive.read("absent").is_err());
        }
    }

    #[test]
    fn a_lying_size_is_refused_without_unpacking_more() {
        let mut data = sample(true);
        let table = data.windows(4).position(|part| part == ENTRY).unwrap();
        for lie in [4999u32, 5001, u32::MAX] {
            data[table + 24..table + 28].copy_from_slice(&lie.to_le_bytes());
            let mut archive = Archive::open(Cursor::new(&data)).unwrap();
            assert!(archive.read("data/é.json").is_err(), "{lie}");
        }
    }

    proptest::proptest! {
        #[test]
        fn damaged_archives_never_panic(
            at in 0usize..6000, value in 0u8..=255, cut in 0usize..6000, packed in proptest::bool::ANY,
        ) {
            let mut data = sample(packed);
            let size = data.len();
            data[at % size] = value;
            data.truncate(size - cut % 40);
            if let Ok(mut archive) = Archive::open(Cursor::new(data)) {
                let names: Vec<String> = archive.names().map(str::to_string).collect();
                for name in names {
                    let _ = archive.read(&name);
                }
            }
        }
    }
}

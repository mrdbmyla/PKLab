use crate::bytes;

pub const BASE: u32 = 0x0200_0000;
pub const SIZE: usize = 0x40_0000;

pub trait MainRam {
    fn bytes(&self) -> &[u8];
    fn write(&mut self, offset: usize, data: &[u8]);
}

impl MainRam for Vec<u8> {
    fn bytes(&self) -> &[u8] {
        self
    }

    fn write(&mut self, offset: usize, data: &[u8]) {
        for (byte, value) in self.iter_mut().skip(offset).zip(data) {
            *byte = *value;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreadable;

pub type Read<T> = Result<T, Unreadable>;

pub fn offset(address: u32) -> Read<usize> {
    let offset = address.checked_sub(BASE).ok_or(Unreadable)? as usize;
    (offset < SIZE).then_some(offset).ok_or(Unreadable)
}

pub fn in_ram(address: u32) -> bool {
    offset(address).is_ok()
}

pub fn is_pointer(address: u32) -> bool {
    in_ram(address) && address.is_multiple_of(4)
}

#[derive(Clone, Copy)]
pub struct View<'a>(&'a [u8]);

impl<'a> View<'a> {
    pub fn new(ram: &'a [u8]) -> Self {
        Self(ram.get(..SIZE).unwrap_or(ram))
    }

    pub fn len(self) -> usize {
        self.0.len()
    }

    pub fn bytes(self, address: u32, len: usize) -> Read<&'a [u8]> {
        let start = offset(address)?;
        self.0.get(start..start + len).ok_or(Unreadable)
    }

    pub fn u8(self, address: u32) -> Read<u8> {
        self.bytes(address, 1)?.first().copied().ok_or(Unreadable)
    }

    pub fn u16(self, address: u32) -> Read<u16> {
        bytes::u16_at(self.bytes(address, 2)?, 0).ok_or(Unreadable)
    }

    pub fn u32(self, address: u32) -> Read<u32> {
        bytes::u32_at(self.bytes(address, 4)?, 0).ok_or(Unreadable)
    }

    pub fn words<const N: usize>(self, address: u32) -> Read<[u32; N]> {
        let raw = self.bytes(address, 4 * N)?;
        let mut words = words(raw);
        Ok(std::array::from_fn(|_| words.next().unwrap_or_default()))
    }

    pub fn addresses_of(self, wanted: u32) -> impl Iterator<Item = u32> + 'a {
        let found = (BASE..).step_by(4).zip(words(self.0));
        found.filter_map(move |(at, word)| (word == wanted).then_some(at))
    }

    pub fn aligned(self) -> impl Iterator<Item = (u32, u32)> + 'a {
        (BASE..).step_by(4).zip(words(self.0))
    }
}

fn words(raw: &[u8]) -> impl Iterator<Item = u32> + '_ {
    raw.as_chunks()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
}

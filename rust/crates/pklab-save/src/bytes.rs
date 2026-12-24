use crate::error::{Error, Kind, Result};

pub(crate) trait View {
    fn part(&self, start: usize, end: usize) -> &[u8];
    fn byte(&self, at: usize) -> Result<u8>;
    fn le16(&self, at: usize) -> Result<u16>;
    fn le32(&self, at: usize) -> Result<u32>;
    fn be16(&self, at: usize) -> Result<u16>;
    fn peek8(&self, at: usize) -> u8;
    fn peek16(&self, at: usize) -> u16;
    fn peek32(&self, at: usize) -> u32;
    fn peek_be16(&self, at: usize) -> u16;
}

fn window<const N: usize>(buf: &[u8], at: usize) -> Result<[u8; N]> {
    at.checked_add(N)
        .and_then(|end| buf.get(at..end))
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| Error::buffer("unpack_from", at, N, buf.len()))
}

impl View for [u8] {
    fn part(&self, start: usize, end: usize) -> &[u8] {
        let end = end.min(self.len());
        self.get(start.min(end)..end).unwrap_or_default()
    }

    fn byte(&self, at: usize) -> Result<u8> {
        self.get(at)
            .copied()
            .ok_or_else(|| Error::index("bytearray index out of range"))
    }

    fn le16(&self, at: usize) -> Result<u16> {
        window(self, at).map(u16::from_le_bytes)
    }

    fn le32(&self, at: usize) -> Result<u32> {
        window(self, at).map(u32::from_le_bytes)
    }

    fn be16(&self, at: usize) -> Result<u16> {
        window(self, at).map(u16::from_be_bytes)
    }

    fn peek8(&self, at: usize) -> u8 {
        self.get(at).copied().unwrap_or_default()
    }

    fn peek16(&self, at: usize) -> u16 {
        self.le16(at).unwrap_or_default()
    }

    fn peek32(&self, at: usize) -> u32 {
        self.le32(at).unwrap_or_default()
    }

    fn peek_be16(&self, at: usize) -> u16 {
        self.be16(at).unwrap_or_default()
    }
}

pub(crate) trait Patch {
    fn set(&mut self, at: usize, value: u8) -> Result<()>;
    fn store(&mut self, at: usize, bytes: &[u8]) -> Result<()>;

    fn put16(&mut self, at: usize, value: u16) -> Result<()> {
        self.store(at, &value.to_le_bytes())
    }

    fn put32(&mut self, at: usize, value: u32) -> Result<()> {
        self.store(at, &value.to_le_bytes())
    }

    fn put_be16(&mut self, at: usize, value: u16) -> Result<()> {
        self.store(at, &value.to_be_bytes())
    }
}

impl Patch for [u8] {
    fn set(&mut self, at: usize, value: u8) -> Result<()> {
        *self
            .get_mut(at)
            .ok_or_else(|| Error::index("bytearray index out of range"))? = value;
        Ok(())
    }

    fn store(&mut self, at: usize, bytes: &[u8]) -> Result<()> {
        let len = self.len();
        at.checked_add(bytes.len())
            .and_then(|end| self.get_mut(at..end))
            .ok_or_else(|| Error::buffer("pack_into", at, bytes.len(), len))?
            .copy_from_slice(bytes);
        Ok(())
    }
}

pub(crate) fn splice(buf: &mut Vec<u8>, start: usize, end: usize, bytes: &[u8]) {
    let start = start.min(buf.len());
    let end = end.clamp(start, buf.len());
    if end - start == bytes.len() {
        if let Some(target) = buf.get_mut(start..end) {
            target.copy_from_slice(bytes);
        }
    } else {
        buf.splice(start..end, bytes.iter().copied());
    }
}

pub(crate) fn fit16(value: i64) -> Result<u16> {
    u16::try_from(value).map_err(|_| {
        Error::new(
            Kind::Struct,
            "'H' format requires 0 <= number <= 65535".to_string(),
        )
    })
}

pub(crate) fn fit8(value: i64) -> Result<u8> {
    u8::try_from(value).map_err(|_| Error::value("byte must be in range(0, 256)"))
}

pub(crate) fn byte_list(values: &[i64]) -> Result<Vec<u8>> {
    values
        .iter()
        .map(|value| {
            u8::try_from(*value).map_err(|_| Error::value("bytes must be in range(0, 256)"))
        })
        .collect()
}

pub(crate) fn four_moves(values: &[i64]) -> Result<[u16; 4]> {
    let &[a, b, c, d] = values else {
        return Err(Error::new(
            Kind::Struct,
            format!(
                "pack_into expected 4 items for packing (got {})",
                values.len()
            ),
        ));
    };
    Ok([fit16(a)?, fit16(b)?, fit16(c)?, fit16(d)?])
}

pub(crate) fn pack16(values: &[u16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

pub(crate) fn words(bytes: &[u8]) -> impl Iterator<Item = u16> + '_ {
    bytes
        .as_chunks()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
}

pub(crate) fn sum16(bytes: &[u8]) -> u16 {
    words(bytes).fold(0, u16::wrapping_add)
}

pub(crate) fn crc16_ccitt(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for byte in data {
        let mut x = (crc >> 8) ^ (*byte as u16);
        x ^= x >> 4;
        crc = (crc << 8) ^ (x << 12) ^ (x << 5) ^ x;
    }
    crc
}

pub(crate) fn bit(buf: &[u8], at: usize, number: u32) -> Result<bool> {
    let index = (number - 1) as usize;
    Ok(buf.byte(at + (index >> 3))? >> (index & 7) & 1 == 1)
}

pub(crate) fn bits(buf: &[u8], at: usize, count: u32) -> Result<std::collections::BTreeSet<u32>> {
    let mut out = std::collections::BTreeSet::new();
    for number in 1..=count {
        if bit(buf, at, number)? {
            out.insert(number);
        }
    }
    Ok(out)
}

pub(crate) fn set_bit(buf: &mut [u8], at: usize, number: u32, on: bool) -> Result<()> {
    let index = (number - 1) as usize;
    let place = at + (index >> 3);
    let mask = 1 << (index & 7);
    let old = buf.byte(place)?;
    buf.set(place, if on { old | mask } else { old & !mask })
}

pub(crate) fn iv_word(base: u32, ivs: &[i64]) -> Result<u32> {
    let mut word = base;
    for (slot, iv) in ivs.iter().enumerate() {
        let value = (iv & 31) as u64;
        let shifted = match slot {
            0..=6 => value << (5 * slot),
            _ if value == 0 => 0,
            _ => u64::MAX,
        };
        word |= u32::try_from(shifted).map_err(|_| {
            Error::new(
                Kind::Struct,
                "'I' format requires 0 <= number <= 4294967295".to_string(),
            )
        })?;
    }
    Ok(word)
}

pub(crate) fn split_ivs(word: u32) -> Vec<u8> {
    (0..6).map(|slot| (word >> (5 * slot) & 31) as u8).collect()
}

use crate::error::{Res, RomError};

pub fn part(data: &[u8], at: usize, len: usize) -> Res<&[u8]> {
    at.checked_add(len)
        .and_then(|end| data.get(at..end))
        .ok_or(RomError::Truncated)
}

pub fn part_mut(data: &mut [u8], at: usize, len: usize) -> Res<&mut [u8]> {
    at.checked_add(len)
        .and_then(|end| data.get_mut(at..end))
        .ok_or(RomError::Truncated)
}

pub fn clip(data: &[u8], start: usize, end: usize) -> &[u8] {
    let end = end.min(data.len());
    data.get(start.min(end)..end).unwrap_or(&[])
}

pub fn u8_at(data: &[u8], at: usize) -> Res<u8> {
    data.get(at).copied().ok_or(RomError::Truncated)
}

pub fn u16_at(data: &[u8], at: usize) -> Res<u16> {
    Ok(part(data, at, 2)?
        .iter()
        .rev()
        .fold(0, |v, b| v << 8 | u16::from(*b)))
}

pub fn u32_at(data: &[u8], at: usize) -> Res<u32> {
    Ok(part(data, at, 4)?
        .iter()
        .rev()
        .fold(0, |v, b| v << 8 | u32::from(*b)))
}

pub fn off_at(data: &[u8], at: usize) -> Res<usize> {
    Ok(u32_at(data, at)? as usize)
}

pub fn bits_at(data: &[u8], at: usize, len: usize) -> Res<u128> {
    Ok(part(data, at, len)?
        .iter()
        .rev()
        .fold(0, |v, b| v << 8 | u128::from(*b)))
}

pub fn words_at(data: &[u8], at: usize, count: usize) -> Res<Vec<u16>> {
    let raw = part(data, at, count.checked_mul(2).ok_or(RomError::Truncated)?)?;
    Ok(words(raw))
}

pub fn words(raw: &[u8]) -> Vec<u16> {
    raw.as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect()
}

pub fn put(data: &mut [u8], at: usize, new: &[u8]) -> Res<()> {
    part_mut(data, at, new.len())?.copy_from_slice(new);
    Ok(())
}

pub fn put8(data: &mut [u8], at: usize, value: u8) -> Res<()> {
    put(data, at, &[value])
}

pub fn put16(data: &mut [u8], at: usize, value: u16) -> Res<()> {
    put(data, at, &value.to_le_bytes())
}

pub fn put32(data: &mut [u8], at: usize, value: u32) -> Res<()> {
    put(data, at, &value.to_le_bytes())
}

pub fn put_bits(data: &mut [u8], at: usize, len: usize, value: u128) -> Res<()> {
    let raw = value.to_le_bytes();
    put(data, at, raw.get(..len).ok_or(RomError::Truncated)?)
}

pub fn put_words(data: &mut [u8], at: usize, values: &[u16]) -> Res<()> {
    put(data, at, &pack16(values))
}

pub fn pack16(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub fn pack32(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub fn fill(data: &mut [u8], start: usize, end: usize, value: u8) {
    let end = end.min(data.len());
    if let Some(zone) = data.get_mut(start.min(end)..end) {
        zone.fill(value);
    }
}

pub fn find_from(data: &[u8], pattern: &[u8], from: usize) -> Option<usize> {
    let zone = data.get(from..).filter(|_| !pattern.is_empty())?;
    memchr::memmem::find(zone, pattern).map(|at| from + at)
}

pub fn find(data: &[u8], pattern: &[u8]) -> Option<usize> {
    find_from(data, pattern, 0)
}

pub fn find_in(data: &[u8], pattern: &[u8], start: usize, end: usize) -> Option<usize> {
    find_from(clip(data, 0, end), pattern, start)
}

pub fn find_all(data: &[u8], pattern: &[u8]) -> Vec<usize> {
    if pattern.is_empty() {
        return Vec::new();
    }
    let finder = memchr::memmem::Finder::new(pattern);
    let (mut out, mut from) = (Vec::new(), 0);
    while let Some(at) = data.get(from..).and_then(|zone| finder.find(zone)) {
        out.push(from + at);
        from += at + 1;
    }
    out
}

pub fn only(data: &[u8], pattern: &[u8]) -> Option<usize> {
    let at = find(data, pattern)?;
    find_from(data, pattern, at + 1).is_none().then_some(at)
}

pub fn count(data: &[u8], pattern: &[u8]) -> usize {
    let (mut hits, mut from) = (0, 0);
    while let Some(at) = find_from(data, pattern, from) {
        hits += 1;
        from = at + pattern.len();
    }
    hits
}

pub fn diff_span(old: &[u8], new: &[u8]) -> Option<(usize, usize)> {
    let differs = |(i, (a, b)): (usize, (&u8, &u8))| (a != b).then_some(i);
    let first = old.iter().zip(new).enumerate().find_map(differs)?;
    let last = old
        .iter()
        .zip(new)
        .enumerate()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .find_map(differs)?;
    Some((first, last + 1))
}

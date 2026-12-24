use crate::bytes::{off_at, part, u16_at, words};
use crate::error::Res;

const FIRST_KEY: u16 = 0x7C89;
const KEY_STEP: u16 = 0x2983;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub chars: Vec<u16>,
    pub flags: u16,
}

fn crypt(chars: &[u16], mut key: u16) -> Vec<u16> {
    let turned = chars.iter().map(|c| {
        let out = c ^ key;
        key = key.rotate_left(3);
        out
    });
    turned.collect()
}

pub fn lines(data: &[u8]) -> Res<Vec<Line>> {
    let section = off_at(data, 0x0C)?;
    let mut key = FIRST_KEY;
    let mut out = Vec::new();
    for i in 0..usize::from(u16_at(data, 2)?) {
        let row = section + 4 + 8 * i;
        let (at, len) = (off_at(data, row)?, usize::from(u16_at(data, row + 4)?));
        let raw = part(data, section + at, 2 * len)?;
        out.push(Line {
            chars: crypt(&words(raw), key),
            flags: u16_at(data, row + 6)?,
        });
        key = key.wrapping_add(KEY_STEP);
    }
    Ok(out)
}

pub fn pack(lines: &[Line]) -> Vec<u8> {
    let (mut table, mut body) = (Vec::new(), Vec::new());
    let mut key = FIRST_KEY;
    for line in lines {
        let at = (4 + 8 * lines.len() + body.len()) as u32;
        table.extend(at.to_le_bytes());
        table.extend((line.chars.len() as u16).to_le_bytes());
        table.extend(line.flags.to_le_bytes());
        body.extend(crate::bytes::pack16(&crypt(&line.chars, key)));
        key = key.wrapping_add(KEY_STEP);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    let size = (4 + table.len() + body.len()) as u32;
    let mut out = vec![1, 0];
    out.extend((lines.len() as u16).to_le_bytes());
    out.extend(crate::bytes::pack32(&[size, 0, 0x10, size]));
    out.extend(table);
    out.extend(body);
    out
}

fn shown(chars: &[u16]) -> String {
    let mut out = String::new();
    let mut at = 0;
    while let Some(c) = chars.get(at).copied().filter(|c| *c != 0) {
        match c {
            0x10 => at += 1 + usize::from(chars.get(at + 1).copied().unwrap_or(0)),
            0xE07F | 0xE08D | 0xE08E => out.push(' '),
            _ if c < 0xE000 => out.extend(char::from_u32(u32::from(c))),
            _ => {}
        }
        at += 1;
    }
    out
}

pub fn strings(data: &[u8]) -> Res<Vec<String>> {
    Ok(lines(data)?.iter().map(|l| shown(&l.chars)).collect())
}

pub fn clean(chars: &[u16]) -> Vec<u16> {
    let end = chars.iter().rposition(|c| *c != 0).map_or(0, |i| i + 1);
    chars[..end].to_vec()
}

pub fn cleaned(data: &[u8]) -> Res<Vec<Vec<u16>>> {
    Ok(lines(data)?.iter().map(|l| clean(&l.chars)).collect())
}

pub fn seek(chars: &[u16], piece: &[u16]) -> Option<usize> {
    if piece.is_empty() {
        return None;
    }
    chars.windows(piece.len()).position(|w| w == piece)
}

pub fn swap(chars: &[u16], old: &[u16], new: &[u16]) -> Vec<u16> {
    let (mut out, mut rest) = (Vec::new(), chars);
    while let Some(at) = seek(rest, old) {
        out.extend(&rest[..at]);
        out.extend(new);
        rest = &rest[at + old.len()..];
    }
    out.extend(rest);
    out
}

pub fn is_plain(chars: &[u16]) -> bool {
    let chars = clean(chars);
    let plain = |c: &u16| (0x20..0xE000).contains(c);
    !chars.is_empty() && chars.iter().all(plain)
}

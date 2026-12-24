use crate::bytes::{off_at, pack16, u16_at, words_at};
use crate::error::{Res, RomError};
use std::collections::HashMap;

pub type Chars = Vec<u16>;

pub struct TextBank {
    pub blocks: Vec<Vec<Chars>>,
    marks: Vec<Vec<u16>>,
}

fn crypt5(chars: &mut [u16], index: usize) {
    let mut key = 0x7C89_u16.wrapping_add((index as u16).wrapping_mul(0x2983));
    for c in chars {
        *c ^= key;
        key = key.rotate_left(3);
    }
}

impl TextBank {
    pub fn parse(data: &[u8]) -> Res<Self> {
        let (count, entries) = (usize::from(u16_at(data, 0)?), usize::from(u16_at(data, 2)?));
        let (mut blocks, mut marks) = (Vec::new(), Vec::new());
        for b in 0..count {
            let block = off_at(data, 12 + 4 * b)?;
            let (mut strings, mut unknown) = (Vec::new(), Vec::new());
            for i in 0..entries {
                let head = block + 4 + 8 * i;
                let len = usize::from(u16_at(data, head + 4)?);
                let mut chars = words_at(data, block + off_at(data, head)?, len)?;
                crypt5(&mut chars, i);
                strings.push(chars);
                unknown.push(u16_at(data, head + 6)?);
            }
            blocks.push(strings);
            marks.push(unknown);
        }
        Ok(Self { blocks, marks })
    }

    pub fn first(&mut self) -> Res<&mut Vec<Chars>> {
        self.blocks.first_mut().ok_or(RomError::Truncated)
    }

    pub fn pack(&self) -> Vec<u8> {
        let entries = self.blocks.first().map_or(0, Vec::len);
        let blocks: Vec<Vec<u8>> = self
            .blocks
            .iter()
            .zip(&self.marks)
            .map(|(strings, marks)| {
                let (mut table, mut body) = (Vec::new(), Vec::new());
                for (i, (chars, mark)) in strings.iter().zip(marks).enumerate() {
                    let mut chars = chars.clone();
                    crypt5(&mut chars, i);
                    table.extend(((4 + 8 * entries + body.len()) as u32).to_le_bytes());
                    table.extend((chars.len() as u16).to_le_bytes());
                    table.extend(mark.to_le_bytes());
                    body.extend(pack16(&chars));
                }
                let size = (4 + table.len() + body.len()).next_multiple_of(4);
                let mut out = (size as u32).to_le_bytes().to_vec();
                out.extend(table);
                out.extend(body);
                out.resize(size, 0);
                out
            })
            .collect();
        let mut out = Vec::new();
        out.extend((blocks.len() as u16).to_le_bytes());
        out.extend((entries as u16).to_le_bytes());
        out.extend((blocks.first().map_or(0, Vec::len) as u32).to_le_bytes());
        out.extend([0; 4]);
        let mut at = 12 + 4 * blocks.len();
        for block in &blocks {
            out.extend((at as u32).to_le_bytes());
            at += block.len();
        }
        out.extend(blocks.concat());
        out
    }
}

fn unpack9(words: &[u16], padded: bool) -> Chars {
    let (mut bits, mut held, mut out) = (0_u32, 0, Vec::new());
    for word in words {
        if padded && *word == 0xFFFF && held < 9 {
            break;
        }
        bits |= u32::from(*word) << held;
        held += 16;
        while held >= 9 {
            let c = (bits & 0x1FF) as u16;
            bits >>= 9;
            held -= 9;
            if c == 0x1FF {
                return out;
            }
            out.push(c);
        }
    }
    out
}

pub fn decompress(chars: &[u16]) -> Chars {
    match chars.split_first() {
        Some((0xF100, rest)) => {
            let mut out = unpack9(rest, true);
            out.push(0xFFFF);
            out
        }
        _ => chars.to_vec(),
    }
}

fn text(chars: impl IntoIterator<Item = u16>) -> String {
    char::decode_utf16(chars)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

pub fn to_text(chars: &[u16]) -> String {
    text(decompress(chars).into_iter().filter(|c| *c < 0xF000))
}

pub fn names5(data: &[u8]) -> Res<Vec<String>> {
    let entries = usize::from(u16_at(data, 2)?);
    let block = off_at(data, 12)?;
    (0..entries)
        .map(|i| {
            let head = block + 4 + 8 * i;
            let len = usize::from(u16_at(data, head + 4)?);
            let mut chars = words_at(data, block + off_at(data, head)?, len)?;
            let mut key = chars.last().ok_or(RomError::Truncated)? ^ 0xFFFF;
            for c in chars.iter_mut().rev() {
                *c ^= key;
                key = key.rotate_right(3);
            }
            if chars.first() == Some(&0xF100) {
                chars = unpack9(&chars[1..], false);
            }
            let shown = chars
                .into_iter()
                .take_while(|c| *c != 0xFFFF)
                .filter(|c| *c == 0xFFFE || *c < 0xF000)
                .map(|c| if c == 0xFFFE { 0x20 } else { c });
            Ok(text(shown).trim().to_string())
        })
        .collect()
}

pub struct Messages {
    pub key: u16,
    pub lines: Vec<Chars>,
}

fn entry_key(index: usize, key: u16) -> u32 {
    let half = (765_u32.wrapping_mul(index as u32)).wrapping_mul(u32::from(key)) & 0xFFFF;
    half | half << 16
}

fn crypt4(chars: &mut [u16], index: usize) {
    let mut key = (index as u32).wrapping_mul(596_947) as u16;
    for c in chars {
        *c ^= key;
        key = key.wrapping_add(18749);
    }
}

impl Messages {
    pub fn parse(data: &[u8]) -> Res<Self> {
        let (count, key) = (usize::from(u16_at(data, 0)?), u16_at(data, 2)?);
        let lines = (1..=count)
            .map(|i| {
                let mask = entry_key(i, key);
                let at = crate::bytes::u32_at(data, 8 * i - 4)? ^ mask;
                let len = crate::bytes::u32_at(data, 8 * i)? ^ mask;
                let mut chars = words_at(data, at as usize, len as usize)?;
                crypt4(&mut chars, i);
                Ok(chars)
            })
            .collect::<Res<_>>()?;
        Ok(Self { key, lines })
    }

    pub fn pack(&self) -> Vec<u8> {
        let (mut head, mut body) = (Vec::new(), Vec::new());
        head.extend((self.lines.len() as u16).to_le_bytes());
        head.extend(self.key.to_le_bytes());
        for (i, line) in (1..).zip(&self.lines) {
            let mask = entry_key(i, self.key);
            let at = 4 + 8 * self.lines.len() + body.len();
            head.extend((at as u32 ^ mask).to_le_bytes());
            head.extend((line.len() as u32 ^ mask).to_le_bytes());
            let mut chars = line.clone();
            crypt4(&mut chars, i);
            body.extend(pack16(&chars));
        }
        head.extend(body);
        head
    }

    pub fn names(&self, charmap: &Charmap) -> Vec<String> {
        self.lines
            .iter()
            .map(|line| {
                let shown = line.iter().take_while(|c| **c != 0xFFFF);
                let text: String = shown.filter_map(|c| charmap.shown(*c)).collect();
                text.trim().to_string()
            })
            .collect()
    }
}

#[derive(Default, Clone)]
pub struct Charmap(Vec<(u16, String)>, HashMap<u16, usize>);

impl Charmap {
    pub fn parse(text: &str) -> Self {
        let mut map = Self::default();
        for line in text.lines() {
            let Some((code, shown)) = line.trim_start().split_once('=') else {
                continue;
            };
            if code.len() != 4 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            let Ok(code) = u16::from_str_radix(code, 16) else {
                continue;
            };
            match map.1.get(&code) {
                Some(at) => map.0[*at].1 = shown.to_string(),
                None => {
                    map.1.insert(code, map.0.len());
                    map.0.push((code, shown.to_string()));
                }
            }
        }
        map
    }

    pub fn get(&self, code: u16) -> Option<&str> {
        self.1.get(&code).map(|at| self.0[*at].1.as_str())
    }

    fn shown(&self, code: u16) -> Option<&str> {
        self.get(code).filter(|text| !text.starts_with('{'))
    }

    pub fn encode_last(&self, word: &str) -> Option<Chars> {
        let code = |c: char| {
            let mut buffer = [0; 4];
            let wanted: &str = c.encode_utf8(&mut buffer);
            let mut found = self.0.iter().rev().filter(|(_, text)| text == wanted);
            found.next().map(|(code, _)| *code)
        };
        word.chars().map(code).collect()
    }

    pub fn encode(&self, word: &str) -> Option<Chars> {
        word.chars()
            .map(|c| {
                let mut buffer = [0; 4];
                let wanted: &str = c.encode_utf8(&mut buffer);
                self.0
                    .iter()
                    .find(|(_, text)| text == wanted)
                    .map(|(code, _)| *code)
            })
            .collect()
    }
}

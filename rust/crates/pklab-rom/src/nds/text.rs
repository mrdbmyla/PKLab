use crate::bytes::{off_at, pack16, u16_at, words_at};
use crate::error::{Res, RomError};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::LazyLock;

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

    pub fn names(&self) -> Vec<String> {
        let charmap = Charmap::gen4();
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

const GLYPHS: &str = include_str!("../../../../../data/gen4_save_charset.json");
const COMMANDS: [u16; 5] = [0x100, 0x400, 0x600, 0x602, 0x603];
const BREAKS: [(u16, &str); 4] = [
    (0, r"\x0000"),
    (0x25BC, r"\r"),
    (0x25BD, r"\f"),
    (0xE000, r"\n"),
];

pub struct Charmap(Vec<(u16, String)>, HashMap<u16, usize>);

impl Charmap {
    pub fn gen4() -> &'static Self {
        static MAP: LazyLock<Charmap> = LazyLock::new(|| {
            let glyphs: Map<String, Value> =
                serde_json::from_str(GLYPHS).expect("table des caractères 4G");
            let glyphs = glyphs.iter().map(|(code, glyph)| {
                let code = code.parse().expect("code de caractère 4G");
                (code, glyph.as_str().expect("caractère 4G").to_string())
            });
            let breaks = BREAKS.map(|(code, text)| (code, text.to_string()));
            let rows = glyphs.filter(|(code, _)| !COMMANDS.contains(code));
            let rows: Vec<_> = rows.chain(breaks).collect();
            let places = rows.iter().enumerate().map(|(at, (code, _))| (*code, at));
            let places = places.collect();
            Charmap(rows, places)
        });
        &MAP
    }

    fn shown(&self, code: u16) -> Option<&str> {
        self.1.get(&code).map(|at| self.0[*at].1.as_str())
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

#[cfg(test)]
mod tests {
    use super::Charmap;
    use sha2::{Digest, Sha256};

    #[test]
    fn the_4g_characters_are_those_of_the_game() {
        let map = Charmap::gen4();
        let mut rows = map.0.clone();
        rows.sort();
        let mut sum = Sha256::new();
        for (code, text) in &rows {
            sum.update(format!("{code:04X}={text}\n"));
        }
        let sum = format!("{:x}", sum.finalize());
        let whole = "9cfd6f27d7630d079e08d132a9c3759ae71537366eba28b5f86b34a581a361a6";
        assert_eq!((rows.len(), map.1.len(), sum.as_str()), (2871, 2871, whole));
        assert_eq!(map.shown(0x100), None);
        let word = |codes: Vec<u16>| {
            codes
                .iter()
                .filter_map(|c| map.shown(*c))
                .collect::<String>()
        };
        assert_eq!(word(map.encode("FEUÉ").unwrap()), "FEUÉ");
        assert_eq!(word(map.encode_last("PIKACHU").unwrap()), "PIKACHU");
    }
}

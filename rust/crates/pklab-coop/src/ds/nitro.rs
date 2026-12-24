use pklab_rom::bytes::clip;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub type Color = [i32; 3];

pub fn color(value: u32) -> Color {
    [0, 5, 10].map(|shift| ((value >> shift & 31) * 255 / 31) as i32)
}

fn u16_at(raw: &[u8], at: usize) -> Option<u16> {
    pklab_rom::bytes::u16_at(raw, at).ok()
}

fn u32_at(raw: &[u8], at: usize) -> Option<u32> {
    pklab_rom::bytes::u32_at(raw, at).ok()
}

fn byte(raw: &[u8], at: usize) -> Option<usize> {
    raw.get(at).map(|byte| usize::from(*byte))
}

fn half(raw: &[u8], at: usize) -> Option<usize> {
    u16_at(raw, at).map(usize::from)
}

fn word(raw: &[u8], at: usize) -> Option<usize> {
    u32_at(raw, at).map(|word| word as usize)
}

pub fn latin(raw: &[u8]) -> String {
    let name = raw.split(|byte| *byte == 0).next().unwrap_or_default();
    name.iter().map(|byte| char::from(*byte)).collect()
}

fn dictionary(data: &[u8], at: usize) -> Option<Vec<(String, &[u8])>> {
    let count = byte(data, at + 1)?;
    let start = at + half(data, at + 6)?;
    let size = half(data, start)?;
    half(data, start + 2)?;
    let names = start + 4 + size * count;
    let entry = |i: usize| {
        let from = start + 4 + size * i;
        let name = latin(clip(data, names + 16 * i, names + 16 * i + 16));
        (name, clip(data, from, from + size))
    };
    Some((0..count).map(entry).collect())
}

fn block(data: &[u8], magic: &[u8; 4]) -> Option<usize> {
    let count = half(data, 0xE)?;
    let places: Option<Vec<usize>> = (0..count).map(|i| word(data, 0x10 + 4 * i)).collect();
    let is_block = |at: &usize| clip(data, *at, at + 4) == magic;
    places?.into_iter().rfind(is_block)
}

pub struct Material {
    pub ambient: u32,
    pub wrapping: u32,
    pub texture: String,
    pub palette: String,
}

pub struct Model {
    pub name: String,
    pub scale: f64,
    pub materials: Vec<Material>,
    shapes: Vec<Vec<u8>>,
    draws: Vec<(Option<usize>, usize)>,
}

const MATERIAL_SIZE: usize = 36;
const INFO_SIZE: usize = 0x28;

impl Model {
    pub fn read(data: &[u8]) -> Option<Self> {
        let models = block(data, b"MDL0")?;
        let (name, entry) = dictionary(data, models + 8)?.into_iter().next()?;
        let base = models + word(entry, 0)?;
        let part = |i: usize| Some(base + word(data, base + 4 * i)?);
        let (code, looks, shapes) = (part(1)?, part(2)?, part(3)?);
        part(4)?;
        let info = data.get(base + 20..base + 20 + INFO_SIZE)?;
        let scale = f64::from(u32_at(info, 8)? as i32) / 4096.0;
        let mut materials = vec![];
        for (_, entry) in dictionary(data, looks + 4)? {
            let at = looks + word(entry, 0)?;
            let raw = data.get(at..at + MATERIAL_SIZE)?;
            materials.push(Material {
                ambient: u32_at(raw, 4)?,
                wrapping: u32_at(raw, 20)?,
                texture: String::new(),
                palette: String::new(),
            });
        }
        for palettes in [false, true] {
            let at = looks + half(data, looks + 2 * usize::from(palettes))?;
            for (name, entry) in dictionary(data, at)? {
                let (list, count) = (half(entry, 0)?, byte(entry, 2)?);
                byte(entry, 3)?;
                for k in 0..count {
                    let material = materials.get_mut(byte(data, looks + list + k)?)?;
                    if palettes {
                        material.palette.clone_from(&name);
                    } else {
                        material.texture.clone_from(&name);
                    }
                }
            }
        }
        let mut lists = vec![];
        for (_, entry) in dictionary(data, shapes)? {
            let at = shapes + word(entry, 0)?;
            let start = at + word(data, at + 8)?;
            lists.push(clip(data, start, start + word(data, at + 12)?).to_vec());
        }
        Some(Self {
            name,
            scale,
            materials,
            shapes: lists,
            draws: draws(clip(data, code, looks))?,
        })
    }

    pub fn parts(&self) -> impl Iterator<Item = Option<(&Material, &[u8])>> {
        self.draws.iter().map(|(material, shape)| {
            let material = self.materials.get((*material)?)?;
            Some((material, self.shapes.get(*shape)?.as_slice()))
        })
    }
}

fn draws(code: &[u8]) -> Option<Vec<(Option<usize>, usize)>> {
    let (mut i, mut material, mut out) = (0, None, vec![]);
    while let Some(op) = code.get(i) {
        i += match op & 0x1F {
            0x00 | 0x0B => 1,
            0x01 => break,
            0x02 | 0x0C | 0x0D => 3,
            0x03 => 2,
            0x04 => {
                material = Some(byte(code, i + 1)?);
                2
            }
            0x05 => {
                out.push((material, byte(code, i + 1)?));
                2
            }
            0x06 => match op & 0x60 {
                0x00 => 4,
                0x60 => 6,
                _ => 5,
            },
            0x07 | 0x08 => 2 + usize::from(op & 0x20 != 0) + usize::from(op & 0x40 != 0),
            0x09 => 3 + 3 * byte(code, i + 2)?,
            0x0A => 9,
            _ => return None,
        };
    }
    Some(out)
}

#[derive(Clone, Copy)]
pub struct Vertex {
    pub at: [f64; 3],
    pub texel: [f64; 2],
    pub color: Option<Color>,
}

pub type Triangle = [Vertex; 3];

fn parameters(command: u8) -> Option<usize> {
    Some(match command {
        0x00 | 0x11 | 0x15 | 0x41 => 0,
        0x10 | 0x12..=0x14 | 0x20..=0x22 | 0x24..=0x2B | 0x30..=0x33 => 1,
        0x40 | 0x50 | 0x60 | 0x72 => 1,
        0x23 | 0x71 => 2,
        0x1B | 0x1C | 0x70 => 3,
        0x1A => 9,
        0x17 | 0x19 => 12,
        0x16 | 0x18 => 16,
        0x34 => 32,
        _ => return None,
    })
}

fn halves(word: u32) -> [i64; 2] {
    [i64::from(word as i16), i64::from((word >> 16) as i16)]
}

fn tens(word: u32) -> [i64; 3] {
    [0, 10, 20].map(|shift| i64::from((word >> shift << 22) as i32 >> 22))
}

#[derive(Default)]
struct Pen {
    at: [i64; 3],
    texel: [f64; 2],
    color: Option<Color>,
    kind: Option<u32>,
    held: Vec<Vertex>,
    out: Vec<Triangle>,
}

impl Pen {
    fn put(&mut self, at: [i64; 3]) {
        self.at = at;
        self.held.push(Vertex {
            at: at.map(|value| value as f64 / 4096.0),
            texel: self.texel,
            color: self.color,
        });
        let count = self.held.len();
        match (self.kind, self.held.as_slice()) {
            (Some(0), [a, b, c]) => {
                self.out.push([*a, *b, *c]);
                self.held.clear();
            }
            (Some(1), [a, b, c, d]) => {
                self.out.extend([[*a, *b, *c], [*a, *c, *d]]);
                self.held.clear();
            }
            (Some(2), [.., a, b, c]) => {
                let turned = [*b, *a, *c];
                self.out
                    .push(if count % 2 == 1 { [*a, *b, *c] } else { turned });
            }
            (Some(3), [.., a, b, c, d]) if count.is_multiple_of(2) => {
                self.out.extend([[*a, *b, *d], [*a, *d, *c]]);
            }
            _ => {}
        }
    }
}

pub fn triangles(list: &[u8]) -> Option<Vec<Triangle>> {
    let words: Vec<u32> = list
        .as_chunks()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
        .collect();
    let mut pen = Pen::default();
    let mut i = 0;
    while let Some(packed) = words.get(i) {
        i += 1;
        for command in packed.to_le_bytes() {
            let count = parameters(command)?;
            let given = |k: usize| words.get(i + k).copied().filter(|_| k < count);
            let [x, y, z] = pen.at;
            match command {
                0x40 => {
                    pen.kind = Some(given(0)? & 3);
                    pen.held.clear();
                }
                0x41 => pen.held.clear(),
                0x20 => pen.color = Some(color(given(0)?)),
                0x22 => pen.texel = halves(given(0)?).map(|value| value as f64 / 16.0),
                0x23 => {
                    let [x, y] = halves(given(0)?);
                    let [z, _] = halves(given(1)?);
                    pen.put([x, y, z]);
                }
                0x24 => pen.put(tens(given(0)?).map(|value| value << 6)),
                0x25 => {
                    let [x, y] = halves(given(0)?);
                    pen.put([x, y, z]);
                }
                0x26 => {
                    let [x, z] = halves(given(0)?);
                    pen.put([x, y, z]);
                }
                0x27 => {
                    let [y, z] = halves(given(0)?);
                    pen.put([x, y, z]);
                }
                0x28 => {
                    let [dx, dy, dz] = tens(given(0)?);
                    pen.put([x + dx, y + dy, z + dz]);
                }
                _ => {}
            }
            i += count;
        }
    }
    Some(pen.out)
}

pub struct Texture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
}

struct Sheet {
    at: usize,
    width: usize,
    height: usize,
    format: usize,
    clear: bool,
}

type Decoded = HashMap<(String, String), Rc<Texture>>;

pub struct Textures<'a> {
    data: &'a [u8],
    images: usize,
    blocks: usize,
    indices: usize,
    colors: usize,
    sheets: HashMap<String, Sheet>,
    palettes: HashMap<String, usize>,
    first_palette: Option<String>,
    decoded: RefCell<Decoded>,
}

const HEADER_SIZE: usize = 60;

fn opaque(color: Color, alpha: u8) -> [u8; 4] {
    let [r, g, b] = color.map(|value| value as u8);
    [r, g, b, alpha]
}

impl<'a> Textures<'a> {
    pub fn read(data: &'a [u8]) -> Option<Self> {
        let at = block(data, b"TEX0")?;
        data.get(at..at + HEADER_SIZE)?;
        let mut sheets = HashMap::new();
        for (name, entry) in dictionary(data, at + half(data, at + 14)?)? {
            let packed = word(entry, 0)?;
            word(entry, 4)?;
            let sheet = Sheet {
                at: (packed & 0xFFFF) << 3,
                width: 8 << (packed >> 20 & 7),
                height: 8 << (packed >> 23 & 7),
                format: packed >> 26 & 7,
                clear: packed >> 29 & 1 == 1,
            };
            sheets.insert(name, sheet);
        }
        let mut palettes = HashMap::new();
        let mut first_palette = None;
        for (name, entry) in dictionary(data, at + word(data, at + 52)?)? {
            half(entry, 2)?;
            first_palette.get_or_insert_with(|| name.clone());
            palettes.insert(name, half(entry, 0)? << 3);
        }
        Some(Self {
            data,
            images: at + word(data, at + 20)?,
            blocks: at + word(data, at + 36)?,
            indices: at + word(data, at + 40)?,
            colors: at + word(data, at + 56)?,
            sheets,
            palettes,
            first_palette,
            decoded: RefCell::default(),
        })
    }

    pub fn first_palette(&self) -> Option<&str> {
        self.first_palette.as_deref()
    }

    pub fn frames(&self, name: &str) -> usize {
        let stem = |known: &&String| {
            known
                .rsplit_once('.')
                .map_or(known.as_str(), |(stem, _)| stem)
                == name
        };
        self.sheets.keys().filter(stem).count()
    }

    pub fn has(&self, name: &str) -> bool {
        self.sheets.contains_key(name)
    }

    fn color(&self, palette: usize, index: usize) -> Option<Color> {
        let value = u16_at(self.data, self.colors + palette + 2 * index)?;
        Some(color(value.into()))
    }

    pub fn decode(&self, name: &str, palette: &str) -> Option<Rc<Texture>> {
        let key = (name.to_string(), palette.to_string());
        if let Some(known) = self.decoded.borrow().get(&key) {
            return Some(Rc::clone(known));
        }
        let sheet = self.sheets.get(name)?;
        let palette = self.palettes.get(palette).copied().unwrap_or(0);
        let pixels = match sheet.format {
            7 => self.direct(sheet)?,
            5 => self.compressed(sheet, palette)?,
            _ => self.indexed(sheet, palette)?,
        };
        let texture = Rc::new(Texture {
            width: sheet.width,
            height: sheet.height,
            pixels,
        });
        self.decoded.borrow_mut().insert(key, Rc::clone(&texture));
        Some(texture)
    }

    fn direct(&self, sheet: &Sheet) -> Option<Vec<[u8; 4]>> {
        let start = self.images + sheet.at;
        let raw = self
            .data
            .get(start..start + 2 * sheet.width * sheet.height)?;
        let pixels = raw.as_chunks().0.iter().map(|raw| {
            let value = u16::from_le_bytes(*raw);
            let alpha = if value & 0x8000 == 0 { 0 } else { 255 };
            opaque(color(value.into()), alpha)
        });
        Some(pixels.collect())
    }

    fn compressed(&self, sheet: &Sheet, palette: usize) -> Option<Vec<[u8; 4]>> {
        let columns = sheet.width / 4;
        let mut out = vec![[0; 4]; sheet.width * sheet.height];
        for i in 0..columns * (sheet.height / 4) {
            let bits = u32_at(self.data, self.blocks + sheet.at + 4 * i)?;
            let info = half(self.data, self.indices + sheet.at / 2 + 2 * i)?;
            let from = palette + (info & 0x3FFF) * 4;
            let (first, second) = (self.color(from, 0)?, self.color(from, 1)?);
            let mix = |a: i32, b: i32, by: i32| -> Color {
                let [r, g, b2] = first;
                let [r2, g2, b3] = second;
                [(r, r2), (g, g2), (b2, b3)].map(|(x, y)| (a * x + b * y) / by)
            };
            let (third, fourth) = match info >> 14 {
                0 => (self.color(from, 2)?, None),
                1 => (mix(1, 1, 2), None),
                2 => (self.color(from, 2)?, Some(self.color(from, 3)?)),
                _ => (mix(5, 3, 8), Some(mix(3, 5, 8))),
            };
            let colors = [
                opaque(first, 255),
                opaque(second, 255),
                opaque(third, 255),
                fourth.map_or([0; 4], |color| opaque(color, 255)),
            ];
            let (top, left) = (i / columns * 4, i % columns * 4);
            for k in 0..16 {
                let at = (top + k / 4) * sheet.width + left + k % 4;
                let index = (bits >> (2 * k) & 3) as usize;
                if let (Some(pixel), Some(color)) = (out.get_mut(at), colors.get(index)) {
                    *pixel = *color;
                }
            }
        }
        Some(out)
    }

    fn indexed(&self, sheet: &Sheet, palette: usize) -> Option<Vec<[u8; 4]>> {
        let (bits, count) = match sheet.format {
            1 => (8, 32),
            2 => (2, 4),
            3 => (4, 16),
            4 => (8, 256),
            6 => (8, 8),
            _ => return None,
        };
        let start = self.images + sheet.at;
        let raw = self
            .data
            .get(start..start + sheet.width * sheet.height * bits / 8)?;
        let whole = self.colors + palette + 2 * count <= self.data.len();
        let colors: Vec<Color> = (0..count)
            .map(|i| self.color(palette, i).filter(|_| whole).unwrap_or_default())
            .collect();
        let pixel = |index: u8, alpha: u8| {
            let color = colors.get(usize::from(index)).copied();
            opaque(color.unwrap_or_default(), alpha)
        };
        let plain = |index: u8| {
            let hidden = sheet.clear && index == 0;
            pixel(index, if hidden { 0 } else { 255 })
        };
        let bytes = raw.iter().copied();
        Some(match sheet.format {
            1 => bytes
                .map(|byte| pixel(byte & 31, (u16::from(byte >> 5) * 255 / 7) as u8))
                .collect(),
            6 => bytes
                .map(|byte| pixel(byte & 7, (u16::from(byte >> 3) * 255 / 31) as u8))
                .collect(),
            2 => bytes
                .flat_map(|byte| [0, 2, 4, 6].map(|shift| plain(byte >> shift & 3)))
                .collect(),
            3 => bytes
                .flat_map(|byte| [plain(byte & 15), plain(byte >> 4)])
                .collect(),
            _ => bytes.map(plain).collect(),
        })
    }
}

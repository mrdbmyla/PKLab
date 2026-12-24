use crate::bytes::{clip, find, find_from, off_at, part, u16_at, u32_at};
use crate::error::{Res, RomError};
use indexmap::IndexMap;
use std::io::Write;

const SIDE_LIMIT: usize = 0x2000;
const ETC_MOD: [[i32; 4]; 8] = [
    [2, 8, -2, -8],
    [5, 17, -5, -17],
    [9, 29, -9, -29],
    [13, 42, -13, -42],
    [18, 60, -18, -60],
    [24, 80, -24, -80],
    [33, 106, -33, -106],
    [47, 183, -47, -183],
];

pub type Pack = IndexMap<String, Vec<u8>>;
type Rgba = [u8; 4];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

fn wide_name(data: &[u8], at: usize) -> Res<String> {
    let mut units = Vec::new();
    for i in 0.. {
        match u16_at(data, at + 2 * i)? {
            0 => break,
            unit => units.push(unit),
        }
    }
    String::from_utf16(&units).map_err(|_| RomError::Truncated)
}

pub fn darc(data: &[u8]) -> Res<Pack> {
    let data = &data[find(data, b"darc").ok_or(RomError::Truncated)?..];
    let table = off_at(data, 0x10)?;
    let count = off_at(data, table + 8)?;
    let names = table + 12 * count;
    let (mut out, mut path) = (Pack::new(), Vec::<(usize, String)>::new());
    for i in 0..count {
        let at = table + 12 * i;
        let (name, start, size) = (
            u32_at(data, at)?,
            off_at(data, at + 4)?,
            off_at(data, at + 8)?,
        );
        let folder = name >> 24 != 0;
        let name = wide_name(data, names + (name & 0xFF_FFFF) as usize)?;
        while path.last().is_some_and(|(end, _)| i >= *end) {
            path.pop();
        }
        if !folder {
            let parts = path.iter().map(|(_, p)| p.as_str()).chain([name.as_str()]);
            let parts: Vec<&str> = parts.filter(|p| !matches!(*p, "" | ".")).collect();
            out.insert(parts.join("/"), clip(data, start, start + size).to_vec());
        } else if i > 0 {
            path.push((size, name));
        }
    }
    Ok(out)
}

pub fn sarc(data: &[u8]) -> Res<Pack> {
    let data = &data[find(data, b"SARC").ok_or(RomError::Truncated)?..];
    let head = usize::from(u16_at(data, 4)?);
    let content = off_at(data, 0xC)?;
    let table = head + usize::from(u16_at(data, head + 4)?);
    let count = usize::from(u16_at(data, head + 6)?);
    let rest = table + 16 * count;
    let names = rest + usize::from(u16_at(data, rest + 4)?);
    let mut out = Pack::new();
    for at in (0..count).map(|i| table + 16 * i) {
        let kind = u32_at(data, at + 4)?;
        let (start, end) = (off_at(data, at + 8)?, off_at(data, at + 12)?);
        if kind & 0x0100_0000 != 0 {
            let from = names + 4 * (kind & 0xFFFF) as usize;
            let to = find_from(data, &[0], from).ok_or(RomError::Truncated)?;
            let name = String::from_utf8_lossy(clip(data, from, to)).into_owned();
            out.insert(name, clip(data, content + start, content + end).to_vec());
        }
    }
    Ok(out)
}

fn etc1(v: u64) -> [Rgba; 16] {
    let bits = |at: u32, mask: u64| (v >> at & mask) as i32;
    let wide = |x: i32| x << 3 | x >> 2;
    let (first, second) = if bits(33, 1) != 0 {
        let base = [bits(59, 31), bits(51, 31), bits(43, 31)];
        let step = [bits(56, 7), bits(48, 7), bits(40, 7)].map(|x| x - (x & 4) * 2);
        let other: [i32; 3] = std::array::from_fn(|i| wide((base[i] + step[i]) & 31));
        (base.map(wide), other)
    } else {
        let read = |at: [u32; 3]| at.map(|at| bits(at, 15) * 17);
        (read([60, 52, 44]), read([56, 48, 40]))
    };
    let flip = bits(32, 1) != 0;
    let tables = [ETC_MOD[bits(37, 7) as usize], ETC_MOD[bits(34, 7) as usize]];
    let mut out = [[0; 4]; 16];
    for x in 0..4 {
        for y in 0..4 {
            let i = (4 * x + y) as u32;
            let level = (bits(i + 16, 1) * 2 + bits(i, 1)) as usize;
            let late = if flip { y >= 2 } else { x >= 2 };
            let base = if late { second } else { first };
            let step = tables[usize::from(late)][level];
            let [r, g, b] = base.map(|c| (c + step).clamp(0, 255) as u8);
            out[4 * y + x] = [r, g, b, 0];
        }
    }
    out
}

fn morton(i: usize) -> (usize, usize) {
    (
        i & 1 | i >> 1 & 2 | i >> 2 & 4,
        i >> 1 & 1 | i >> 2 & 2 | i >> 3 & 4,
    )
}

fn pixel(format: u8, c: &[u8]) -> Rgba {
    let half = |i: usize| c[i] >> 4;
    let low = |i: usize| c[i] & 15;
    let v = if c.len() == 2 {
        u32::from(u16::from_le_bytes([c[0], c[1]]))
    } else {
        0
    };
    let five = |at: u32| ((v >> at & 31) * 255 / 31) as u8;
    match format {
        9 => [c[3], c[2], c[1], c[0]],
        6 => [c[2], c[1], c[0], 255],
        5 => [five(11), ((v >> 5 & 63) * 255 / 63) as u8, five(0), 255],
        7 => [five(11), five(6), five(1), 255 * (v & 1) as u8],
        8 => [half(1) * 17, low(1) * 17, half(0) * 17, low(0) * 17],
        3 => [c[1], c[1], c[1], c[0]],
        2 => [half(0) * 17, half(0) * 17, half(0) * 17, low(0) * 17],
        1 => [255, 255, 255, c[0]],
        _ => [c[0], c[0], c[0], 255],
    }
}

struct Canvas {
    width: usize,
    data: Vec<u8>,
}

impl Canvas {
    fn dot(&mut self, x: usize, y: usize, color: Rgba) {
        let at = 4 * (y * self.width + x);
        self.data[at..at + 4].copy_from_slice(&color);
    }

    fn compressed(&mut self, raw: &[u8], tx: usize, ty: usize, alpha: bool) -> Res<()> {
        let size = if alpha { 16 } else { 8 };
        for (k, block) in part(raw, 0, 4 * size)?.chunks_exact(size).enumerate() {
            let word = |at: usize| -> Res<u64> {
                Ok(u64::from(u32_at(block, at)?) | u64::from(u32_at(block, at + 4)?) << 32)
            };
            let shade = if alpha { word(0)? } else { u64::MAX };
            let colors = etc1(word(size - 8)?);
            for (i, [r, g, b, _]) in colors.into_iter().enumerate() {
                let (x, y) = (i % 4, i / 4);
                let a = (shade >> (4 * (4 * x + y)) & 15) as u8 * 17;
                self.dot(tx + 4 * (k & 1) + x, ty + 4 * (k >> 1) + y, [r, g, b, a]);
            }
        }
        Ok(())
    }
}

fn texture(raw: &[u8], width: usize, height: usize, format: u8) -> Res<Image> {
    if width > SIDE_LIMIT || height > SIDE_LIMIT {
        return Err(RomError::Truncated);
    }
    let whole = |side: usize| side.max(8).next_power_of_two();
    let (across, down) = (whole(width), whole(height));
    let tile = match format {
        10 => 32,
        11 => 64,
        0..=2 => 64,
        3 | 5 | 7 | 8 => 128,
        6 => 192,
        9 => 256,
        _ => return Err(RomError::Missing(format.to_string())),
    };
    let mut canvas = Canvas {
        width: across,
        data: vec![0; 4 * across * down],
    };
    let places = (0..down).step_by(8);
    let places = places.flat_map(|ty| (0..across).step_by(8).map(move |tx| (tx, ty)));
    for (k, (tx, ty)) in places.enumerate() {
        let raw = part(raw, k * tile, tile)?;
        if matches!(format, 10 | 11) {
            canvas.compressed(raw, tx, ty, format == 11)?;
            continue;
        }
        for (i, c) in raw.chunks_exact(tile / 64).enumerate() {
            let (x, y) = morton(i);
            canvas.dot(tx + x, ty + y, pixel(format, c));
        }
    }
    let rows = canvas.data.chunks_exact(4 * across).take(height);
    Ok(Image {
        width,
        height,
        rgba: rows.flat_map(|row| &row[..4 * width]).copied().collect(),
    })
}

fn footer(data: &[u8], mark: &[u8]) -> Res<(usize, usize)> {
    let at = memchr::memmem::rfind(data, mark).ok_or(RomError::Truncated)?;
    let info = find_from(data, b"imag", at).ok_or(RomError::Truncated)?;
    Ok((at, info + 8))
}

pub fn bclim(data: &[u8]) -> Res<Image> {
    let (end, info) = footer(data, b"CLIM")?;
    let side = |at: usize| u16_at(data, info + at).map(usize::from);
    let format = u32_at(data, info + 4)?;
    let format = u8::try_from(format).map_err(|_| RomError::Missing(format.to_string()))?;
    texture(&data[..end], side(0)?, side(2)?, format)
}

pub fn bflim(data: &[u8]) -> Res<Image> {
    let (end, info) = footer(data, b"FLIM")?;
    let side = |at: usize| u16_at(data, info + at).map(usize::from);
    let (width, height) = (side(0)?, side(2)?);
    let [format, turned] = u16_at(data, info + 6)?.to_le_bytes();
    if turned != 8 {
        return texture(&data[..end], width, height, format);
    }
    let image = texture(&data[..end], height, width, format)?;
    let mut lines = Vec::with_capacity(image.rgba.len() + width);
    for line in image.rgba.chunks(4 * height.max(1)) {
        lines.push(0);
        lines.extend(line);
    }
    let mut rgba = vec![0; 4 * width * height];
    for (i, dot) in rgba.chunks_mut(4).enumerate() {
        let (x, y) = (i % height, i / height);
        let from = clip(&lines, x * (4 * height + 1) + 1 + 4 * y, lines.len());
        for (new, old) in dot.iter_mut().zip(from) {
            *new = *old;
        }
    }
    Ok(Image {
        width: height,
        height: width,
        rgba,
    })
}

pub fn png(image: &Image) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    let failed = |e: png::EncodingError| RomError::Io(e.into());
    let mut encoder = png::Encoder::new(&mut out, image.width as u32, image.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_filter(png::FilterType::NoFilter);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(&image.rgba).map_err(failed)?;
    writer.finish().map_err(failed)?;
    out.flush()?;
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pane {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn layout_panes(data: &[u8]) -> Res<IndexMap<String, Pane>> {
    let mut at = usize::from(u16_at(data, 6)?);
    let mut out = IndexMap::<String, Pane>::new();
    let (mut stack, mut last) = (Vec::<Option<String>>::new(), None::<String>);
    for _ in 0..u32_at(data, 0x10)? {
        if at + 8 > data.len() {
            break;
        }
        let (kind, size) = (part(data, at, 4)?, off_at(data, at + 4)?);
        match kind {
            b"pas1" => stack.push(last.clone()),
            b"pae1" => {
                stack.pop();
            }
            b"pan1" | b"pic1" | b"txt1" | b"wnd1" | b"bnd1" | b"prt1" => {
                let raw = clip(data, at + 0xC, at + 0x1C).split(|b| *b == 0);
                let name = raw
                    .take(1)
                    .flatten()
                    .map(|b| char::from(*b))
                    .collect::<String>();
                let real = |k: usize| u32_at(data, at + k).map(|v| f64::from(f32::from_bits(v)));
                let parent = stack.last().and_then(Option::as_ref);
                let parent = parent.filter(|p| !p.is_empty()).and_then(|p| out.get(p));
                let (left, top) = parent.map_or((0.0, 0.0), |p| (p.x, p.y));
                let pane = Pane {
                    x: left + real(0x24)?,
                    y: top + real(0x28)?,
                    width: real(0x44)?,
                    height: real(0x48)?,
                };
                out.insert(name.clone(), pane);
                last = Some(name);
            }
            _ => {}
        }
        if size == 0 {
            break;
        }
        at = at.checked_add(size).ok_or(RomError::Truncated)?;
    }
    Ok(out)
}

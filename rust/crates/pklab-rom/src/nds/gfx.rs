use crate::bytes::{off_at, part, put, u16_at, u32_at, words};
use crate::error::{refuse, Res, RomError};

pub type Tile = [u8; 64];

const OAM_SIZES: [[(usize, usize); 4]; 3] = [
    [(8, 8), (16, 16), (32, 32), (64, 64)],
    [(16, 8), (32, 8), (32, 16), (64, 32)],
    [(8, 16), (8, 32), (16, 32), (32, 64)],
];

#[derive(Clone, Copy)]
pub struct Oam {
    x: i32,
    y: i32,
    width: usize,
    height: usize,
    tile: usize,
}

fn chunk(data: &[u8], magic: &[u8; 4]) -> Res<usize> {
    let mut at = 0x10;
    while at + 8 <= data.len() {
        if part(data, at, 4)? == magic {
            return Ok(at);
        }
        let size = off_at(data, at + 4)?;
        if size == 0 {
            break;
        }
        at += size;
    }
    refuse(format!(
        "chunk introuvable : {}",
        String::from_utf8_lossy(magic)
    ))
}

pub fn palette(data: &[u8], count: usize) -> Res<Vec<u16>> {
    let at = chunk(data, b"TTLP")?;
    let size = off_at(data, at + 16)?.min(count * 2);
    Ok(words(crate::bytes::clip(data, at + 0x18, at + 0x18 + size)))
}

pub fn set_palette(data: &mut [u8], colors: &[u16]) -> Res<()> {
    let at = chunk(data, b"TTLP")?;
    crate::bytes::put_words(data, at + 0x18, colors)
}

pub fn tiles4(data: &[u8]) -> Res<Vec<Tile>> {
    let at = chunk(data, b"RAHC")?;
    if u32_at(data, at + 12)? != 3 {
        return refuse("seulement 4 bpp");
    }
    let raw = part(data, at + 0x20, off_at(data, at + 0x18)?)?;
    Ok(raw
        .as_chunks::<32>()
        .0
        .iter()
        .map(|bytes| std::array::from_fn(|i| bytes[i / 2] >> (4 * (i % 2)) & 15))
        .collect())
}

pub fn set_tiles4(data: &mut [u8], tiles: &[Tile]) -> Res<()> {
    let at = chunk(data, b"RAHC")?;
    let raw: Vec<u8> = tiles
        .iter()
        .flat_map(|tile| tile.as_chunks::<2>().0.iter().map(|p| p[0] | p[1] << 4))
        .collect();
    if raw.len() != off_at(data, at + 0x18)? {
        return refuse("taille d'image différente");
    }
    put(data, at + 0x20, &raw)
}

pub fn first_cell(data: &[u8]) -> Res<Vec<Oam>> {
    let at = chunk(data, b"KBEC")?;
    let count = usize::from(u16_at(data, at + 8)?);
    let entry = if u16_at(data, at + 10)? & 1 != 0 {
        16
    } else {
        8
    };
    let base = at + 8 + off_at(data, at + 12)?;
    let oams = usize::from(u16_at(data, base)?);
    let list = base + entry * count + off_at(data, base + 4)?;
    let signed = |value: u16, limit: u16| {
        let wrap = if value >= limit {
            2 * i32::from(limit)
        } else {
            0
        };
        i32::from(value) - wrap
    };
    (0..oams)
        .map(|j| {
            let [a0, a1, a2] = [0, 2, 4].map(|k| u16_at(data, list + 6 * j + k));
            let (a0, a1, a2) = (a0?, a1?, a2?);
            let shape = OAM_SIZES
                .get(usize::from(a0 >> 14))
                .ok_or(RomError::Truncated)?;
            let (width, height) = shape[usize::from(a1 >> 14)];
            Ok(Oam {
                x: signed(a1 & 0x1FF, 256),
                y: signed(a0 & 0xFF, 128),
                width,
                height,
                tile: usize::from(a2 & 0x3FF),
            })
        })
        .collect()
}

pub fn paint_cell(tiles: &mut [Tile], oams: &[Oam], image: &[u8], side: usize) -> Res<()> {
    let half = (side / 2) as i32;
    for oam in oams {
        let left = usize::try_from(oam.x + half).map_err(|_| RomError::Truncated)?;
        let top = usize::try_from(oam.y + half).map_err(|_| RomError::Truncated)?;
        let cells = (0..oam.height / 8).flat_map(|ty| (0..oam.width / 8).map(move |tx| (tx, ty)));
        for (k, (tx, ty)) in cells.enumerate() {
            let Some(tile) = tiles.get_mut(oam.tile + k) else {
                continue;
            };
            for (row, line) in tile.as_chunks_mut::<8>().0.iter_mut().enumerate() {
                let (x, y) = (left + tx * 8, top + ty * 8 + row);
                if x + 8 > side {
                    return Err(RomError::Truncated);
                }
                line.copy_from_slice(part(image, y * side + x, 8)?);
            }
        }
    }
    Ok(())
}

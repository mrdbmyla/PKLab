use super::rom::members;
use crate::bytes::{u16_at, u32_at};
use crate::tables::{WATER4, WATER5, WATER_ROMS4, WATER_ROMS5};

const TILES: usize = 1024;
const SIDE: usize = 32;
const LAYER: usize = 8 * TILES;
const MOST_LAYERS: usize = 8;
const ZONE: usize = 48;
const SOUND: u16 = 0x1234;

fn halves(raw: &[u8], at: usize, count: usize) -> Option<Vec<u16>> {
    let raw = raw.get(at..at + 2 * count)?.as_chunks().0.iter();
    Some(raw.map(|half| u16::from_le_bytes(*half)).collect())
}

pub(super) struct Matrix4 {
    pub width: usize,
    pub height: usize,
    pub headers: Option<Vec<u16>>,
    pub lands: Vec<u16>,
}

impl Matrix4 {
    pub fn read(raw: &[u8]) -> Option<Self> {
        let [width, height, headers, heights, name] = raw.first_chunk::<5>()?;
        let (width, height) = (usize::from(*width), usize::from(*height));
        let count = width * height;
        let mut at = 5 + usize::from(*name);
        let headers = match headers {
            0 => None,
            _ => {
                let found = halves(raw, at, count)?;
                at += 2 * count;
                Some(found)
            }
        };
        if *heights != 0 {
            at += count;
        }
        Some(Self {
            width,
            height,
            headers,
            lands: halves(raw, at, count)?,
        })
    }
}

pub(super) fn land_base(block: &[u8], johto: bool) -> Option<usize> {
    if johto && u16_at(block, 0x10)? == SOUND {
        return Some(0x14 + usize::from(u16_at(block, 0x12)?));
    }
    Some(0x10)
}

enum Game {
    Old {
        matrix: Matrix4,
        lands: Vec<Vec<u8>>,
        johto: bool,
    },
    New {
        zones: Vec<u8>,
        matrices: Vec<Vec<u8>>,
        blocks: Vec<Vec<u8>>,
    },
}

pub struct Water(Game);

impl Water {
    pub fn read(rom: &[u8]) -> Option<Self> {
        let code = std::str::from_utf8(rom.get(0xC..0xF)?).ok()?;
        let files = |path: &str| members(rom, path).ok();
        let first = |path: &str| files(path)?.into_iter().next();
        if let Some((_, matrix, lands, johto)) =
            WATER_ROMS4.iter().find(|(known, ..)| *known == code)
        {
            return Some(Self(Game::Old {
                matrix: Matrix4::read(&first(matrix)?)?,
                lands: files(lands)?,
                johto: *johto,
            }));
        }
        WATER_ROMS5.contains(&code).then_some(())?;
        Some(Self(Game::New {
            zones: first("a/0/1/2")?,
            matrices: files("a/0/0/9")?,
            blocks: files("a/0/0/8")?,
        }))
    }

    fn found(&self, zone: usize, x: usize, y: usize) -> Option<bool> {
        let (column, line) = (x / SIDE, y / SIDE);
        let tile = y % SIDE * SIDE + x % SIDE;
        match &self.0 {
            Game::Old {
                matrix,
                lands,
                johto,
            } => {
                let mut headers = matrix.headers.iter().flatten();
                let outside =
                    matrix.headers.is_none() || headers.any(|header| usize::from(*header) == zone);
                if !outside || column >= matrix.width || line >= matrix.height {
                    return None;
                }
                let land = matrix.lands.get(line * matrix.width + column)?;
                let block = lands.get(usize::from(*land))?;
                let kinds = block.get(land_base(block, *johto)?..)?.get(..2 * TILES)?;
                Some(WATER4.contains(kinds.get(2 * tile)?))
            }
            Game::New {
                zones,
                matrices,
                blocks,
            } => {
                let zone = zones.get(ZONE * zone..ZONE * zone + ZONE)?;
                let matrix = matrices.get(usize::from(u16_at(zone, 4)?))?;
                let (width, height) = (u16_at(matrix, 4)?, u16_at(matrix, 6)?);
                if column >= usize::from(width) || line >= usize::from(height) {
                    return None;
                }
                let cell = line * usize::from(width) + column;
                let block = blocks.get(u32_at(matrix, 8 + 4 * cell)? as usize)?;
                let layers = layers(block)?;
                let kind = |layer: &&[u8]| u16_at(layer, 8 * tile + 6);
                let wet = |layer: &&[u8]| kind(layer).is_some_and(|kind| WATER5.contains(&kind));
                Some(!layers.is_empty() && layers.iter().all(wet))
            }
        }
    }

    pub fn is_water(&self, zone: u16, x: u16, y: u16) -> bool {
        self.found(zone.into(), x.into(), y.into()).unwrap_or(false)
    }
}

fn layers(block: &[u8]) -> Option<Vec<&[u8]>> {
    let count = usize::from(u16_at(block, 2)?);
    if !(1..=MOST_LAYERS).contains(&count) {
        return None;
    }
    let starts: Option<Vec<usize>> = (0..=count)
        .map(|i| u32_at(block, 4 + 4 * i).map(|start| start as usize))
        .collect();
    let layer = |start: &usize| {
        let square = [0, 2].map(|at| u16_at(block, start + at)) == [Some(32), Some(32)];
        let raw = block.get(start + 4..start + 4 + LAYER)?;
        square.then_some(raw)
    };
    let starts = starts?;
    Some(starts.get(1..count)?.iter().filter_map(layer).collect())
}

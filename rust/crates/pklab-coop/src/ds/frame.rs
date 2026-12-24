use crate::place::map_code;
use pklab_rom::bytes::{u16_at, u32_at, u8_at};
use pklab_rom::error::Res;
use pklab_rom::nds::{file, narc::Narc};
use std::collections::HashMap;

const SIDE: i32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Matrix,
    Zone(u16),
}

impl Frame {
    pub fn code(self, game: &str) -> u32 {
        match self {
            Self::Matrix => map_code(game, "('matrix', 0)"),
            Self::Zone(zone) => map_code(game, &format!("('zone', {zone})")),
        }
    }
}

type Cells = (usize, usize, Vec<u32>);

pub struct Zones {
    cells: Cells,
    known: HashMap<u16, bool>,
}

fn halves(raw: &[u8], at: usize, count: usize) -> Res<Vec<u32>> {
    let half = |i: usize| u16_at(raw, at + 2 * i).map(u32::from);
    (0..count).map(half).collect()
}

fn words(raw: &[u8], at: usize, count: usize) -> Res<Vec<u32>> {
    (0..count).map(|i| u32_at(raw, at + 4 * i)).collect()
}

fn cells4(raw: &[u8]) -> Res<Cells> {
    let byte = |at: usize| u8_at(raw, at).map(usize::from);
    let (width, height, zoned, high) = (byte(0)?, byte(1)?, byte(2)?, byte(3)?);
    let (start, count) = (5 + byte(4)?, width * height);
    let zones = halves(raw, start, if zoned == 0 { 0 } else { count })?;
    let heights = if high == 0 { 0 } else { count };
    halves(raw, start + 2 * zones.len() + heights, count)?;
    Ok((width, height, zones))
}

fn cells5(raw: &[u8]) -> Res<Cells> {
    let half = |at: usize| u16_at(raw, at).map(usize::from);
    let (zoned, width, height) = (u32_at(raw, 0)?, half(4)?, half(6)?);
    let count = width * height;
    words(raw, 8, count)?;
    let zones = words(raw, 8 + 4 * count, if zoned == 0 { 0 } else { count })?;
    Ok((width, height, zones))
}

impl Zones {
    pub fn read(rom: &[u8]) -> Option<Self> {
        let (path, read): (_, fn(&[u8]) -> _) = match rom.get(0xC..0xF)? {
            b"ADA" | b"APA" | b"CPU" => ("fielddata/mapmatrix/map_matrix.narc", cells4),
            b"IPK" | b"IPG" => ("a/0/4/1", cells4),
            b"IRA" | b"IRB" | b"IRE" | b"IRD" => ("a/0/0/9", cells5),
            _ => return None,
        };
        let matrices = Narc::parse(&file(rom, path).ok()?).ok()?;
        Some(Self {
            cells: read(matrices.members.first()?).ok()?,
            known: HashMap::new(),
        })
    }

    pub fn at(&self, x: i32, y: i32) -> Option<u32> {
        let (width, height, zones) = &self.cells;
        let cell = |tile: i32| usize::try_from(tile.div_euclid(SIDE)).ok();
        let (column, line) = (cell(x)?, cell(y)?);
        let is_inside = column < *width && line < *height;
        is_inside.then(|| zones.get(line * width + column).copied())?
    }

    pub fn frame(&mut self, zone: u16, x: i32, y: i32) -> Frame {
        let found = self.at(x, y) == Some(u32::from(zone));
        if *self.known.entry(zone).or_insert(found) {
            Frame::Matrix
        } else {
            Frame::Zone(zone)
        }
    }
}

use crate::links::pointer;
use crate::partner::Sprite;
use std::collections::BTreeMap;

pub(super) type Color = [u8; 4];

const LOOKS: usize = 256;
const COLOR_POSE: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facing {
    Down,
    Up,
    Left,
    Right,
}

impl Facing {
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Down),
            2 => Some(Self::Up),
            3 => Some(Self::Left),
            4 => Some(Self::Right),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frames {
    pub width: usize,
    pub height: usize,
    down: [Sprite; 3],
    up: [Sprite; 3],
    left: [Sprite; 3],
    right: [Sprite; 3],
}

impl Frames {
    pub(super) fn new(down: [Sprite; 3], up: [Sprite; 3], left: [Sprite; 3]) -> Self {
        let [first, ..] = &down;
        Self {
            width: first.width,
            height: first.height,
            right: left.each_ref().map(mirror),
            down,
            up,
            left,
        }
    }

    pub fn images(&self, facing: Facing) -> &[Sprite; 3] {
        match facing {
            Facing::Down => &self.down,
            Facing::Up => &self.up,
            Facing::Left => &self.left,
            Facing::Right => &self.right,
        }
    }
}

pub(super) fn mirror(source: &Sprite) -> Sprite {
    let mut out = source.clone();
    for row in out.pixels.chunks_mut(source.width.max(1)) {
        row.reverse();
    }
    out
}

pub(super) fn color_tile(tile: &[u8]) -> [[u8; 8]; 8] {
    let mut out = [[0; 8]; 8];
    for (row, planes) in out.iter_mut().zip(tile.as_chunks().0) {
        let [low, high] = planes;
        for (shift, index) in (0..8).rev().zip(row) {
            *index = low >> shift & 1 | (high >> shift & 1) << 1;
        }
    }
    out
}

pub(super) fn color_pose(tiles: &[u8], palette: [Color; 3]) -> Sprite {
    let [one, two, three] = palette;
    let palette = [[0; 4], one, two, three];
    let mut out = Sprite::new(16, 16);
    for (index, tile) in tiles.as_chunks::<16>().0.iter().take(4).enumerate() {
        let (left, top) = (index % 2 * 8, index / 2 * 8);
        paint(&mut out, left, top, &color_tile(tile), &palette);
    }
    out
}

fn paint(out: &mut Sprite, left: usize, top: usize, tile: &[[u8; 8]; 8], palette: &[Color]) {
    for (y, row) in tile.iter().enumerate() {
        for (x, index) in row.iter().enumerate() {
            let color = palette.get(usize::from(*index)).copied();
            if let Some(color) = color.filter(|_| *index != 0) {
                out.set(left + x, top + y, color);
            }
        }
    }
}

struct Graphics {
    palette: u16,
    width: usize,
    height: usize,
    images: usize,
}

fn half(rom: &[u8], at: usize) -> Option<u16> {
    let pair = rom.get(at..at.checked_add(2)?)?;
    pair.try_into().ok().map(u16::from_le_bytes)
}

fn graphics(rom: &[u8], at: usize) -> Option<Graphics> {
    let raw = rom.get(at..at.checked_add(36)?)?;
    let palette = half(raw, 2)?;
    if half(raw, 0)? != 0xFFFF || !(0x1100..0x1200).contains(&palette) {
        return None;
    }
    Some(Graphics {
        palette,
        width: half(raw, 8)?.into(),
        height: half(raw, 10)?.into(),
        images: pointer(rom, at + 28)?,
    })
}

fn listed(rom: &[u8], at: usize) -> Option<Graphics> {
    graphics(rom, pointer(rom, at)?)
}

fn advance_table(rom: &[u8]) -> Option<usize> {
    let mut best = None;
    for start in (0..rom.len().saturating_sub(240)).step_by(4) {
        if rom.get(start + 3) != Some(&8) {
            continue;
        }
        let player = listed(rom, start)
            .is_some_and(|found| (found.palette, found.width, found.height) == (0x1100, 16, 32));
        let before = start.checked_sub(4).and_then(|at| listed(rom, at));
        if !player || before.is_some() {
            continue;
        }
        let known = |index: &usize| listed(rom, start + 4 * index).is_some();
        let count = (0..300).take_while(known).count();
        if count >= 60 && best.is_none_or(|(_, most)| count > most) {
            best = Some((start, count));
        }
    }
    best.map(|(start, _)| start)
}

type Palette = [Color; 16];

fn palette_at(rom: &[u8], at: usize) -> Option<(u16, Palette)> {
    let tag = half(rom, at + 4)?;
    if !(0x1100..0x1200).contains(&tag) || half(rom, at + 6)? != 0 {
        return None;
    }
    let data = pointer(rom, at)?;
    let raw = rom.get(data..data + 32)?;
    let following = half(rom, at + 12)?;
    pointer(rom, at + 8).filter(|_| (0x1100..0x1200).contains(&following))?;
    let mut colors = [[0; 4]; 16];
    for (index, color) in colors.iter_mut().enumerate() {
        let value = half(raw, 2 * index).filter(|value| value & 0x8000 == 0)?;
        let part = |shift: u16| (u32::from(value >> shift & 31) * 255 / 31) as u8;
        *color = [part(0), part(5), part(10), 255];
    }
    Some((tag, colors))
}

fn palettes(rom: &[u8]) -> BTreeMap<u16, Palette> {
    let mut out = BTreeMap::new();
    for at in (0..rom.len().saturating_sub(16)).step_by(4) {
        if rom.get(at + 5) == Some(&0x11) {
            if let Some((tag, colors)) = palette_at(rom, at) {
                out.entry(tag).or_insert(colors);
            }
        }
    }
    out
}

struct Strip {
    width: usize,
    height: usize,
    poses: Vec<Vec<u8>>,
    palette: Palette,
}

impl Strip {
    fn read(rom: &[u8], palettes: &BTreeMap<u16, Palette>, at: usize) -> Option<Self> {
        let found = listed(rom, at)?;
        let (width, height) = (found.width, found.height);
        if !matches!((width, height), (16 | 32, 16 | 32)) {
            return None;
        }
        let palette = *palettes.get(&found.palette)?;
        let size = width * height / 2;
        let mut poses = vec![];
        for index in 0..18 {
            let entry = found.images + 8 * index;
            let length = half(rom, entry + 4)?;
            let Some(data) = pointer(rom, entry).filter(|_| usize::from(length) == size) else {
                break;
            };
            poses.push(rom.get(data..data + size)?.to_vec());
        }
        (poses.len() >= 9).then_some(Self {
            width,
            height,
            poses,
            palette,
        })
    }

    fn pose(&self, index: usize) -> Sprite {
        let mut out = Sprite::new(self.width, self.height);
        let across = self.width / 8;
        let tiles = self.poses.get(index).map(Vec::as_slice).unwrap_or_default();
        for (number, tile) in tiles.as_chunks::<32>().0.iter().enumerate() {
            let mut indices = [[0; 8]; 8];
            for (row, bytes) in indices.iter_mut().zip(tile.as_chunks::<4>().0) {
                for (pair, byte) in row.as_chunks_mut().0.iter_mut().zip(bytes) {
                    *pair = [byte & 15, byte >> 4];
                }
            }
            let (left, top) = (number % across * 8, number / across * 8);
            paint(&mut out, left, top, &indices, &self.palette);
        }
        out
    }

    fn frames(&self, running: bool) -> Frames {
        let base = if running && self.poses.len() >= 18 {
            9
        } else {
            0
        };
        let poses = |list: [usize; 3]| list.map(|index| self.pose(base + index));
        Frames::new(poses([0, 3, 4]), poses([1, 5, 6]), poses([2, 7, 8]))
    }
}

struct Figure {
    poses: [[u8; COLOR_POSE]; 6],
    palette: usize,
}

impl Figure {
    fn read(rom: &[u8], at: usize) -> Option<Self> {
        let entry: [u8; 6] = rom.get(at..at.checked_add(6)?)?.try_into().ok()?;
        let [low, high, length, bank, kind, palette] = entry;
        let start = i64::from(u16::from_le_bytes([low, high]));
        if !(0x4000..0x8000).contains(&start) || length == 0 {
            return None;
        }
        let base = i64::from(bank) * 0x4000 + start - 0x4000;
        let last = i64::from(length / 64) - 1;
        let still = [0, last.min(1), last.min(2)];
        let [down, up, side] = still;
        let [down_step, up_step, side_step] = if kind == 1 { [3, 4, 5] } else { still };
        let pose = |index: i64| {
            let mut offsets = base + index * COLOR_POSE as i64..;
            let mut out = [0; COLOR_POSE];
            out.fill_with(|| {
                let at = offsets.next().and_then(|at| usize::try_from(at).ok());
                at.and_then(|at| rom.get(at)).copied().unwrap_or(0xFF)
            });
            out
        };
        Some(Self {
            poses: [down, up, side, down_step, up_step, side_step].map(pose),
            palette: usize::from(palette & 7),
        })
    }

    fn frames(&self, color: impl Fn(usize) -> u16) -> Frames {
        let palette = [1, 2, 3].map(|index| {
            let value = color(self.palette * 4 + index);
            let part = |shift: u16| {
                let part = (value >> shift & 31) as u8;
                part << 3 | part >> 2
            };
            [part(0), part(5), part(10), 255]
        });
        let poses = self.poses.each_ref();
        let [down, up, side, down_step, up_step, side_step] =
            poses.map(|tiles| color_pose(tiles, palette));
        let (down_flip, up_flip) = (mirror(&down_step), mirror(&up_step));
        Frames::new(
            [down, down_step, down_flip],
            [up, up_step, up_flip],
            [side, side_step.clone(), side_step],
        )
    }
}

fn color_table(rom: &[u8]) -> Option<usize> {
    let sound = |at: usize| {
        let entry = rom.get(at..at + 6);
        let Some([_, high, length, bank, kind, palette]) = entry else {
            return false;
        };
        (0x40..0x80).contains(high)
            && matches!(length, 0x40 | 0x80 | 0xC0)
            && (1..0x80).contains(bank)
            && (1..=4).contains(kind)
            && *palette <= 8
    };
    let mut best = None;
    for start in 0..rom.len().saturating_sub(600) {
        let count = (0..120).take_while(|index| sound(start + 6 * index));
        let count = count.count();
        if count >= 60 && best.is_none_or(|(_, most)| count > most) {
            best = Some((start, count));
        }
    }
    best.map(|(start, _)| start)
}

enum Kind {
    None,
    Color(Vec<Option<Figure>>),
    Advance(Vec<Option<Strip>>),
}

pub struct Tables {
    pub at: Option<usize>,
    kind: Kind,
}

impl Tables {
    pub fn new(generation: u8, rom: &[u8]) -> Self {
        let at = match generation {
            2 => color_table(rom),
            3 => advance_table(rom),
            _ => None,
        };
        let kind = match (generation, at) {
            (2, Some(at)) => {
                let figures = (0..LOOKS - 1).map(|index| Figure::read(rom, at + 6 * index));
                Kind::Color(figures.collect())
            }
            (3, Some(at)) => {
                let palettes = palettes(rom);
                let strips = (0..LOOKS).map(|index| Strip::read(rom, &palettes, at + 4 * index));
                Kind::Advance(strips.collect())
            }
            _ => Kind::None,
        };
        Self { at, kind }
    }

    pub fn frames(&self, look: u16, running: bool, color: impl Fn(usize) -> u16) -> Option<Frames> {
        let index = usize::from(look.checked_sub(1)?);
        match &self.kind {
            Kind::None => None,
            Kind::Color(figures) => Some(figures.get(index)?.as_ref()?.frames(color)),
            Kind::Advance(strips) => Some(strips.get(index)?.as_ref()?.frames(running)),
        }
    }
}

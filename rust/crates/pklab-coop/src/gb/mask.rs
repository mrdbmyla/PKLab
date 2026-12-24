use super::device::{half, Device};
use super::tables::color_tile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Mask([u32; 32]);

impl Mask {
    pub fn hides(&self, x: usize, y: usize) -> bool {
        x < 32 && self.0.get(y).is_some_and(|row| row >> x & 1 == 1)
    }

    fn hide(&mut self, area: &Area, x: i32, y: i32) {
        let (x, y) = (x - area.x, y - area.y);
        if (0..area.width.min(32)).contains(&x) && (0..area.height).contains(&y) {
            if let Some(row) = self.0.get_mut(y as usize) {
                *row |= 1 << x;
            }
        }
    }

    pub fn rows(&self) -> &[u32; 32] {
        &self.0
    }
}

pub(super) fn color_tile_at(
    console: &mut dyn Device,
    tile: usize,
    second_bank: bool,
) -> [[u8; 8]; 8] {
    let current = console.register(0x4F) & 1 == 1;
    let bank = usize::from(second_bank || current);
    let start = bank * 0x2000 + tile * 16;
    let tile = console.video_ram().get(start..start + 16);
    color_tile(tile.unwrap_or_default())
}

pub(super) fn color_mask(console: &mut dyn Device, area: &Area) -> Mask {
    let mut mask = Mask::default();
    let control = console.register(0x40);
    if control & 0x20 != 0 {
        let top = i32::from(console.register(0x4A));
        let left = i32::from(console.register(0x4B)) - 7;
        for y in area.y.max(top)..area.y + area.height {
            for x in area.x.max(left)..area.x + area.width {
                mask.hide(area, x, y);
            }
        }
    }
    let height = if control & 4 != 0 { 16 } else { 8 };
    let objects = console.objects().to_vec();
    for [y, x, tile, flags] in objects.as_chunks().0.iter().take(40).copied() {
        let (y, x) = (i32::from(y) - 16, i32::from(x) - 8);
        let across = x < area.x + area.width && x + 8 > area.x;
        let in_front = y > area.y + 4 && y < area.y + area.height && y + height > area.y;
        if !across || !in_front || flags & 0x80 != 0 {
            continue;
        }
        let first = if height == 16 { tile & 0xFE } else { tile };
        for part in 0..height / 8 {
            let tile = color_tile_at(console, usize::from(first) + part as usize, flags & 8 != 0);
            for (row, line) in (part * 8..).zip(tile) {
                let row = if flags & 0x40 != 0 {
                    height - 1 - row
                } else {
                    row
                };
                for (column, index) in (0..).zip(line) {
                    let column = if flags & 0x20 != 0 {
                        7 - column
                    } else {
                        column
                    };
                    if index > 0 {
                        mask.hide(area, x + column, y + row);
                    }
                }
            }
        }
    }
    mask
}

struct Object {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    shape: u16,
    flags: u16,
    tile: u16,
}

pub(super) struct Scene {
    display: u16,
    objects: Vec<Object>,
    priority: u16,
}

fn object_size(shape: u16, size: u16) -> Option<(i32, i32)> {
    let long = |size| match size {
        0 => (16, 8),
        1 => (32, 8),
        2 => (32, 16),
        _ => (64, 32),
    };
    match shape {
        0 => Some((8 << size, 8 << size)),
        1 => Some(long(size)),
        2 => Some(long(size)).map(|(width, height)| (height, width)),
        _ => None,
    }
}

impl Scene {
    pub fn read(console: &mut dyn Device, origin: (i32, i32)) -> Self {
        let display = console.register(0);
        let mut scene = Self {
            display,
            objects: vec![],
            priority: 2,
        };
        if display & 0x1000 == 0 {
            return scene;
        }
        for raw in console.objects().as_chunks::<8>().0.iter().take(128) {
            let [shape, flags, tile] = [0, 2, 4].map(|at| half(raw, at));
            if shape & 0xF00 != 0 {
                continue;
            }
            let Some((width, height)) = object_size(shape >> 14, flags >> 14) else {
                continue;
            };
            let (y, x) = (i32::from(shape & 0xFF), i32::from(flags & 0x1FF));
            let y = if y >= 160 { y - 256 } else { y };
            let x = if x >= 256 { x - 512 } else { x };
            if (x, y) == origin {
                scene.priority = tile >> 10 & 3;
            }
            scene.objects.push(Object {
                x,
                y,
                width,
                height,
                shape,
                flags,
                tile,
            });
        }
        scene
    }

    pub fn mask(&self, console: &mut dyn Device, area: &Area) -> Mask {
        let mut mask = Mask::default();
        for layer in 0..4 {
            if self.display & 0x100 << layer != 0 {
                let control = console.register(8 + 2 * layer);
                if control & 3 < self.priority {
                    let [across, down] =
                        [0x10, 0x12].map(|at| console.register(at + 4 * layer) & 0x1FF);
                    let layer = Layer {
                        control,
                        across: across.into(),
                        down: down.into(),
                    };
                    layer.cover(console.video_ram(), area, &mut mask);
                }
            }
        }
        for object in &self.objects {
            object.cover(console.video_ram(), self.priority, area, &mut mask);
        }
        mask
    }
}

fn color_index(memory: &[u8], tiles: usize, deep: bool, x: usize, y: usize) -> u8 {
    if deep {
        let found = memory.get(tiles + y * 8 + x);
        return found.copied().unwrap_or_default();
    }
    let pair = memory.get(tiles + y * 4 + x / 2).copied();
    pair.unwrap_or_default() >> (x % 2 * 4) & 15
}

struct Layer {
    control: u16,
    across: i32,
    down: i32,
}

impl Layer {
    fn cover(&self, memory: &[u8], area: &Area, mask: &mut Mask) {
        let control = usize::from(self.control);
        let (tiles, screen) = ((control >> 2 & 3) * 0x4000, (control >> 8 & 31) * 0x800);
        let (wide, tall) = (control >> 14 & 1 == 1, control >> 15 & 1 == 1);
        let deep = control & 0x80 != 0;
        let (width, height) = (if wide { 512 } else { 256 }, if tall { 512 } else { 256 });
        for y in area.y.max(0)..(area.y + area.height).min(160) {
            let from_top = (y + self.down).rem_euclid(height) as usize;
            for x in area.x.max(0)..(area.x + area.width).min(240) {
                let from_left = (x + self.across).rem_euclid(width) as usize;
                let below = if wide { 2 } else { 1 };
                let block = from_left / 256 + from_top / 256 * below;
                let cell = from_top % 256 / 8 * 32 + from_left % 256 / 8;
                let entry = usize::from(half(memory, screen + block * 0x800 + cell * 2));
                let flip =
                    |place: usize, flag: usize| if entry & flag != 0 { 7 - place } else { place };
                let (column, row) = (flip(from_left % 8, 0x400), flip(from_top % 8, 0x800));
                let start = tiles + (entry & 0x3FF) * if deep { 64 } else { 32 };
                if color_index(memory, start, deep, column, row) != 0 {
                    mask.hide(area, x, y);
                }
            }
        }
    }
}

impl Object {
    fn cover(&self, memory: &[u8], priority: u16, area: &Area, mask: &mut Mask) {
        let (right, bottom) = (self.x + self.width, self.y + self.height);
        let (area_right, area_bottom) = (area.x + area.width, area.y + area.height);
        let in_front = bottom > area_bottom && self.tile >> 10 & 3 <= priority;
        if !in_front {
            return;
        }
        let deep = self.shape & 0x2000 != 0;
        let across = self.width / 8;
        for y in self.y.max(area.y)..bottom.min(area_bottom) {
            let row = if self.flags & 0x2000 != 0 {
                bottom - 1 - y
            } else {
                y - self.y
            };
            for x in self.x.max(area.x)..right.min(area_right) {
                let column = if self.flags & 0x1000 != 0 {
                    right - 1 - x
                } else {
                    x - self.x
                };
                let number = (row / 8 * across + column / 8) * if deep { 2 } else { 1 };
                let tile = usize::from(self.tile & 0x3FF) + number as usize;
                let (inner_x, inner_y) = (column as usize % 8, row as usize % 8);
                if color_index(memory, 0x10000 + tile * 32, deep, inner_x, inner_y) != 0 {
                    mask.hide(area, x, y);
                }
            }
        }
    }
}

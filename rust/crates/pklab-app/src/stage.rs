use crate::app::held;
use crate::dual::{place, whole, Matrix, Placed, Screens};
use crate::parley::Ear;
use pklab_play::{Controls, Link, Model};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const BAR: f64 = 48.0;
const PANEL: f64 = 320.0;
const TOUCH: (i32, i32) = (256, 192);
const DUAL: (u32, u32) = (256, 384);
const TRIPLE: (u32, u32) = (400, 480);
const TRIPLE_TOUCH: Area = Area {
    x: 40,
    y: 240,
    width: 320,
    height: 240,
};
const EDGE: f64 = 1e-6;
const STACKED: u8 = 1;
const SIDE: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawer {
    pub part: f64,
    pub compact: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub collapsed: bool,
    pub band: f64,
    pub drawer: Option<Drawer>,
    pub spectating: bool,
    pub visible: bool,
    pub overlay: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            collapsed: false,
            band: 0.0,
            drawer: None,
            spectating: false,
            visible: true,
            overlay: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Layout {
    pub fn shown(&self) -> bool {
        self.visible && !self.overlay && !self.spectating
    }

    pub fn blocked(&self) -> bool {
        self.drawer.is_some() || self.spectating
    }

    pub fn area(&self, width: i32, height: i32, scale: f64) -> Area {
        let real = |size: f64| (size * scale).round() as i32;
        let compact = self.drawer.is_some_and(|drawer| drawer.compact);
        let left = if compact || self.collapsed {
            0
        } else {
            real(PANEL)
        };
        let drawer = self.drawer.map_or(0.0, |drawer| drawer.part);
        let wide = (width - (f64::from(width) * drawer).round() as i32 - left).max(1);
        let band = if self.drawer.is_some() {
            0
        } else {
            real(self.band).min((wide - real(200.0)) / 2).max(0)
        };
        let bar = real(BAR);
        Area {
            x: left + band,
            y: bar,
            width: (wide - 2 * band).max(50),
            height: (height - bar).max(50),
        }
    }
}

pub fn fit(image: (u32, u32), width: i32, height: i32) -> Area {
    let (wide, tall) = (f64::from(image.0.max(1)), f64::from(image.1.max(1)));
    let scale = (f64::from(width) / wide).min(f64::from(height) / tall);
    let (wide, tall) = (
        ((wide * scale).round() as i32).clamp(1, width.max(1)),
        ((tall * scale).round() as i32).clamp(1, height.max(1)),
    );
    Area {
        x: (width - wide) / 2,
        y: (height - tall) / 2,
        width: wide,
        height: tall,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Piece {
    pub first_row: usize,
    pub rows: usize,
    pub margin: usize,
    pub shown: Area,
    pub rotation: u8,
}

fn placed(size: (i32, i32), screens: &Screens) -> Placed {
    let (width, height) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let large = |placed: &Placed| {
        let mut screens = [placed.0, placed.1].into_iter().flatten();
        screens.all(|screen| {
            let [left, top, right, bottom] = screen.corners();
            left >= -1.0 && top >= -1.0 && right - left >= 1.0 && bottom - top >= 1.0
        })
    };
    place(width, height, screens)
        .filter(large)
        .or_else(|| place(width, height, &Screens::default()))
        .unwrap_or_default()
}

type Spot = [f64; 4];

fn spread(screens: &Screens) -> ((f64, f64), [Option<Spot>; 2]) {
    let (large, small) = (1.0, 0.5);
    let (top, bottom) = match screens.sizing {
        1 => (Some(large), Some(small)),
        2 => (Some(small), Some(large)),
        4 => (Some(large), None),
        5 => (None, Some(large)),
        _ => (Some(large), Some(large)),
    };
    let top = top.map(|part| (400.0 * part, 240.0 * part));
    let bottom = bottom.map(|part| (320.0 * part, 240.0 * part));
    let gap = match (top, bottom) {
        (Some(_), Some(_)) => f64::from(screens.gap),
        _ => 0.0,
    };
    let sizes = [top, bottom];
    let sum = |of: fn((f64, f64)) -> f64| sizes.iter().flatten().map(|size| of(*size)).sum::<f64>();
    let most = |of: fn((f64, f64)) -> f64| {
        let sizes = sizes.iter().flatten().map(|size| of(*size));
        sizes.fold(0.0, f64::max)
    };
    let beside = screens.layout == SIDE;
    let shape = if beside {
        (sum(|size| size.0) + gap, most(|size| size.1))
    } else {
        (most(|size| size.0), sum(|size| size.1) + gap)
    };
    let spot = |size: Option<(f64, f64)>, is_first: bool| {
        size.map(|(wide, tall)| match (beside, is_first) {
            (true, true) => [0.0, (shape.1 - tall) / 2.0, wide, tall],
            (true, false) => [shape.0 - wide, (shape.1 - tall) / 2.0, wide, tall],
            (false, true) => [(shape.0 - wide) / 2.0, 0.0, wide, tall],
            (false, false) => [(shape.0 - wide) / 2.0, shape.1 - tall, wide, tall],
        })
    };
    let swapped = screens.swapped;
    (shape, [spot(top, !swapped), spot(bottom, swapped)])
}

pub fn ratio_3ds(screens: &Screens) -> f64 {
    let (shape, _) = spread(screens);
    shape.0 / shape.1
}

pub fn areas_3ds(size: (i32, i32), screens: &Screens) -> [Option<Area>; 2] {
    let (shape, spots) = spread(screens);
    let (width, height) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let scale = whole((width / shape.0).min(height / shape.1), screens.integer);
    let start = (
        (width - shape.0 * scale) / 2.0,
        (height - shape.1 * scale) / 2.0,
    );
    spots.map(|spot| {
        let [left, top, wide, tall] = spot?;
        let edge = |start: f64, at: f64| (start + at * scale).round() as i32;
        let (x, y) = (edge(start.0, left), edge(start.1, top));
        Some(Area {
            x,
            y,
            width: (edge(start.0, left + wide) - x).max(1),
            height: (edge(start.1, top + tall) - y).max(1),
        })
    })
}

fn triple(part: u32) -> (u32, u32) {
    (TRIPLE.0, 240 + 240 / part)
}

fn reduced(size: (i32, i32), part: u32) -> Vec<Piece> {
    let shape = triple(part);
    let whole = fit(shape, size.0, size.1);
    let top = (i64::from(whole.height) * 240 / i64::from(shape.1)) as i32;
    let width = whole.width / part as i32;
    let piece = |first_row, shown| Piece {
        first_row,
        rows: 240,
        margin: 0,
        shown,
        rotation: 0,
    };
    vec![
        piece(
            0,
            Area {
                height: top,
                ..whole
            },
        ),
        piece(
            240,
            Area {
                x: whole.x + (whole.width - width) / 2,
                y: whole.y + top,
                width,
                height: whole.height - top,
            },
        ),
    ]
}

pub fn pieces(image: (u32, u32), size: (i32, i32), screens: &Screens) -> Vec<Piece> {
    let rows = image.1 as usize;
    if image == TRIPLE && screens.part > 0 {
        return reduced(size, screens.part.into());
    }
    if image == TRIPLE && *screens != Screens::default() {
        let [top, bottom] = areas_3ds(size, screens);
        let piece = |first_row, margin, shown| Piece {
            first_row,
            rows: 240,
            margin,
            shown,
            rotation: 0,
        };
        let top = top.map(|shown| piece(0, 0, shown));
        let bottom = bottom.map(|shown| piece(240, 40, shown));
        return top.into_iter().chain(bottom).collect();
    }
    if image != DUAL {
        return vec![Piece {
            first_row: 0,
            rows,
            margin: 0,
            shown: fit(image, size.0, size.1),
            rotation: 0,
        }];
    }
    let (top, bottom) = placed(size, screens);
    let piece = |screen: Matrix, first_row: usize| {
        let [left, top, right, bottom] = screen.corners().map(|edge| edge.round() as i32);
        Piece {
            first_row,
            rows: rows / 2,
            margin: 0,
            shown: Area {
                x: left,
                y: top,
                width: (right - left).max(1),
                height: (bottom - top).max(1),
            },
            rotation: screens.rotation % 4,
        }
    };
    let top = top.map(|screen| piece(screen, 0));
    let bottom = bottom.map(|screen| piece(screen, rows / 2));
    top.into_iter().chain(bottom).collect()
}

fn doubled(pixels: &[u32], width: usize) -> Vec<u32> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    let rows: Vec<&[u32]> = pixels.chunks_exact(width.max(1)).collect();
    for (y, row) in rows.iter().enumerate() {
        let above = y.checked_sub(1).and_then(|y| rows.get(y)).unwrap_or(row);
        let below = rows.get(y + 1).unwrap_or(row);
        let mut under = Vec::with_capacity(width * 2);
        let mut left = row.first().copied().unwrap_or_default();
        let columns = row.iter().zip(above.iter()).zip(below.iter());
        for (x, ((&own, &up), &down)) in columns.enumerate() {
            let right = row.get(x + 1).copied().unwrap_or(own);
            let pick = |met: bool, near: u32| if met { near } else { own };
            let open = up != down && left != right;
            out.push(pick(open && left == up, up));
            out.push(pick(open && up == right, right));
            under.push(pick(open && down == left, left));
            under.push(pick(open && right == down, down));
            left = own;
        }
        out.append(&mut under);
    }
    out
}

pub fn cut(pixels: &[u32], width: usize, piece: &Piece, sharp: bool) -> (Vec<u32>, usize) {
    let first = piece.first_row * width;
    let pixels = pixels.get(first..first + piece.rows * width);
    let pixels = pixels.unwrap_or_default();
    if piece.margin == 0 {
        return smoothed(pixels, width, piece.shown, sharp);
    }
    let rows = pixels.chunks_exact(width.max(1));
    let kept = rows.filter_map(|row| row.get(piece.margin..width - piece.margin));
    let kept: Vec<u32> = kept.flatten().copied().collect();
    smoothed(&kept, width - 2 * piece.margin, piece.shown, sharp)
}

fn smoothed(pixels: &[u32], width: usize, shown: Area, sharp: bool) -> (Vec<u32>, usize) {
    let (mut pixels, mut width) = (pixels.to_vec(), width);
    let wanted = shown.width.max(shown.height).unsigned_abs() as usize;
    for _ in 0..2 {
        if sharp || width.max(pixels.len() / width.max(1)) * 2 >= wanted {
            break;
        }
        pixels = doubled(&pixels, width);
        width *= 2;
    }
    (pixels, width)
}

pub fn turned(pixels: &[u32], width: usize, rotation: u8, bytes: &mut Vec<u8>) -> (usize, usize) {
    let height = pixels.len() / width.max(1);
    let (wide, tall) = if rotation % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    };
    let source = |x: usize, y: usize| match rotation {
        1 => (y, height - 1 - x),
        2 => (width - 1 - x, height - 1 - y),
        3 => (width - 1 - y, x),
        _ => (x, y),
    };
    bytes.clear();
    bytes.reserve(pixels.len() * 4);
    if cfg!(target_os = "linux") && rotation == 0 {
        let whole = pixels.iter().take(wide * tall);
        bytes.extend(whole.flat_map(|pixel| (pixel.swap_bytes() >> 8).to_le_bytes()));
        return (wide, tall);
    }
    for y in 0..tall {
        for x in 0..wide {
            let (from, row) = source(x, y);
            let pixel = pixels.get(row * width + from).copied().unwrap_or_default();
            let [red, green, blue, _] = pixel.to_le_bytes();
            bytes.extend([blue, green, red, 0]);
        }
    }
    (wide, tall)
}

fn touched(at: (i32, i32), size: (i32, i32), stay: bool, screens: &Screens) -> Option<(u16, u16)> {
    let (_, bottom) = placed(size, screens);
    let (x, y) = bottom?.back(f64::from(at.0), f64::from(at.1))?;
    let (x, y) = ((x + EDGE).floor() as i32, (y + EDGE).floor() as i32);
    if !stay && !((0..TOUCH.0).contains(&x) && (0..TOUCH.1).contains(&y)) {
        return None;
    }
    let cell = |at: i32, cells: i32| u16::try_from(at.clamp(0, cells - 1)).ok();
    Some((cell(x, TOUCH.0)?, cell(y, TOUCH.1)?))
}

fn pointed(
    model: Model,
    at: (i32, i32),
    size: (i32, i32),
    screens: &Screens,
) -> Option<(i32, i32)> {
    let image = match model {
        Model::NintendoDs => {
            let (top, bottom) = placed(size, screens);
            let halves = [(top, 0), (bottom, TOUCH.1)];
            return halves.into_iter().find_map(|(screen, row)| {
                let (x, y) = screen?.back(f64::from(at.0), f64::from(at.1))?;
                let (x, y) = ((x + EDGE).floor() as i32, (y + EDGE).floor() as i32);
                let is_inside = (0..TOUCH.0).contains(&x) && (0..TOUCH.1).contains(&y);
                is_inside.then_some((x, y + row))
            });
        }
        Model::Nintendo3Ds => return None,
        Model::GameBoyAdvance => (240, 160),
        _ => (160, 144),
    };
    let shown = fit(image, size.0, size.1);
    let (x, y) = (at.0 - shown.x, at.1 - shown.y);
    let is_inside = (0..shown.width).contains(&x) && (0..shown.height).contains(&y);
    let dot = |at: i32, whole: u32, shown: i32| {
        i32::try_from(i64::from(at) * i64::from(whole) / i64::from(shown.max(1))).ok()
    };
    let x = dot(x, image.0, shown.width);
    is_inside.then_some((x?, dot(y, image.1, shown.height)?))
}

fn touched_3ds(
    at: (i32, i32),
    size: (i32, i32),
    stay: bool,
    screens: &Screens,
) -> Option<(u16, u16)> {
    if screens.part == 0 && *screens != Screens::default() {
        let [_, bottom] = areas_3ds(size, screens);
        let shown = bottom?;
        let (x, y) = (at.0 - shown.x, at.1 - shown.y);
        if !stay && !((0..shown.width).contains(&x) && (0..shown.height).contains(&y)) {
            return None;
        }
        let cell = |at: i32, cells: i32, shown: i32| {
            let at = i64::from(at.clamp(0, shown - 1)) * i64::from(cells) / i64::from(shown);
            u16::try_from(at).ok()
        };
        let x = cell(x, TRIPLE_TOUCH.width, shown.width)?;
        return Some((x, cell(y, TRIPLE_TOUCH.height, shown.height)?));
    }
    let part = u32::from(screens.part.max(1));
    let shape = triple(part);
    let shown = fit(shape, size.0, size.1);
    let dot = |at: i32, whole: u32, shown: i32, start: f64| {
        let at = f64::from(at) * f64::from(whole) / f64::from(shown);
        ((at - start) * f64::from(part) + EDGE).floor() as i32
    };
    let middle = f64::from(TRIPLE.0 / 2);
    let x = dot(at.0 - shown.x, shape.0, shown.width, middle) + TRIPLE_TOUCH.width / 2;
    let y = dot(at.1 - shown.y, shape.1, shown.height, 240.0);
    let (wide, tall) = (TRIPLE_TOUCH.width, TRIPLE_TOUCH.height);
    if !stay && !((0..wide).contains(&x) && (0..tall).contains(&y)) {
        return None;
    }
    let cell = |at: i32, cells: i32| u16::try_from(at.clamp(0, cells - 1)).ok();
    Some((cell(x, wide)?, cell(y, tall)?))
}

pub fn grid(
    count: usize,
    model: Model,
    size: (i32, i32),
    screens: Screens,
) -> (Vec<Area>, Screens) {
    let whole = Area {
        x: 0,
        y: 0,
        width: size.0,
        height: size.1,
    };
    let mut part = 0;
    if count < 2 {
        let screens = match model {
            Model::Nintendo3Ds => Screens {
                rotation: 0,
                top_aspect: 0,
                bottom_aspect: 0,
                part: 0,
                ..screens
            },
            _ => screens,
        };
        return (vec![whole; count], screens);
    }
    if model == Model::Nintendo3Ds {
        let fits = |part: &u8| 240 + 240 / i32::from(*part) <= size.1 / 2;
        part = [2, 3].into_iter().find(fits).unwrap_or(4);
    }
    let shapes: &[((u32, u32), u8)] = match model {
        Model::NintendoDs => &[(DUAL, STACKED), ((512, 192), SIDE)],
        Model::GameBoyAdvance => &[((240, 160), 0)],
        Model::Nintendo3Ds => &[(triple(part.into()), 0)],
        _ => &[((160, 144), 0)],
    };
    let fitted = shapes.iter().map(|(shape, layout)| {
        let area = fit((shape.0 * 2, shape.1 * 2), size.0, size.1);
        let per_dot = f64::from(area.width) / f64::from(shape.0);
        (per_dot, area, *layout)
    });
    let best = fitted.max_by(|a, b| a.0.total_cmp(&b.0));
    let (area, layout) = best.map_or((whole, 0), |(_, area, layout)| (area, layout));
    let (width, height) = ((area.width / 2).max(1), (area.height / 2).max(1));
    let cells = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(column, row)| Area {
        x: area.x + column * width,
        y: area.y + row * height,
        width,
        height,
    });
    let screens = Screens {
        layout,
        part,
        ..Screens::default()
    };
    (cells.into_iter().take(count).collect(), screens)
}

type Hook = Box<dyn Fn() + Send + Sync>;
type Wished = Box<dyn Fn(Wanted) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    SaveState,
    LoadState,
    SpeedUp,
    SpeedDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyShortcut {
    pub code: u16,
    pub wanted: Wanted,
}

#[derive(Default)]
pub struct Stage {
    pub controls: Controls,
    pub ear: Ear,
    layout: Mutex<Layout>,
    screens: Mutex<Screens>,
    links: Mutex<Vec<Link>>,
    touching: Mutex<Option<usize>>,
    changed: Mutex<Option<Hook>>,
    wished: Mutex<Option<Wished>>,
    key_shortcuts: Mutex<Vec<KeyShortcut>>,
    pressed_shortcuts: Mutex<BTreeSet<u16>>,
    shortcut_focus: AtomicBool,
    #[cfg(not(windows))]
    window_focus: AtomicBool,
}

impl Stage {
    pub fn on_change(&self, hook: Hook) {
        *held(&self.changed) = Some(hook);
    }

    pub fn on_wish(&self, hook: Wished) {
        *held(&self.wished) = Some(hook);
    }

    pub fn wish(&self, wanted: Wanted) {
        if let Some(hook) = held(&self.wished).as_ref() {
            hook(wanted);
        }
    }

    pub fn set_key_shortcuts(&self, shortcuts: Vec<KeyShortcut>) {
        *held(&self.key_shortcuts) = shortcuts;
        held(&self.pressed_shortcuts).clear();
    }

    pub fn set_shortcut_focus(&self, focused: bool) {
        self.shortcut_focus.store(focused, Ordering::Relaxed);
        if !focused {
            held(&self.pressed_shortcuts).clear();
        }
    }

    pub fn shortcut_focus(&self) -> bool {
        self.shortcut_focus.load(Ordering::Relaxed) && self.window_focused()
    }

    pub fn window_focused(&self) -> bool {
        #[cfg(windows)]
        {
            true
        }
        #[cfg(not(windows))]
        {
            self.window_focus.load(Ordering::Relaxed)
        }
    }

    #[cfg(not(windows))]
    pub fn set_window_focus(&self, focused: bool) {
        self.window_focus.store(focused, Ordering::Relaxed);
    }

    pub fn shortcut_key(&self, code: u16, down: bool) -> bool {
        let wanted = {
            let shortcuts = held(&self.key_shortcuts);
            let Some(shortcut) = shortcuts.iter().find(|shortcut| shortcut.code == code) else {
                if !down {
                    held(&self.pressed_shortcuts).remove(&code);
                }
                return false;
            };
            if down {
                if !held(&self.pressed_shortcuts).insert(code) {
                    return true;
                }
                Some(shortcut.wanted)
            } else {
                held(&self.pressed_shortcuts).remove(&code);
                None
            }
        };
        if let Some(wanted) = wanted {
            self.wish(wanted);
        }
        true
    }

    pub fn tell(&self) {
        if let Some(hook) = held(&self.changed).as_ref() {
            hook();
        }
    }

    pub fn screens(&self) -> Screens {
        *held(&self.screens)
    }

    pub fn set_screens(&self, screens: Screens) {
        *held(&self.screens) = screens;
        self.tell();
    }

    pub fn layout(&self) -> Layout {
        *held(&self.layout)
    }

    pub fn arrange(&self, change: impl FnOnce(&mut Layout)) {
        let blocked = {
            let mut layout = held(&self.layout);
            change(&mut layout);
            layout.blocked()
        };
        self.controls.set_typing(blocked);
        self.tell();
    }

    pub fn link(&self) -> Option<Link> {
        held(&self.links).first().cloned()
    }

    pub fn links(&self) -> Vec<Link> {
        held(&self.links).clone()
    }

    pub fn show(&self, links: Vec<Link>) {
        self.lift();
        self.controls
            .aim(links.iter().map(|link| link.keys()).collect());
        *held(&self.links) = links;
        self.arrange(|layout| {
            layout.visible = true;
            layout.drawer = None;
            layout.spectating = false;
        });
    }

    pub fn leave(&self) {
        self.controls.release_all();
        self.ear.leave();
        self.lift();
    }

    pub fn press(&self, at: (i32, i32), size: (i32, i32)) {
        let links = self.links();
        let Some(model) = links.first().map(|link| link.model()) else {
            return;
        };
        if let (1, Some(dot)) = (links.len(), pointed(model, at, size, &self.screens())) {
            self.ear.click(dot);
        }
        if self.ear.is_open() {
            return;
        }
        let (cells, _) = grid(links.len(), model, size, self.screens());
        let index = cells.iter().position(|cell| {
            let (x, y) = (at.0 - cell.x, at.1 - cell.y);
            (0..cell.width).contains(&x) && (0..cell.height).contains(&y)
        });
        if let Some(index) = index {
            self.touch(index, at, size, false);
        }
    }

    pub fn slide(&self, at: (i32, i32), size: (i32, i32)) {
        let index = *held(&self.touching);
        if let Some(index) = index {
            self.touch(index, at, size, true);
        }
    }

    pub fn lift(&self) {
        *held(&self.touching) = None;
        for link in self.links() {
            link.set_touch(None);
        }
    }

    fn touch(&self, index: usize, at: (i32, i32), size: (i32, i32), stay: bool) {
        let links = self.links();
        let Some(link) = links.get(index).filter(|_| !self.layout().blocked()) else {
            return;
        };
        let (cells, screens) = grid(links.len(), link.model(), size, self.screens());
        let Some(cell) = cells.get(index) else {
            return;
        };
        let at = (at.0 - cell.x, at.1 - cell.y);
        let size = (cell.width, cell.height);
        let point = match link.model() {
            Model::NintendoDs => touched(at, size, stay, &screens),
            Model::Nintendo3Ds => touched_3ds(at, size, stay, &screens),
            _ => None,
        };
        if let Some(point) = point {
            *held(&self.touching) = Some(index);
            link.set_touch(Some(point));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[cfg(not(windows))]
    #[test]
    fn window_focus_gates_gamepad_shortcuts() {
        let stage = Stage::default();
        stage.set_shortcut_focus(true);
        assert!(!stage.shortcut_focus());
        stage.set_window_focus(true);
        assert!(stage.shortcut_focus());
        stage.set_window_focus(false);
        assert!(!stage.shortcut_focus());
    }

    fn area(x: i32, y: i32, width: i32, height: i32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn the_picture_takes_the_place_python_gives_the_emulator() {
        let layout = Layout::default();
        assert_eq!(layout.area(1536, 890, 1.0), area(320, 48, 1216, 842));
        assert_eq!(layout.area(2304, 1335, 1.5), area(480, 72, 1824, 1263));
        let folded = Layout {
            collapsed: true,
            band: 100.0,
            ..layout
        };
        assert_eq!(folded.area(1000, 600, 1.0), area(100, 48, 800, 552));
        let wide = Layout {
            band: 4000.0,
            ..layout
        };
        assert_eq!(wide.area(1000, 600, 1.0), area(560, 48, 200, 552));
        let drawer = |compact| Layout {
            band: 100.0,
            drawer: Some(Drawer { part: 0.4, compact }),
            ..layout
        };
        assert_eq!(drawer(false).area(1000, 600, 1.0), area(320, 48, 280, 552));
        assert_eq!(drawer(true).area(1000, 600, 1.0), area(0, 48, 600, 552));
        assert_eq!(layout.area(0, 0, 1.0), area(320, 48, 50, 50));
    }

    #[test]
    fn a_click_is_found_in_the_picture_of_the_game() {
        let screens = Screens::default();
        let find = |model, at, size| pointed(model, at, size, &screens);
        let ds = Model::NintendoDs;
        assert_eq!(find(ds, (0, 0), (512, 768)), Some((0, 0)));
        assert_eq!(find(ds, (511, 767), (512, 768)), Some((255, 383)));
        assert_eq!(find(ds, (200, 400), (512, 768)), Some((100, 200)));
        let gba = Model::GameBoyAdvance;
        assert_eq!(find(gba, (0, 15), (1216, 842)), Some((0, 0)));
        assert_eq!(find(gba, (1215, 825), (1216, 842)), Some((239, 159)));
        assert_eq!(find(gba, (0, 14), (1216, 842)), None);
        assert_eq!(find(Model::Nintendo3Ds, (5, 5), (400, 480)), None);
    }

    #[test]
    fn hidden_and_blocked_follow_the_page() {
        let layout = Layout::default();
        assert!(layout.shown() && !layout.blocked());
        for hidden in [
            Layout {
                visible: false,
                ..layout
            },
            Layout {
                overlay: true,
                ..layout
            },
            Layout {
                spectating: true,
                ..layout
            },
        ] {
            assert!(!hidden.shown());
        }
    }

    #[test]
    fn pictures_keep_their_shape_and_stay_centered() {
        assert_eq!(fit((240, 160), 1216, 842), area(0, 15, 1216, 811));
        assert_eq!(fit((160, 144), 1216, 842), area(140, 0, 936, 842));
        assert_eq!(fit((256, 384), 1216, 842), area(327, 0, 561, 842));
        assert_eq!(fit((0, 0), 0, 0), area(0, 0, 1, 1));
    }

    #[test]
    fn four_games_share_the_place_without_overlap() {
        let screens = Screens::default();
        let grid = |model, size| grid(4, model, size, screens);
        let (cells, _) = grid(Model::GameBoyAdvance, (1216, 842));
        assert_eq!(cells[0], area(0, 15, 608, 405));
        assert_eq!(cells[3], area(608, 420, 608, 405));
        let (cells, tall) = grid(Model::NintendoDs, (1024, 1536));
        assert_eq!((cells[3], tall.layout), (area(512, 768, 512, 768), STACKED));
        let (cells, wide) = grid(Model::NintendoDs, (2048, 768));
        assert_eq!((cells[1], wide.layout), (area(1024, 0, 1024, 384), SIDE));
        let shown = pieces(DUAL, (1024, 384), &wide);
        assert_eq!(shown[0].shown, area(0, 0, 512, 384));
        assert_eq!(shown[1].shown, area(512, 0, 512, 384));
    }

    #[test]
    fn only_the_bottom_screen_is_touched() {
        let size = (256, 384);
        let touched = |at, size, stay| touched(at, size, stay, &Screens::default());
        assert_eq!(touched((0, 192), size, false), Some((0, 0)));
        assert_eq!(touched((255, 383), size, false), Some((255, 191)));
        assert_eq!(touched((100, 100), size, false), None);
        assert_eq!(touched((-1, 200), size, false), None);
        assert_eq!(touched((-50, 900), size, true), Some((0, 191)));
        assert_eq!(
            touched((300 + 256, 384), (1112, 768), false),
            Some((128, 0))
        );
    }

    #[test]
    fn the_bottom_screen_of_a_3ds_is_narrower_than_the_top_one() {
        let size = (1000, 960);
        let touched_3ds = |at, size, stay| super::touched_3ds(at, size, stay, &Screens::default());
        assert_eq!(touched_3ds((180, 480), size, false), Some((0, 0)));
        assert_eq!(touched_3ds((819, 959), size, false), Some((319, 239)));
        assert_eq!(touched_3ds((179, 600), size, false), None);
        assert_eq!(touched_3ds((820, 600), size, false), None);
        assert_eq!(touched_3ds((500, 479), size, false), None);
        assert_eq!(touched_3ds((0, 9000), size, true), Some((0, 239)));
    }

    #[test]
    fn four_3ds_games_show_a_large_top_screen_like_python() {
        let grid = |size| grid(4, Model::Nintendo3Ds, size, Screens::default());
        let (cells, half) = grid((1600, 1440));
        assert_eq!((cells[3], half.part), (area(800, 720, 800, 720), 2));
        assert_eq!(grid((1600, 700)).1.part, 3);
        assert_eq!(grid((1600, 600)).1.part, 4);
        let shown = pieces(TRIPLE, (800, 720), &half);
        assert_eq!(shown[0].shown, area(0, 0, 800, 480));
        assert_eq!(shown[1].shown, area(200, 480, 400, 240));
        assert_eq!((shown[1].first_row, shown[1].rows), (240, 240));
        let touched = |at, stay| touched_3ds(at, (800, 720), stay, &half);
        assert_eq!(touched((240, 480), false), Some((0, 0)));
        assert_eq!(touched((559, 719), false), Some((319, 239)));
        assert_eq!(touched((239, 600), false), None);
        assert_eq!(touched((400, 479), false), None);
        let (_, alone) = super::grid(1, Model::Nintendo3Ds, (800, 960), Screens::default());
        assert_eq!(pieces(TRIPLE, (800, 960), &alone).len(), 1);
    }

    #[test]
    fn the_3ds_screens_follow_the_choice_of_the_player_and_so_does_the_touch() {
        let usual = Screens::default();
        let both = |size, screens: Screens| {
            let (_, screens) = super::grid(1, Model::Nintendo3Ds, size, screens);
            let shown = pieces(TRIPLE, size, &screens);
            let rows = shown.iter().map(|piece| (piece.first_row, piece.shown));
            (rows.collect::<Vec<_>>(), screens)
        };
        let beside = Screens {
            layout: SIDE,
            rotation: 1,
            ..usual
        };
        let (shown, screens) = both((1440, 600), beside);
        assert_eq!(
            shown,
            [(0, area(0, 60, 800, 480)), (240, area(800, 60, 640, 480))]
        );
        let touch = |at, stay| touched_3ds(at, (1440, 600), stay, &screens);
        assert_eq!(touch((800, 60), false), Some((0, 0)));
        assert_eq!(touch((1439, 539), false), Some((319, 239)));
        assert_eq!(touch((799, 100), false), None);
        assert_eq!(touch((0, 0), true), Some((0, 0)));
        let swapped = Screens {
            swapped: true,
            gap: 20,
            ..usual
        };
        assert_eq!(
            both((800, 1000), swapped).0,
            [(0, area(0, 520, 800, 480)), (240, area(80, 0, 640, 480))]
        );
        let sized = |sizing| Screens { sizing, ..usual };
        assert_eq!(
            both((800, 720), sized(1)).0,
            [(0, area(0, 0, 800, 480)), (240, area(240, 480, 320, 240))]
        );
        assert_eq!(
            both((640, 720), sized(2)).0,
            [(0, area(120, 0, 400, 240)), (240, area(0, 240, 640, 480))]
        );
        let (shown, top) = both((800, 480), sized(4));
        assert_eq!(shown, [(0, area(0, 0, 800, 480))]);
        assert_eq!(touched_3ds((400, 200), (800, 480), true, &top), None);
        assert_eq!(both((640, 480), sized(5)).0, [(240, area(0, 0, 640, 480))]);
        let whole = Screens {
            integer: true,
            ..usual
        };
        assert_eq!(
            both((900, 1000), whole).0,
            [(0, area(50, 20, 800, 480)), (240, area(130, 500, 640, 480))]
        );
        let image: Vec<u32> = (0..480 * 400)
            .map(|at| u32::from(at / 400 < 240 || (40..360).contains(&(at % 400))))
            .collect();
        for piece in pieces(TRIPLE, (1440, 600), &screens) {
            let (pixels, width) = cut(&image, 400, &piece, true);
            assert_eq!(width, if piece.first_row == 0 { 400 } else { 320 });
            assert_eq!(pixels, vec![1; width * 240]);
        }
        assert!((ratio_3ds(&usual) - 5.0 / 6.0).abs() < 1e-9);
        assert!((ratio_3ds(&beside) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn two_screens_follow_the_choice_of_the_player() {
        let usual = pieces((256, 384), (1112, 768), &Screens::default());
        let shown: Vec<_> = usual.iter().map(|piece| piece.shown).collect();
        assert_eq!(shown, [area(300, 0, 512, 384), area(300, 384, 512, 384)]);
        assert_eq!((usual[1].first_row, usual[1].rows), (192, 192));
        let beside = Screens {
            layout: 2,
            swapped: true,
            ..Screens::default()
        };
        let shown = pieces((256, 384), (1024, 400), &beside);
        assert_eq!(shown[0].shown, area(512, 8, 512, 384));
        assert_eq!(touched((0, 8), (1024, 400), false, &beside), Some((0, 0)));
        assert_eq!(touched((600, 20), (1024, 400), false, &beside), None);
        let turned = Screens {
            rotation: 1,
            sizing: 5,
            ..Screens::default()
        };
        let shown = pieces((256, 384), (192, 256), &turned);
        assert_eq!((shown.len(), shown[0].rotation), (1, 1));
        assert_eq!(touched((191, 0), (192, 256), true, &turned), Some((0, 1)));
        let hidden = Screens {
            sizing: 4,
            ..Screens::default()
        };
        assert_eq!(touched((100, 100), (256, 192), true, &hidden), None);
        let tiny = Screens {
            layout: 2,
            sizing: 1,
            ..Screens::default()
        };
        assert_eq!(pieces((256, 384), (50, 50), &tiny).len(), 2);
        let single = pieces((240, 160), (1216, 842), &beside);
        assert_eq!(single[0].shown, area(0, 15, 1216, 811));
    }
    #[test]
    fn a_small_picture_grows_with_round_corners_and_the_same_colours() {
        let stairs = [1, 2, 2, 1, 1, 2, 1, 1, 1];
        let (grown, width) = smoothed(&stairs, 3, area(0, 0, 8, 8), false);
        let expected = [
            1, 1, 2, 2, 2, 2, 1, 1, 1, 2, 2, 2, 1, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 2, 1, 1, 1, 1, 1,
            1, 1, 1, 1, 1, 1, 1,
        ];
        assert_eq!((grown.as_slice(), width), (&expected[..], 6));
        let same = smoothed(&stairs, 3, area(0, 0, 3, 3), false);
        assert_eq!(same, (stairs.to_vec(), 3));
        let same = smoothed(&stairs, 3, area(0, 0, 9, 9), true);
        assert_eq!(same, (stairs.to_vec(), 3));
        let (large, width) = smoothed(&[7; 240 * 160], 240, area(0, 15, 1216, 811), false);
        assert_eq!((large.len(), width), (960 * 640, 960));
        assert!(large.iter().all(|pixel| *pixel == 7));
    }
    #[test]
    fn unturned_pixels_keep_complete_rows_in_bgr_order_without_alpha() {
        let mut bytes = vec![255; 32];
        let pixels = [0xff112233, 0x80445566, 0x00778899];
        assert_eq!(turned(&pixels, 2, 0, &mut bytes), (2, 1));
        assert_eq!(bytes, [0x11, 0x22, 0x33, 0, 0x44, 0x55, 0x66, 0]);
        assert_eq!(turned(&pixels, 0, 0, &mut bytes), (0, 3));
        assert!(bytes.is_empty());
    }

    #[test]
    fn a_turned_picture_has_its_corner_where_the_touch_expects_it() {
        let pixels = [1, 2, 3, 4, 5, 6];
        let blue = |rotation| {
            let mut bytes = vec![];
            let size = turned(&pixels, 3, rotation, &mut bytes);
            let red: Vec<u8> = bytes.chunks(4).map(|pixel| pixel[2]).collect();
            (size, red)
        };
        assert_eq!(blue(0), ((3, 2), vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(blue(1), ((2, 3), vec![4, 1, 5, 2, 6, 3]));
        assert_eq!(blue(2), ((3, 2), vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(blue(3), ((2, 3), vec![3, 6, 2, 5, 1, 4]));
    }

    #[test]
    fn a_keyboard_shortcut_fires_once_until_released() {
        let stage = Stage::default();
        let fired = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&fired);
        stage.on_wish(Box::new(move |wanted| held(&recorded).push(wanted)));
        stage.set_key_shortcuts(vec![KeyShortcut {
            code: 65,
            wanted: Wanted::SaveState,
        }]);
        assert!(stage.shortcut_key(65, true));
        assert!(stage.shortcut_key(65, true));
        assert!(stage.shortcut_key(65, false));
        assert!(stage.shortcut_key(65, true));
        assert_eq!(*held(&fired), [Wanted::SaveState, Wanted::SaveState]);
    }
}

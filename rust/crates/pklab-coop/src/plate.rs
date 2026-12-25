use std::collections::HashMap;
use std::f64::consts::TAU;
use std::sync::Arc;

use pklab_wire::unicode::is_space;

use crate::canvas::{fill, paint, stamp, Rgb};
use crate::partner::Sprite;
use crate::text::{Font, Lettering, Mask, Mode};

pub const CAP_COLORS: [Option<Rgb>; 6] = [
    None,
    Some([242, 98, 102]),
    Some([105, 169, 252]),
    Some([67, 210, 170]),
    Some([247, 185, 87]),
    Some([196, 146, 247]),
];
pub const BADGE_ACCENT: Rgb = [247, 185, 87];
pub const NAME_COLOR: Rgb = [246, 245, 240];
const OUTLINE: Rgb = [28, 32, 46];
const SMALL_OUTLINE: Rgb = [24, 24, 32];
const TRANSPARENT_KEY: Rgb = [255, 0, 255];
const TRADE_SIZE: (i32, i32) = (25, 21);
const TRADE_MOTION: [(i32, i32); 8] = [
    (0, 0),
    (-1, 1),
    (-2, 1),
    (-1, 0),
    (0, 0),
    (1, -1),
    (1, -2),
    (0, -1),
];
const BATTLE_SIZE: i32 = 13;
const LONGEST_NAME: usize = 24;
const CACHE_LIMIT: usize = 128;

type Tile = ([i32; 4], Rgb);

fn frame(now: f64, rate: f64, count: u8) -> u8 {
    ((now * rate).trunc() as i64).rem_euclid(i64::from(count)) as u8
}

pub fn trade_icon_frame(now: f64) -> u8 {
    frame(now, 10.0, 8)
}

pub fn battle_icon_frame(now: f64) -> u8 {
    frame(now, 12.0, 12)
}

pub fn trade_icon_tiles(frame: u8) -> Vec<Tile> {
    let motion = TRADE_MOTION.get(usize::from(frame) % TRADE_MOTION.len());
    let (gold, green) = motion.copied().unwrap_or_default();
    let ink = [38, 50, 69];
    let cream = [249, 240, 217];
    let mint = [156, 221, 211];
    let mut tiles = vec![
        ([8, 4, 15, 7], ink),
        ([9, 5, 14, 6], cream),
        ([13, 3, 14, 8], cream),
        ([14, 4, 15, 7], cream),
        ([15, 5, 16, 6], cream),
        ([9, 14, 17, 17], ink),
        ([11, 15, 16, 16], mint),
        ([9, 15, 10, 16], mint),
        ([10, 14, 11, 17], mint),
        ([11, 13, 12, 18], mint),
    ];
    for (x, y, lid, body) in [
        (2, 8 + gold, [238, 189, 121], [185, 132, 99]),
        (15, 6 + green, [169, 216, 209], [103, 155, 156]),
    ] {
        tiles.extend([
            ([x, y, x + 8, y + 8], ink),
            ([x + 1, y + 1, x + 7, y + 4], lid),
            ([x + 1, y + 4, x + 7, y + 7], body),
            ([x + 3, y + 2, x + 4, y + 6], cream),
        ]);
    }
    tiles
}

pub fn battle_icon_tiles(frame: u8) -> Vec<Tile> {
    let (sine, cosine) = (f64::from(frame) * TAU / 12.0).sin_cos();
    let mut tiles = Vec::new();
    for y in 0..BATTLE_SIZE {
        for x in 0..BATTLE_SIZE {
            let (dx, dy) = (x - 6, y - 6);
            let radius = dx * dx + dy * dy;
            if radius > 36 {
                continue;
            }
            let axis = f64::from(dy) * cosine - f64::from(dx) * sine;
            let band = axis.abs() < 0.75 && radius > 7;
            let color = if radius >= 27 || (3..=7).contains(&radius) || band {
                [32, 32, 49]
            } else if radius <= 2 {
                [255, 255, 250]
            } else if axis < 0.0 {
                [236, 70, 80]
            } else {
                [245, 242, 235]
            };
            tiles.push(([x, y, x + 1, y + 1], color));
        }
    }
    tiles
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    let mut letters = text.chars().filter(|c| c.is_ascii()).peekable();
    let mut bytes = Vec::new();
    loop {
        while letters.next_if(char::is_ascii_whitespace).is_some() {}
        let Some(high) = letters.next() else {
            return text.is_ascii().then_some(bytes);
        };
        let (high, low) = (high.to_digit(16)?, letters.next()?.to_digit(16)?);
        bytes.push((high * 16 + low) as u8);
    }
}

fn color_bytes(value: Option<&str>) -> Vec<u8> {
    value
        .filter(|text| text.chars().count() == 7)
        .and_then(|text| hex_bytes(text.strip_prefix('#')?))
        .unwrap_or_default()
}

pub fn plate_color(value: Option<&str>) -> Rgb {
    match color_bytes(value)[..] {
        [r, g, b] if [r, g, b] == TRANSPARENT_KEY => [254, 0, 255],
        [r, g, b] => [r, g, b],
        _ => NAME_COLOR,
    }
}

pub fn small_color(value: Option<&str>) -> Rgb {
    match color_bytes(value)[..] {
        [r, g, b] => [r, g, b],
        [r, g] => [r, g, 255],
        _ => NAME_COLOR,
    }
}

fn lerp(under: u8, over: u8, mask: u8) -> u8 {
    let mask = u32::from(mask);
    let sum = u32::from(under) * (255 - mask) + u32::from(over) * mask + 128;
    (((sum >> 8) + sum) >> 8) as u8
}

fn ink(sprite: &mut Sprite, mask: &Mask, (x, y): (i32, i32), color: [u8; 4]) {
    for row in 0..mask.height as i32 {
        for column in 0..mask.width as i32 {
            let cover = mask.get(column, row);
            let place = (
                usize::try_from(x + mask.left + column),
                usize::try_from(y - mask.top + row),
            );
            if let ((Ok(x), Ok(y)), 1..) = (place, cover) {
                let mut pixel = sprite.get(x, y);
                for (under, over) in pixel.iter_mut().zip(color) {
                    *under = lerp(*under, over, cover);
                }
                sprite.set(x, y, pixel);
            }
        }
    }
}

fn blur_line(line: &[[u8; 4]], radius: usize, weights: (u32, u32)) -> Vec<[u8; 4]> {
    let last = line.len().saturating_sub(1);
    let at = |x: usize, back: usize| {
        let x = x.saturating_sub(back).min(last);
        line.get(x).copied().unwrap_or_default()
    };
    (0..line.len())
        .map(|x| {
            let mut sum = [1 << 23; 4];
            for step in 0..2 * radius + 3 {
                let color = at(x + step, radius + 1);
                let before = x + step < radius + 1;
                let color = if before { at(0, 0) } else { color };
                let edge = step == 0 || step == 2 * radius + 2;
                let weight = if edge { weights.1 } else { weights.0 };
                for (total, value) in sum.iter_mut().zip(color) {
                    *total += u32::from(value) * weight;
                }
            }
            sum.map(|total| (total >> 24) as u8)
        })
        .collect()
}

fn turned(sprite: &Sprite) -> Sprite {
    let mut out = Sprite::new(sprite.height, sprite.width);
    for y in 0..sprite.height {
        for x in 0..sprite.width {
            out.set(y, x, sprite.get(x, y));
        }
    }
    out
}

fn blurred(sprite: &Sprite, sigma: f64) -> Sprite {
    let square = sigma * sigma / 3.0;
    let whole = (((12.0 * square + 1.0).sqrt() - 1.0) / 2.0).floor();
    let part = (2.0 * whole + 1.0) * (whole * (whole + 1.0) - 3.0 * square)
        / (6.0 * (square - (whole + 1.0) * (whole + 1.0)));
    let inner = (f64::from(1 << 24) / ((whole + part) * 2.0 + 1.0)) as u32;
    let radius = whole as usize;
    let outer = ((1 << 24) - (2 * radius as u32 + 1) * inner) / 2;
    let mut out = sprite.clone();
    for _ in 0..2 {
        for _ in 0..3 {
            let rows = out.pixels.chunks(out.width.max(1));
            let rows = rows.map(|row| blur_line(row, radius, (inner, outer)));
            out.pixels = rows.collect::<Vec<_>>().concat();
        }
        out = turned(&out);
    }
    out
}

fn composite(under: [u8; 4], over: [u8; 4]) -> [u8; 4] {
    let alpha = u32::from(over[3]);
    if alpha == 0 {
        return under;
    }
    let total = alpha * 255 + u32::from(under[3]) * (255 - alpha);
    let first = alpha * 255 * 255 * 128 / total;
    let second = 255 * 128 - first;
    let shift = |value: u32| ((value >> 8) + value) >> 8;
    let mut out = [0; 4];
    for ((out, under), over) in out.iter_mut().zip(under).zip(over) {
        let sum = u32::from(over) * first + u32::from(under) * second;
        *out = (shift(sum + (128 << 7)) >> 7) as u8;
    }
    out[3] = shift(total + 128) as u8;
    out
}

fn compose(under: &mut Sprite, over: &Sprite, (left, top): (i32, i32)) {
    for y in 0..over.height {
        for x in 0..over.width {
            let place = (
                usize::try_from(x as i32 + left),
                usize::try_from(y as i32 + top),
            );
            if let (Ok(to_x), Ok(to_y)) = place {
                let color = composite(under.get(to_x, to_y), over.get(x, y));
                under.set(to_x, to_y, color);
            }
        }
    }
}

pub fn render_plain_name(
    label: &str,
    [r, g, b]: Rgb,
    font: &impl Lettering,
    stroke: u8,
    widest: Option<i32>,
) -> Sprite {
    let grow = i32::from(stroke);
    let pad = 3 * grow + 2;
    let line = font.mask("ÀÉÅgjpqy", Mode::Smooth, stroke);
    let mut text = label.to_string();
    let mut mask = font.mask(&text, Mode::Smooth, stroke);
    while widest.is_some_and(|widest| mask.width as i32 + 2 * pad > widest)
        && text.chars().count() > 1
    {
        let mut kept = text.trim_end_matches('…').to_string();
        kept.pop();
        text = format!("{}…", kept.trim_end_matches(is_space));
        mask = font.mask(&text, Mode::Smooth, stroke);
    }
    let margin = 2 * pad as usize;
    let (width, height) = (mask.width + margin, line.height + margin);
    let origin = (pad - mask.left, pad + line.top);
    let mut shadow = Sprite::new(width, height);
    let below = (origin.0, origin.1 + grow);
    ink(&mut shadow, &mask, below, [0, 0, 0, 150]);
    let mut name = blurred(&shadow, (f64::from(stroke) * 0.8).max(0.6));
    let mut layer = Sprite::new(width, height);
    let [or, og, ob] = OUTLINE;
    ink(&mut layer, &mask, origin, [or, og, ob, 255]);
    let plain = font.mask(&text, Mode::Smooth, 0);
    ink(&mut layer, &plain, origin, [r, g, b, 255]);
    compose(&mut name, &layer, (0, 0));
    name
}

pub fn small_name(name: &str, color: Rgb, font: &impl Lettering) -> Sprite {
    let mask = font.mask(name, Mode::Mono, 0);
    let mut canvas = Sprite::new(mask.width + 2, mask.height + 2);
    let (x, y) = (1 - mask.left, 1);
    for (dx, dy) in (0..9).map(|at| (at % 3 - 1, at / 3 - 1)) {
        stamp(&mut canvas, &mask, x + dx, y + dy, SMALL_OUTLINE);
    }
    stamp(&mut canvas, &mask, x, y, color);
    cropped(&canvas)
}

fn cropped(sprite: &Sprite) -> Sprite {
    let inked = |x: usize, y: usize| sprite.get(x, y)[3] > 0;
    let columns = |x: &usize| (0..sprite.height).any(|y| inked(*x, y));
    let rows = |y: &usize| (0..sprite.width).any(|x| inked(x, *y));
    let ends = |mut range: std::ops::Range<usize>, test: &dyn Fn(&usize) -> bool| {
        let first = range.clone().find(test)?;
        Some((first, range.rfind(test)? + 1))
    };
    let across = ends(0..sprite.width, &columns);
    let Some(((left, right), (top, bottom))) = across.zip(ends(0..sprite.height, &rows)) else {
        return Sprite::new(1, 1);
    };
    let mut out = Sprite::new(right - left, bottom - top);
    for y in top..bottom {
        for x in left..right {
            out.set(x - left, y - top, sprite.get(x, y));
        }
    }
    out
}

pub fn trade_sprite(frame: u8) -> Sprite {
    let mut sprite = Sprite::new(TRADE_SIZE.0 as usize, TRADE_SIZE.1 as usize);
    for (area, color) in trade_icon_tiles(frame) {
        fill(&mut sprite, area, color);
    }
    sprite
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Look {
    pub label: String,
    pub color: Rgb,
    pub cap: u8,
    pub facing: u8,
    pub trade: Option<u8>,
    pub battle: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Shape {
    pub width: i32,
    pub height: i32,
    pub unit: i32,
    pub badge: i32,
    pub gap: i32,
}

pub fn render_plate(look: &Look, shape: Shape, name: Option<&Sprite>) -> Sprite {
    let Shape {
        width,
        height,
        unit,
        badge,
        gap,
    } = shape;
    let mut sprite = Sprite::new(width.max(0) as usize, height.max(0) as usize);
    let (tiles, left) = match (look.battle, look.trade) {
        (Some(frame), _) => {
            let left = (width - BATTLE_SIZE * unit).div_euclid(2);
            (battle_icon_tiles(frame), left)
        }
        (None, Some(frame)) => (trade_icon_tiles(frame), 0),
        _ => Default::default(),
    };
    for ([x0, y0, x1, y1], color) in tiles {
        let area = [left + x0 * unit, y0 * unit, left + x1 * unit, y1 * unit];
        fill(&mut sprite, area, color);
    }
    if let Some(name) = name {
        let below = if look.battle.is_some() {
            BATTLE_SIZE * unit + 2
        } else {
            0
        };
        let left = (width - name.width as i32).div_euclid(2);
        compose(&mut sprite, name, (left, below));
    }
    let accent = CAP_COLORS.get(usize::from(look.cap)).copied().flatten();
    if let Some(accent) = accent {
        let (x, y) = (width / 2, badge + gap);
        let bill = match look.facing {
            2 => -unit,
            3 => unit,
            _ => 0,
        };
        let shade = accent.map(|value| (u16::from(value) * 3 / 4) as u8);
        let (wide, deep) = (3 * unit, 3 * unit);
        fill(&mut sprite, [x - wide, y, x + wide, y + deep], [27, 24, 35]);
        let crown = [x - 2 * unit, y, x + 2 * unit, y + 2 * unit];
        fill(&mut sprite, crown, accent);
        let brim = [x - wide + bill, y + 2 * unit, x + wide + bill, y + deep];
        fill(&mut sprite, brim, shade);
    }
    sprite
}

pub struct Placed {
    pub x: i32,
    pub y: i32,
    pub badge: i32,
    pub sprite: Arc<Sprite>,
}

pub struct Plates {
    font: Option<Font>,
    fallback: Font,
    stroke: u8,
    names: HashMap<(String, Rgb, i32), Arc<Sprite>>,
    plates: HashMap<(Look, Shape), Arc<Sprite>>,
}

impl Plates {
    pub fn new(font: Font, fallback: Font, stroke: u8) -> Self {
        Self {
            font: Some(font),
            ..Self::small(fallback, stroke)
        }
    }

    pub fn small(fallback: Font, stroke: u8) -> Self {
        Self {
            font: None,
            fallback,
            stroke,
            names: HashMap::new(),
            plates: HashMap::new(),
        }
    }

    fn name(&mut self, label: &str, color: Rgb, widest: Option<i32>) -> Arc<Sprite> {
        let key = (label.to_string(), color, widest.unwrap_or(i32::MAX));
        if self.names.len() >= CACHE_LIMIT {
            self.names.clear();
        }
        let (font, fallback, stroke) = (&self.font, &self.fallback, self.stroke);
        let drawn = || {
            let font = font.as_ref().filter(|font| font.covers(label));
            Arc::new(match font {
                Some(font) => render_plain_name(label, color, font, stroke, widest),
                None => small_name(label, color, fallback),
            })
        };
        self.names.entry(key).or_insert_with(drawn).clone()
    }

    pub fn place(
        &mut self,
        nickname: &str,
        look: &Look,
        (px, py): (f64, f64),
        (across, down): (f64, f64),
        clamp: bool,
    ) -> Option<Placed> {
        let icon = match (look.battle, look.trade) {
            (Some(_), _) => (BATTLE_SIZE, BATTLE_SIZE),
            (None, Some(_)) => TRADE_SIZE,
            _ => (0, 0),
        };
        let battle = look.battle.is_some();
        let mut look = look.clone();
        look.cap = Some(look.cap).filter(|cap| *cap < 6).unwrap_or(0);
        let nothing = nickname.is_empty() && look.cap == 0 && icon.0 == 0;
        if nothing || across.min(down) < 70.0 {
            return None;
        }
        look.label = if look.trade.is_some() && !battle {
            String::new()
        } else {
            nickname.chars().take(LONGEST_NAME).collect()
        };
        let unit = ((across / 256.0).round_ties_even() as i32).max(1);
        let named = !look.label.is_empty();
        let mut name = named.then(|| self.name(&look.label, look.color, None));
        let (name_width, name_height) = name.as_ref().map_or((0, 0), |name| {
            let below = if battle { 2 } else { 0 };
            (name.width as i32, name.height as i32 + below)
        });
        let badge = icon.1 * unit + name_height;
        let gap = if battle {
            ((2.0 * across / 256.0).round_ties_even() as i32).max(1)
        } else if badge > 0 {
            11 * unit
        } else {
            0
        };
        let mut width = name_width
            .min(across.round_ties_even() as i32)
            .max(icon.0 * unit);
        if battle {
            let room = (2.0 * px.min(1.0 - px) * across).floor() as i32;
            width = width.min(room).max(icon.0 * unit);
        }
        let height = badge + if look.cap > 0 { gap + 3 * unit } else { 0 };
        let mut x = px * across - f64::from(width) / 2.0;
        let mut y = py * down - f64::from(badge) - f64::from(gap);
        if (icon.0 > 0 && !battle) || clamp {
            x = x.min(across - f64::from(width)).max(0.0);
            y = y.min(down - f64::from(height)).max(0.0);
        } else if x < 0.0 || x + f64::from(width) > across || y < 0.0 {
            return None;
        }
        if name_width > width {
            name = Some(self.name(&look.label, look.color, Some(width)));
        }
        let shape = Shape {
            width,
            height,
            unit,
            badge,
            gap,
        };
        if self.plates.len() >= CACHE_LIMIT {
            self.plates.clear();
        }
        let drawn =
            |(look, shape): &(Look, Shape)| Arc::new(render_plate(look, *shape, name.as_deref()));
        let sprite = self.plates.entry((look, shape)).or_insert_with_key(drawn);
        Some(Placed {
            x: x.round_ties_even() as i32,
            y: y.round_ties_even() as i32,
            badge,
            sprite: sprite.clone(),
        })
    }
}

pub fn dot(sprite: &mut Sprite, spots: &[(i32, i32)], (x, y): (i32, i32), color: Rgb) {
    for (dx, dy) in spots {
        paint(sprite, x + dx, y + dy, color);
    }
}

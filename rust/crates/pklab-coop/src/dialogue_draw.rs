use crate::canvas::{fill, overlay, round, shade, stamp, write, Rgb};
use crate::dialogue::Content;
use crate::partner::{Screen, Sprite};
use crate::runtime::{Press, Zone};
use crate::text::{trim, wrap, Font, Lettering, Mode};

pub const DS_SIZE: (i32, i32) = (256, 192);
const INK: [Rgb; 2] = [[89, 81, 81], [162, 162, 170]];
const LIGHT: [Rgb; 2] = [[227, 227, 227], [138, 138, 138]];
const PAPER: Rgb = [251, 251, 251];
const BULLET: Rgb = [206, 120, 206];
const ARROW: Rgb = [82, 82, 90];
const BUTTON: Rgb = [80, 80, 80];
const KEY: Rgb = [56, 56, 56];
const FIELD_EDGES: [Rgb; 5] = [
    [41, 49, 49],
    [106, 139, 189],
    [106, 90, 115],
    [106, 90, 115],
    [222, 213, 222],
];
const PANEL_EDGES: [Rgb; 4] = [[195, 195, 195], [121, 121, 121], [56, 56, 56], [65, 65, 65]];
const CHOSEN_EDGES: [Rgb; 4] = [
    [106, 139, 189],
    [160, 190, 230],
    [40, 64, 104],
    [52, 84, 136],
];
const CORNERS: [&[i32]; 6] = [&[], &[1], &[1], &[2, 1], &[3, 1, 1], &[3, 2, 1]];
const FLOOR: [u8; 14] = [0, 97, 89, 81, 73, 65, 56, 48, 40, 32, 24, 16, 16, 8];
const LONGEST: usize = 2048;

struct Layout {
    top: i32,
    bottom: i32,
    text: (i32, i32),
    margin: i32,
    line: i32,
    foot: i32,
    spare: i32,
    row: i32,
    pad: i32,
    bullet: (i32, i32),
    label: (i32, i32),
    widest: i32,
    stacked: bool,
}

const LARGE: Layout = Layout {
    top: 4,
    bottom: 6,
    text: (12, 7),
    margin: 32,
    line: 15,
    foot: 13,
    spare: 24,
    row: 19,
    pad: 4,
    bullet: (8, 7),
    label: (15, 3),
    widest: 170,
    stacked: false,
};

const SMALL: Layout = Layout {
    top: 2,
    bottom: 2,
    text: (8, 13),
    margin: 18,
    line: 13,
    foot: 11,
    spare: 16,
    row: 17,
    pad: 1,
    bullet: (5, 6),
    label: (11, 11),
    widest: 150,
    stacked: true,
};

pub struct Fonts<T> {
    pub body: T,
    pub small: T,
    pub key: T,
}

impl Fonts<Font> {
    pub fn new(regular: &[&[u8]], bold: &[&[u8]]) -> Option<Self> {
        let fonts = Self {
            body: Font::new(regular, 11)?,
            small: Font::new(regular, 9)?,
            key: Font::new(bold, 8)?,
        };
        let letters: String = (' '..='ÿ').chain("œŒ’…▏₽✦×♂♀–—".chars()).collect();
        fonts.body.length(&letters);
        for (font, text) in [
            (&fonts.body, letters.as_str()),
            (&fonts.small, "Choisir Retour"),
            (&fonts.key, "AB"),
        ] {
            font.mask(text, Mode::Mono, 0);
        }
        Some(fonts)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawing {
    pub sprite: Sprite,
    pub zones: Vec<Zone>,
}

fn sheet((width, height): (i32, i32)) -> Sprite {
    Sprite::new(width.max(0) as usize, height.max(0) as usize)
}

fn clip(text: &str) -> &str {
    text.char_indices()
        .nth(LONGEST)
        .and_then(|(end, _)| text.get(..end))
        .unwrap_or(text)
}

pub fn dialogue_lines(
    content: &Content,
    limit: usize,
    width: f64,
    font: &impl Lettering,
) -> Vec<String> {
    let count = content.lines.len() + 1;
    let mut lines: Vec<String> = Vec::new();
    let paragraphs = std::iter::once(&content.subtitle).chain(&content.lines);
    for (index, text) in paragraphs.enumerate() {
        let text = clip(text);
        if lines.len() >= limit {
            if let Some(last) = lines.last_mut() {
                *last = trim(text, width, font);
            }
            continue;
        }
        let reserved = (count - index - 1).min(limit - 1);
        let available = limit.saturating_sub(lines.len() + reserved).max(1);
        let mut wrapped = wrap(text, width, font);
        if wrapped.len() > available {
            wrapped.truncate(available);
            if let Some(last) = wrapped.last_mut() {
                let short = trim(last, width - 8.0, font);
                *last = format!("{}…", short.strip_suffix('…').unwrap_or(&short));
            }
        }
        lines.extend(wrapped);
    }
    lines
}

fn field(sprite: &mut Sprite, [x0, y0, x1, y1]: [i32; 4]) {
    for (inset, color) in (0..).zip(FIELD_EDGES) {
        let corner = CORNERS.get((4 - inset).max(1) as usize).copied();
        let area = [x0 + inset, y0 + inset, x1 - inset, y1 - inset];
        round(sprite, area, corner.unwrap_or_default(), color);
    }
    fill(sprite, [x0 + 5, y0 + 5, x1 - 5, y1 - 5], [255; 3]);
}

fn header(sprite: &mut Sprite, [x0, y0, x1, y1]: [i32; 4]) {
    for (inset, color) in (0..).zip([[0; 3], [195; 3], PAPER]) {
        fill(
            sprite,
            [x0 + inset, y0 + inset, x1 - inset, y1 - inset],
            color,
        );
    }
}

fn panel(sprite: &mut Sprite, [x0, y0, x1, y1]: [i32; 4], chosen: bool) {
    let edges = if chosen { CHOSEN_EDGES } else { PANEL_EDGES };
    for (inset, color) in (0..).zip(edges) {
        let corner = CORNERS.get((5 - inset) as usize).copied();
        let area = [x0 + inset, y0 + inset, x1 - inset, y1 - inset];
        round(sprite, area, corner.unwrap_or_default(), color);
    }
}

fn arrow(sprite: &mut Sprite, x: i32, y: i32, color: Rgb, up: bool) {
    for (row, inset) in (0..).zip([0, 1, 2, 2, 3]) {
        let y = if up { y + 4 - row } else { y + row };
        fill(sprite, [x + inset, y, x + 7 - inset, y + 1], color);
    }
}

fn button(sprite: &mut Sprite, zones: &mut Vec<Zone>, x: i32, y: i32, press: Press) {
    round(sprite, [x, y, x + 14, y + 13], CORNERS[3], BUTTON);
    arrow(sprite, x + 4, y + 4, LIGHT[0], press == Press::Previous);
    zones.push(Zone {
        area: [x - 2, y - 2, x + 16, y + 15],
        press,
    });
}

fn key(sprite: &mut Sprite, x: i32, y: i32, label: &str, font: &impl Lettering) {
    for (row, inset) in (0..).zip([3, 2, 1, 0, 0, 0, 0, 0, 1, 2, 3]) {
        fill(
            sprite,
            [x + inset, y + row, x + 11 - inset, y + row + 1],
            KEY,
        );
    }
    for (row, inset) in (1..).zip([3, 2, 1, 1, 1, 1, 1, 2, 3]) {
        fill(
            sprite,
            [x + inset, y + row, x + 11 - inset, y + row + 1],
            [250; 3],
        );
    }
    let mask = font.mask(label, Mode::Mono, 0);
    stamp(sprite, &mask, x + 3, y + 3, KEY);
}

fn rows(sprite: &mut Sprite, content: &Content, font: &impl Lettering) -> Vec<Zone> {
    let mut zones = Vec::new();
    for (index, option) in content.rows.iter().enumerate() {
        let y = 32 + index as i32 * 30;
        panel(sprite, [14, y, 242, y + 26], index == content.selected);
        fill(sprite, [26, y + 11, 29, y + 14], BULLET);
        let label = trim(clip(option), 193.0, font);
        write(sprite, (34, y + 6), &label, font, LIGHT);
        zones.push(Zone {
            area: [14, y, 242, y + 26],
            press: Press::Choose(index),
        });
    }
    zones
}

pub fn draw_upper<T: Lettering>(content: &Content, fonts: &Fonts<T>) -> (Sprite, [i32; 4]) {
    let mut sprite = sheet(DS_SIZE);
    let lines = dialogue_lines(content, 4, 224.0, &fonts.body);
    let top = 176 - 15 * lines.len().max(2) as i32;
    let area = [2, top, 254, 190];
    field(&mut sprite, area);
    for (index, line) in (0..).zip(&lines) {
        write(
            &mut sprite,
            (12, top + 7 + index * 15),
            line,
            &fonts.body,
            INK,
        );
    }
    if content.rows.is_empty() {
        arrow(&mut sprite, 238, 178, ARROW, false);
    }
    (sprite, area)
}

pub fn draw_lower<T: Lettering>(content: &Content, fonts: &Fonts<T>) -> Drawing {
    let mut sprite = sheet(DS_SIZE);
    for y in 0..DS_SIZE.1 {
        let level = match y {
            0..168 => 195 + 24 * (y % 2) as u8,
            _ => FLOOR.get((y - 168) as usize).copied().unwrap_or(0),
        };
        fill(&mut sprite, [0, y, DS_SIZE.0, y + 1], [level; 3]);
    }
    header(&mut sprite, [2, 2, 254, 25]);
    let title = trim(clip(&content.title), 232.0, &fonts.body);
    write(&mut sprite, (10, 7), &title, &fonts.body, INK);
    let mut zones = rows(&mut sprite, content, &fonts.body);
    for (x, name, label) in [(14, "A", "Choisir"), (82, "B", "Retour")] {
        key(&mut sprite, x, 176, name, &fonts.key);
        write(&mut sprite, (x + 14, 175), label, &fonts.small, LIGHT);
    }
    let (before, after) = content.pages;
    if before {
        button(&mut sprite, &mut zones, 214, 174, Press::Previous);
    }
    if after {
        button(&mut sprite, &mut zones, 232, 174, Press::Next);
    }
    Drawing { sprite, zones }
}

fn line(
    sprite: &mut Sprite,
    (x, y): (i32, i32),
    text: &str,
    font: &impl Lettering,
    colors: [Rgb; 2],
    highest: Option<i32>,
) {
    let mask = font.mask(text, Mode::Mono, 0);
    let y = highest.map_or(y, |highest| (y - mask.top).max(highest));
    shade(sprite, &mask, (x, y), colors);
}

pub fn draw_dialogue<T: Lettering>(
    content: &Content,
    (width, height): (i32, i32),
    fonts: &Fonts<T>,
) -> (Drawing, [i32; 4]) {
    let small = width < DS_SIZE.0 || height < DS_SIZE.1;
    let layout = if small { SMALL } else { LARGE };
    let font = &fonts.body;
    let mut sprite = sheet((width, height));
    let menu_y = height - layout.bottom - 2 * layout.pad - layout.row * content.rows.len() as i32;
    let limit = ((menu_y - layout.spare) / layout.line).max(2) as usize;
    let lines = dialogue_lines(content, limit, f64::from(width - layout.margin), font);
    let count = lines.len().max(2) as i32;
    let bottom = layout.top + layout.line * count + layout.foot + 1;
    let area = [2, layout.top, width - 2, bottom];
    field(&mut sprite, area);
    for (index, text) in (0..).zip(&lines) {
        let at = (
            layout.text.0,
            layout.top + layout.text.1 + index * layout.line,
        );
        let highest = layout.stacked.then_some(layout.top + 5);
        line(&mut sprite, at, text, font, INK, highest);
    }
    let mut zones = Vec::new();
    if content.rows.is_empty() {
        arrow(&mut sprite, width - 18, bottom - 12, ARROW, false);
        return (Drawing { sprite, zones }, area);
    }
    let longest = content.rows.iter().map(|row| font.length(clip(row)));
    let longest = longest.fold(0.0, f64::max).min(1000.0) as i32;
    let menu_width = (longest + layout.label.0 + 19)
        .max(96)
        .min(layout.widest)
        .min(width - 24);
    let x = width - 4 - menu_width;
    for (index, option) in content.rows.iter().enumerate() {
        let y = menu_y + layout.pad + index as i32 * layout.row;
        let area = [x, y, width - 3, y + layout.row - 1];
        panel(&mut sprite, area, index == content.selected);
        let (left, top) = (x + layout.bullet.0, y + layout.bullet.1);
        fill(&mut sprite, [left, top, left + 3, top + 3], BULLET);
        let room = f64::from(menu_width - layout.label.0 - 7);
        let label = trim(clip(option), room, font);
        let at = (x + layout.label.0, y + layout.label.1);
        let highest = layout.stacked.then_some(y + 1);
        line(&mut sprite, at, &label, font, LIGHT, highest);
        zones.push(Zone {
            area,
            press: Press::Choose(index),
        });
    }
    let y = menu_y + layout.pad;
    let (before, after) = if layout.stacked {
        ((x - 17, y), (x - 17, height - layout.bottom - 14))
    } else {
        ((x - 34, y), (x - 17, y))
    };
    if content.pages.0 {
        button(&mut sprite, &mut zones, before.0, before.1, Press::Previous);
    }
    if content.pages.1 {
        button(&mut sprite, &mut zones, after.0, after.1, Press::Next);
    }
    (Drawing { sprite, zones }, area)
}

pub fn draw<T: Lettering>(content: &Content, size: (i32, i32), fonts: &Fonts<T>) -> Drawing {
    let (width, height) = DS_SIZE;
    if size != (width, 2 * height) {
        let (mut drawing, area) = draw_dialogue(content, size, fonts);
        let press = Press::Inert;
        drawing.zones.insert(0, Zone { area, press });
        return drawing;
    }
    let (mut sprite, area) = draw_upper(content, fonts);
    let mut lower = draw_lower(content, fonts);
    sprite.pixels.append(&mut lower.sprite.pixels);
    sprite.height += lower.sprite.height;
    let block = [0, height, width, 2 * height];
    let mut zones = vec![area, block]
        .into_iter()
        .map(|area| Zone {
            area,
            press: Press::Inert,
        })
        .collect::<Vec<_>>();
    zones.extend(lower.zones.into_iter().map(|zone| {
        let [x0, y0, x1, y1] = zone.area;
        Zone {
            area: [x0, y0 + height, x1, y1 + height],
            press: zone.press,
        }
    }));
    Drawing { sprite, zones }
}

pub struct DialogueView<T> {
    fonts: Fonts<T>,
    shown: Option<(Content, (i32, i32), Drawing)>,
}

impl<T: Lettering> DialogueView<T> {
    pub fn new(fonts: Fonts<T>) -> Self {
        Self { fonts, shown: None }
    }

    pub fn show(&mut self, screen: &mut Screen, content: &Content) -> &[Zone] {
        let size = (screen.width as i32, screen.height as i32);
        let kept = self.shown.take();
        let kept = kept.filter(|(shown, at, _)| *at == size && shown == content);
        let (_, _, drawing) = self.shown.insert(
            kept.unwrap_or_else(|| (content.clone(), size, draw(content, size, &self.fonts))),
        );
        overlay(screen, &drawing.sprite, 0, 0);
        &drawing.zones
    }
}

use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::FRAC_PI_8;
use std::sync::Arc;

use pklab_wire::unicode::is_space;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, HintingInstance, OutlinePen, SmoothMode, Target};
use skrifa::raw::tables::kern::SubtableKind;
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider};

const CURVE_STEPS: u32 = 12;
const FLAT: f64 = 0.25;
const SMOOTH_ROWS: i32 = 64;
const STROKE_ROWS: i32 = 16;
const CACHE_LIMIT: usize = 4096;

pub trait Lettering {
    fn length(&self, text: &str) -> f64;
    fn mask(&self, text: &str, mode: Mode, stroke: u8) -> Mask;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Mono,
    Smooth,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mask {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

#[derive(Default)]
struct Glyph {
    advance: i32,
    bounds: [i32; 4],
    start: i32,
    mask: Mask,
}

struct Face {
    data: Vec<u8>,
    mono: HintingInstance,
    smooth: HintingInstance,
}

type Key = (char, Mode, u8);

pub struct Font {
    faces: Vec<Face>,
    size: u16,
    glyphs: RefCell<HashMap<Key, Arc<Glyph>>>,
    pairs: RefCell<HashMap<(char, char), i32>>,
}

type Point = (f64, f64);
type Edge = (Point, Point);

#[derive(Default)]
struct Path {
    edges: Vec<Edge>,
    first: Point,
    last: Point,
    bounds: Option<[f64; 4]>,
    coarse: bool,
}

impl Path {
    fn reach(&mut self, (x, y): Point) {
        let [x0, y0, x1, y1] = self.bounds.unwrap_or([x, y, x, y]);
        self.bounds = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
    }

    fn line(&mut self, to: Point) {
        self.edges.push((self.last, to));
        self.last = to;
    }

    fn curve(&mut self, steps: u32, at: impl Fn(f64) -> Point) {
        for step in 1..=steps {
            self.line(at(f64::from(step) / f64::from(steps)));
        }
    }
}

fn point(x: f32, y: f32) -> Point {
    (f64::from(x), f64::from(y))
}

impl OutlinePen for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.first = point(x, y);
        self.last = self.first;
        self.reach(self.first);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.reach(point(x, y));
        self.line(point(x, y));
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (a, b, c) = (self.last, point(cx, cy), point(x, y));
        self.reach(b);
        self.reach(c);
        let mut bend = (a.0 - 2.0 * b.0 + c.0)
            .abs()
            .max((a.1 - 2.0 * b.1 + c.1).abs());
        let mut steps = if self.coarse { 1 } else { CURVE_STEPS };
        while self.coarse && bend > FLAT {
            bend /= 4.0;
            steps *= 2;
        }
        self.curve(steps, |t| {
            let (p, q, r) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            (p * a.0 + q * b.0 + r * c.0, p * a.1 + q * b.1 + r * c.1)
        });
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (a, b, c, d) = (self.last, point(cx0, cy0), point(cx1, cy1), point(x, y));
        for reached in [b, c, d] {
            self.reach(reached);
        }
        self.curve(CURVE_STEPS, |t| {
            let u = 1.0 - t;
            let (p, q, r, s) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            (
                p * a.0 + q * b.0 + r * c.0 + s * d.0,
                p * a.1 + q * b.1 + r * c.1 + s * d.1,
            )
        });
    }

    fn close(&mut self) {
        self.line(self.first);
    }
}

struct Span {
    low: f64,
    high: f64,
    turns: i32,
    ends: (usize, usize),
}

fn spans(edges: &[Edge], level: f64) -> Vec<Span> {
    let mut crossings: Vec<(f64, i32, usize)> = edges
        .iter()
        .enumerate()
        .filter(|(_, (a, b))| (a.1 <= level) != (b.1 <= level))
        .map(|(at, (a, b))| {
            let x = a.0 + (level - a.1) * (b.0 - a.0) / (b.1 - a.1);
            (x, if b.1 > a.1 { 1 } else { -1 }, at)
        })
        .collect();
    crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut turns = 0;
    let mut found = Vec::new();
    for (left, right) in crossings.iter().zip(crossings.iter().skip(1)) {
        turns += left.1;
        if turns != 0 {
            found.push(Span {
                low: left.0,
                high: right.0,
                turns: turns.abs(),
                ends: (left.2, right.2),
            });
        }
    }
    found
}

fn is_stub(edges: &[Edge], level: f64, span: &Span) -> bool {
    let (left, right) = span.ends;
    let wide = span.high - span.low >= 0.5;
    [(left, right), (right, left)]
        .into_iter()
        .any(|(from, to)| {
            let mut at = from;
            let mut reach: f64 = 0.0;
            for _ in 0..edges.len() {
                let Some((_, end)) = edges.get(at) else {
                    return false;
                };
                let next = at + 1;
                at = match edges.get(next) {
                    Some((start, _)) if start == end => next,
                    _ => edges
                        .iter()
                        .take(next)
                        .rposition(|(start, _)| start == end)
                        .unwrap_or(next),
                };
                let away = end.1 - level;
                if away * reach < 0.0 || away.abs() >= 1.0 {
                    return false;
                }
                reach = if away.abs() > reach.abs() {
                    away
                } else {
                    reach
                };
                if at == to {
                    return !(wide && reach.abs() >= 0.5);
                }
            }
            false
        })
}

fn round_reach(height: f64) -> Option<f64> {
    let corner = |step: u32| (f64::from(step) * FRAC_PI_8).sin_cos();
    (0..4)
        .map(|step| (corner(step), corner(step + 1)))
        .find_map(|((low, from), (high, to))| {
            (low..=high)
                .contains(&height)
                .then(|| from + (to - from) * (height - low) / (high - low))
        })
}

fn capsules(edges: &[Edge], level: f64, radius: f64) -> Vec<(f64, f64)> {
    let mut found = Vec::new();
    for &(a, b) in edges {
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for (x, y) in [a, b] {
            if let Some(reach) = round_reach((level - y).abs() / radius) {
                low = low.min(x - reach * radius);
                high = high.max(x + reach * radius);
            }
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dy);
        if length > 0.0 {
            let (nx, ny) = (-dy / length * radius, dx / length * radius);
            let corners = [
                (a.0 + nx, a.1 + ny),
                (b.0 + nx, b.1 + ny),
                (b.0 - nx, b.1 - ny),
                (a.0 - nx, a.1 - ny),
            ];
            for (p, q) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                if (p.1 <= level) != (q.1 <= level) {
                    let x = p.0 + (level - p.1) * (q.0 - p.0) / (q.1 - p.1);
                    low = low.min(x);
                    high = high.max(x);
                }
            }
        }
        if low < high {
            found.push((low, high));
        }
    }
    found
}

type Part = (f64, f64, f64);

fn union(mut parts: Vec<Part>, others: Vec<(f64, f64)>) -> Vec<Part> {
    parts.extend(others.into_iter().map(|(low, high)| (low, high, 1.0)));
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<Part> = Vec::new();
    for (low, high, _) in parts {
        match merged.last_mut() {
            Some(last) if low <= last.1 => last.1 = last.1.max(high),
            _ => merged.push((low, high, 1.0)),
        }
    }
    merged
}

impl Mask {
    fn new([x0, y0, x1, y1]: [i32; 4]) -> Self {
        let (width, height) = ((x1 - x0).max(0) as usize, (y1 - y0).max(0) as usize);
        Self {
            left: x0,
            top: y1,
            width,
            height,
            pixels: vec![0; width * height],
        }
    }

    fn cell(&mut self, x: i32, row: i32) -> Option<&mut u8> {
        let (x, row) = (usize::try_from(x).ok()?, usize::try_from(row).ok()?);
        if x >= self.width {
            return None;
        }
        self.pixels.get_mut(row * self.width + x)
    }

    pub fn get(&self, x: i32, row: i32) -> u8 {
        match (usize::try_from(x), usize::try_from(row)) {
            (Ok(x), Ok(row)) if x < self.width => {
                self.pixels.get(row * self.width + x).copied().unwrap_or(0)
            }
            _ => 0,
        }
    }

    fn smooth(&mut self, edges: &[Edge], stroke: u8) {
        let rows = if stroke > 0 { STROKE_ROWS } else { SMOOTH_ROWS };
        let mut line = vec![0.0; self.width];
        for row in 0..self.height {
            line.fill(0.0);
            for step in 0..rows {
                let depth = (f64::from(step) + 0.5) / f64::from(rows);
                let level = f64::from(self.top) - row as f64 - depth;
                let mut parts: Vec<_> = spans(edges, level)
                    .into_iter()
                    .map(|span| (span.low, span.high, f64::from(span.turns)))
                    .collect();
                if stroke > 0 {
                    parts = union(parts, capsules(edges, level, f64::from(stroke)));
                }
                for (low, high, weight) in parts {
                    let (low, high) = (low - f64::from(self.left), high - f64::from(self.left));
                    let first = low.floor().max(0.0) as usize;
                    for (x, value) in line.iter_mut().enumerate().skip(first) {
                        let covered = high.min(x as f64 + 1.0) - low.max(x as f64);
                        if covered <= 0.0 {
                            break;
                        }
                        *value += covered * weight;
                    }
                }
            }
            for (x, value) in line.iter().enumerate() {
                if let Some(cell) = self.cell(x as i32, row as i32) {
                    *cell = (value / f64::from(rows) * 256.0 + 1e-6).min(255.0) as u8;
                }
            }
        }
    }

    fn mono(&mut self, edges: &[Edge]) {
        let (left, top) = (f64::from(self.left), f64::from(self.top));
        for row in 0..self.height as i32 {
            let level = top - f64::from(row) - 0.5;
            for span in spans(edges, level) {
                let (low, high) = (span.low - left, span.high - left);
                if !self.fill(low, high, |x| (x, row)) && !is_stub(edges, level, &span) {
                    self.bridge(low, high, |x| (x, row));
                }
            }
        }
        let turned: Vec<_> = edges
            .iter()
            .map(|(a, b)| ((a.1, a.0), (b.1, b.0)))
            .collect();
        for x in 0..self.width as i32 {
            let level = left + f64::from(x) + 0.5;
            for span in spans(&turned, level) {
                let (low, high) = (top - span.high, top - span.low);
                let empty = (low - 0.5).ceil() > (high - 0.5).floor();
                if empty && !is_stub(&turned, level, &span) {
                    self.bridge(low, high, |row| (x, row));
                }
            }
        }
    }

    fn fill(&mut self, low: f64, high: f64, place: impl Fn(i32) -> (i32, i32)) -> bool {
        let (first, last) = ((low - 0.5).ceil() as i32, (high - 0.5).floor() as i32);
        for at in first..=last {
            let (x, row) = place(at);
            if let Some(cell) = self.cell(x, row) {
                *cell = 255;
            }
        }
        first <= last
    }

    fn bridge(&mut self, low: f64, high: f64, place: impl Fn(i32) -> (i32, i32)) {
        let before = (high - 0.5).floor() as i32;
        let near = [before, before + 1].map(&place);
        if near.iter().all(|&(x, row)| self.get(x, row) == 0) {
            let (x, row) = place(((low + high) / 2.0 - 1.0 / 128.0).floor() as i32);
            if let Some(cell) = self.cell(x, row) {
                *cell = 255;
            }
        }
    }

    fn add(&mut self, other: &Mask, shift: i32) {
        for row in 0..other.height as i32 {
            for x in 0..other.width as i32 {
                let value = u32::from(other.get(x, row));
                let (left, down) = (
                    other.left + shift - self.left + x,
                    self.top - other.top + row,
                );
                if let (1.., Some(cell)) = (value, self.cell(left, down)) {
                    let under = u32::from(*cell);
                    *cell = (under + ((255 - under) * value + 127) / 255).min(255) as u8;
                }
            }
        }
    }
}

fn grown([x0, y0, x1, y1]: [i32; 4], stroke: u8) -> [i32; 4] {
    let grow = i32::from(stroke);
    [x0 - grow, y0 - grow, x1 + grow, y1 + grow]
}

fn pixel(value: i32) -> i32 {
    (value + 32) >> 6
}

impl Face {
    fn new(data: &[u8], size: u16) -> Option<Self> {
        let font = FontRef::from_index(data, 0).ok()?;
        let outlines = font.outline_glyphs();
        let hinting = |target| {
            HintingInstance::new(
                &outlines,
                Size::new(f32::from(size)),
                LocationRef::default(),
                target,
            )
            .ok()
        };
        Some(Self {
            data: data.to_vec(),
            mono: hinting(Target::Mono)?,
            smooth: hinting(SmoothMode::Normal.into())?,
        })
    }

    fn id(&self, letter: char) -> Option<GlyphId> {
        let font = FontRef::from_index(&self.data, 0).ok()?;
        font.charmap().map(letter)
    }

    fn glyph(&self, id: GlyphId, mode: Mode, stroke: u8) -> Option<Glyph> {
        let font = FontRef::from_index(&self.data, 0).ok()?;
        let outline = font.outline_glyphs().get(id)?;
        let hinting = match mode {
            Mode::Mono => &self.mono,
            Mode::Smooth => &self.smooth,
        };
        let mut path = Path {
            coarse: mode == Mode::Smooth && stroke == 0,
            ..Path::default()
        };
        let metrics = outline
            .draw(DrawSettings::hinted(hinting, false), &mut path)
            .ok()?;
        let edge = |value: f64| value.clamp(-512.0, 512.0) as i32;
        let [x0, y0, x1, y1] = path.bounds.unwrap_or_default();
        let bounds = [
            edge(x0.floor()),
            edge(y0.floor()),
            edge(x1.ceil()),
            edge(y1.ceil()),
        ];
        let start = match mode {
            Mode::Mono => edge((x0 + 31.0 / 64.0).floor()),
            Mode::Smooth => bounds[0],
        };
        let mut mask = Mask::new(grown(bounds, stroke));
        match mode {
            Mode::Mono => mask.mono(&path.edges),
            Mode::Smooth => mask.smooth(&path.edges, stroke),
        }
        Some(Glyph {
            advance: (metrics.advance_width.unwrap_or(0.0) * 64.0).round() as i32,
            bounds,
            start,
            mask,
        })
    }

    fn kerning(&self, left: GlyphId, right: GlyphId, size: u16) -> Option<i32> {
        let font = FontRef::from_index(&self.data, 0).ok()?;
        let units = i32::from(font.head().ok()?.units_per_em()).max(1);
        let kern = font.kern().ok()?;
        let mut total = 0;
        for table in kern.subtables().flatten() {
            if let (true, Ok(kind)) = (table.is_horizontal(), table.kind()) {
                total += match kind {
                    SubtableKind::Format0(pairs) => pairs.kerning(left, right),
                    _ => None,
                }
                .unwrap_or(0);
            }
        }
        let size = i32::from(size);
        let scaled = f64::from(total) * f64::from(size) * 64.0 / f64::from(units);
        let damped = if size < 25 {
            scaled.round() * f64::from(size) / 25.0
        } else {
            scaled
        };
        Some(pixel(damped.round() as i32))
    }
}

impl Font {
    pub fn new(files: &[&[u8]], size: u16) -> Option<Self> {
        let faces: Vec<_> = files
            .iter()
            .filter_map(|data| Face::new(data, size))
            .collect();
        (!faces.is_empty()).then(|| Self {
            faces,
            size,
            glyphs: RefCell::default(),
            pairs: RefCell::default(),
        })
    }

    pub fn covers(&self, label: &str) -> bool {
        label
            .chars()
            .all(|c| is_space(c) || self.faces.iter().any(|face| face.id(c).is_some()))
    }

    fn face(&self, letter: char) -> Option<(usize, GlyphId)> {
        self.faces
            .iter()
            .enumerate()
            .find_map(|(index, face)| Some((index, face.id(letter)?)))
    }

    fn glyph(&self, letter: char, mode: Mode, stroke: u8) -> Arc<Glyph> {
        let key = (letter, mode, stroke);
        if let Some(found) = self.glyphs.borrow().get(&key) {
            return found.clone();
        }
        let (face, id) = self.face(letter).unwrap_or((0, GlyphId::new(0)));
        let drawn = self
            .faces
            .get(face)
            .and_then(|face| face.glyph(id, mode, stroke));
        let glyph = Arc::new(drawn.unwrap_or_default());
        let mut glyphs = self.glyphs.borrow_mut();
        if glyphs.len() >= CACHE_LIMIT {
            glyphs.clear();
        }
        glyphs.insert(key, glyph.clone());
        glyph
    }

    fn pair(&self, left: char, right: char) -> i32 {
        if let Some(found) = self.pairs.borrow().get(&(left, right)) {
            return *found;
        }
        let found = self.measured(left, right);
        let mut pairs = self.pairs.borrow_mut();
        if pairs.len() >= CACHE_LIMIT {
            pairs.clear();
        }
        pairs.insert((left, right), found);
        found
    }

    fn measured(&self, left: char, right: char) -> i32 {
        match (self.face(left), self.face(right)) {
            (Some((face, left)), Some((other, right))) if face == other => self
                .faces
                .get(face)
                .and_then(|face| face.kerning(left, right, self.size))
                .unwrap_or(0),
            _ => 0,
        }
    }

    fn advance(&self, letter: char, next: Option<char>, mode: Mode) -> i32 {
        self.glyph(letter, mode, 0).advance + next.map_or(0, |next| self.pair(letter, next))
    }
}

impl Lettering for Font {
    fn length(&self, text: &str) -> f64 {
        let mut letters = text.chars().peekable();
        let mut total = 0;
        while let Some(letter) = letters.next() {
            total += self.advance(letter, letters.peek().copied(), Mode::Smooth);
        }
        f64::from(total) / 64.0
    }

    fn mask(&self, text: &str, mode: Mode, stroke: u8) -> Mask {
        let letters: Vec<char> = text.chars().collect();
        let mut pen = 0;
        let mut placed = Vec::with_capacity(letters.len());
        let mut area = [0; 4];
        let mut start = 0;
        for (index, &letter) in letters.iter().enumerate() {
            let at = pixel(pen);
            pen += self.advance(letter, letters.get(index + 1).copied(), mode);
            let glyph = self.glyph(letter, mode, 0);
            let [x0, y0, x1, y1] = glyph.bounds;
            start = start.min(at + glyph.start);
            let [a, b, c, d] = area;
            area = [
                a.min(at + x0),
                b.min(y0),
                c.max(at + x1).max(pixel(pen)),
                d.max(y1),
            ];
            placed.push((at, self.glyph(letter, mode, stroke)));
        }
        let mut mask = Mask::new(grown(area, stroke));
        let slip = area[0] - start;
        for (at, glyph) in placed {
            mask.add(&glyph.mask, at + slip);
        }
        mask
    }
}

pub fn trim(text: &str, width: f64, font: &impl Lettering) -> String {
    if font.length(text) <= width {
        return text.to_string();
    }
    let mut kept = String::new();
    for letter in text.chars() {
        kept.push(letter);
        if font.length(&format!("{kept}…")) > width {
            kept.pop();
            break;
        }
    }
    format!("{}…", kept.trim_end_matches(is_space))
}

pub fn wrap(text: &str, width: f64, font: &impl Lettering) -> Vec<String> {
    let mut output = Vec::new();
    let mut line = String::new();
    for word in text.split(is_space).filter(|word| !word.is_empty()) {
        let mut word = word;
        if !line.is_empty() && font.length(&format!("{line} {word}")) > width {
            output.push(std::mem::take(&mut line));
        }
        while !word.is_empty() && font.length(word) > width {
            let mut ends = word.char_indices().map(|(at, _)| at).skip(1).peekable();
            let mut end = ends.next().unwrap_or(word.len());
            while end < word.len() {
                let next = ends.next().unwrap_or(word.len());
                if font.length(&word[..next]) > width {
                    break;
                }
                end = next;
            }
            output.push(word[..end].to_string());
            word = &word[end..];
        }
        if line.is_empty() {
            line = word.to_string();
        } else {
            line = format!("{line} {word}");
        }
    }
    output.push(line);
    output
}

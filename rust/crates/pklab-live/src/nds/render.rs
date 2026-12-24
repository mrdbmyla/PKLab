use super::nitro::{color, triangles, Color, Model, Texture, Textures, Triangle};
use crate::maps::png;

pub const TILE: usize = 16;
pub const CELL: usize = 32;
const FAR: f64 = -1e9;
const DRAWN: f64 = -1e8;
const EDGE: f64 = -1e-6;
const FLAT: f64 = 1e-6;
const NEAR: f64 = 1e-4;
const DIMMED: f64 = 0.45;

pub type Crop = [usize; 4];

pub struct Canvas {
    width: usize,
    height: usize,
    colors: Vec<[f64; 3]>,
    depths: Vec<f64>,
}

fn wrap(value: f64, size: usize, repeat: bool, flip: bool) -> usize {
    let (value, size) = (value.floor() as i64, size as i64);
    let wrapped = if !repeat {
        value.clamp(0, size - 1)
    } else if flip {
        let turn = value.rem_euclid(2 * size);
        if turn >= size {
            2 * size - 1 - turn
        } else {
            turn
        }
    } else {
        value.rem_euclid(size)
    };
    wrapped as usize
}

fn mixed([a, b, c]: [f64; 3], [x, y, z]: [f64; 3]) -> f64 {
    a * x + b * y + c * z
}

fn span(values: [f64; 3], size: usize) -> Option<std::ops::RangeInclusive<usize>> {
    let [a, b, c] = values;
    let first = (a.min(b).min(c).floor() as i64).max(0);
    let last = (a.max(b).max(c).ceil() as i64).min(size as i64 - 1);
    (first <= last).then_some(first as usize..=last as usize)
}

struct Paint<'a> {
    texture: Option<&'a Texture>,
    wrapping: u32,
    ambient: Color,
}

impl Paint<'_> {
    fn at(&self, weights: [f64; 3], triangle: &Triangle) -> Option<[f64; 3]> {
        let of = |read: &dyn Fn(usize) -> f64| mixed(weights, [read(0), read(1), read(2)]);
        let vertex = |i: usize| triangle.get(i);
        let shade = [0, 1, 2].map(|channel: usize| {
            let value = |i: usize| {
                let color = vertex(i).and_then(|vertex| vertex.color);
                let color = color.unwrap_or(self.ambient);
                f64::from(color.get(channel).copied().unwrap_or_default())
            };
            of(&value) / 255.0
        });
        let Some(texture) = self.texture else {
            return Some(shade.map(|value| 255.0 * value));
        };
        let texel = |axis: usize| {
            let value = |i: usize| vertex(i).and_then(|v| v.texel.get(axis).copied());
            of(&|i| value(i).unwrap_or_default())
        };
        let on = |bit: u32| self.wrapping & 1 << bit != 0;
        let x = wrap(texel(0), texture.width, on(16), on(18));
        let y = wrap(texel(1), texture.height, on(17), on(19));
        let [r, g, b, alpha] = *texture.pixels.get(y * texture.width + x)?;
        let [red, green, blue] = shade;
        let shown = [
            f64::from(r) * red,
            f64::from(g) * green,
            f64::from(b) * blue,
        ];
        (alpha >= 128).then_some(shown)
    }
}

pub type Place<'a> = &'a dyn Fn(f64, f64) -> (f64, f64);
pub type Height<'a> = &'a dyn Fn(f64) -> f64;

impl Canvas {
    pub fn new(columns: usize, lines: usize) -> Self {
        let (width, height) = (columns * CELL * TILE, lines * CELL * TILE);
        Self {
            width,
            height,
            colors: vec![[0.0; 3]; width * height],
            depths: vec![FAR; width * height],
        }
    }

    pub fn draw(
        &mut self,
        model: &Model,
        textures: &[Option<&Textures>],
        place: Place,
        height: Height,
    ) -> Option<()> {
        for part in model.parts() {
            let (material, list) = part?;
            let name = material.texture.as_str();
            let mut owners = textures.iter().flatten();
            let owner = owners.find(|textures| !name.is_empty() && textures.has(name));
            let texture = match owner {
                Some(owner) => Some(owner.decode(name, &material.palette)?),
                None => None,
            };
            let paint = Paint {
                texture: texture.as_deref(),
                wrapping: material.wrapping,
                ambient: color(material.ambient),
            };
            for triangle in triangles(list)? {
                self.triangle(&triangle, &paint, place, height);
            }
        }
        Some(())
    }

    fn triangle(&mut self, triangle: &Triangle, paint: &Paint, place: Place, height: Height) {
        let corners = triangle.map(|vertex| {
            let [x, _, z] = vertex.at;
            place(x, z)
        });
        let heights = triangle.map(|vertex| {
            let [_, y, _] = vertex.at;
            height(y)
        });
        let [(x0, y0), (x1, y1), (x2, y2)] = corners;
        let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
        if area.abs() < FLAT {
            return;
        }
        let columns = span([x0, x1, x2], self.width);
        let lines = span([y0, y1, y2], self.height);
        let (Some(columns), Some(lines)) = (columns, lines) else {
            return;
        };
        for line in lines {
            let y = line as f64 + 0.5;
            for column in columns.clone() {
                let x = column as f64 + 0.5;
                let first = ((x1 - x) * (y2 - y) - (x2 - x) * (y1 - y)) / area;
                let second = ((x2 - x) * (y0 - y) - (x0 - x) * (y2 - y)) / area;
                let weights = [first, second, 1.0 - first - second];
                if !weights.iter().all(|weight| *weight >= EDGE) {
                    continue;
                }
                let depth = mixed(weights, heights);
                let at = line * self.width + column;
                let Some(known) = self.depths.get_mut(at).filter(|z| depth >= **z - NEAR) else {
                    continue;
                };
                let Some(shown) = paint.at(weights, triangle) else {
                    continue;
                };
                *known = depth;
                if let Some(pixel) = self.colors.get_mut(at) {
                    *pixel = shown;
                }
            }
        }
    }

    pub fn dim(&mut self, column: usize, line: usize) {
        let side = CELL * TILE;
        let lines = self.colors.chunks_mut(self.width.max(1));
        for line in lines.skip(line * side).take(side) {
            for value in line.iter_mut().skip(column * side).take(side).flatten() {
                *value *= DIMMED;
            }
        }
    }

    pub fn finish(&self) -> Result<(Vec<u8>, Crop), String> {
        let width = self.width.max(1);
        let is_drawn = |depth: &f64| *depth > DRAWN;
        let lines: Vec<usize> = (0..self.height)
            .zip(self.depths.chunks(width))
            .filter(|(_, line)| line.iter().any(is_drawn))
            .map(|(i, _)| i)
            .collect();
        let columns: Vec<usize> = (0..self.width)
            .filter(|i| self.depths.iter().skip(*i).step_by(width).any(is_drawn))
            .collect();
        let limits = |drawn: &[usize], size: usize| match drawn {
            [first, .., last] => (first / TILE, last / TILE + 1),
            [only] => (only / TILE, only / TILE + 1),
            [] => (0, size / TILE),
        };
        let (left, right) = limits(&columns, self.width);
        let (top, bottom) = limits(&lines, self.height);
        let shown = self.colors.chunks(width).skip(top * TILE);
        let shown = shown.take((bottom - top) * TILE).flat_map(|line| {
            line.iter()
                .skip(left * TILE)
                .take((right - left) * TILE)
                .flatten()
        });
        let pixels: Vec<u8> = shown.map(|value| value.clamp(0.0, 255.0) as u8).collect();
        let crop = [left, top, right - left, bottom - top];
        Ok((png((right - left) * TILE, &pixels)?, crop))
    }
}

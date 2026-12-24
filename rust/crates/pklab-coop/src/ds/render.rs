use super::nitro::{Color, Texture, Triangle};

const FAR: f64 = -1e9;
const DRAWN: f64 = -1e8;
const EDGE: f64 = -1e-6;
const FLAT: f64 = 1e-6;
const NEAR: f64 = 1e-4;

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

fn span([a, b, c]: [f64; 3], size: usize) -> Option<std::ops::RangeInclusive<usize>> {
    let first = (a.min(b).min(c).floor() as i64).max(0);
    let last = (a.max(b).max(c).ceil() as i64).min(size as i64 - 1);
    (first <= last).then_some(first as usize..=last as usize)
}

pub struct Paint<'a> {
    pub texture: Option<&'a Texture>,
    pub wrapping: u32,
    pub ambient: Color,
}

impl Paint<'_> {
    fn at(&self, weights: [f64; 3], triangle: &Triangle) -> Option<[f64; 3]> {
        let vertices = triangle.map(|vertex| vertex.color.unwrap_or(self.ambient));
        let shade = [0, 1, 2].map(|channel: usize| {
            let values = vertices.map(|color| color.get(channel).copied().unwrap_or_default());
            mixed(weights, values.map(f64::from)) / 255.0
        });
        let Some(texture) = self.texture else {
            return Some(shade.map(|value| 255.0 * value));
        };
        let on = |bit: u32| self.wrapping & 1 << bit != 0;
        let across = triangle.map(|vertex| vertex.texel).map(|[s, _]| s);
        let down = triangle.map(|vertex| vertex.texel).map(|[_, t]| t);
        let x = wrap(mixed(weights, across), texture.width, on(16), on(18));
        let y = wrap(mixed(weights, down), texture.height, on(17), on(19));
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

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            colors: vec![[0.0; 3]; width * height],
            depths: vec![FAR; width * height],
        }
    }

    pub fn triangle(&mut self, triangle: &Triangle, paint: &Paint, corners: [(f64, f64, f64); 3]) {
        let [(x0, y0, _), (x1, y1, _), (x2, y2, _)] = corners;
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
                let depth = mixed(weights, corners.map(|(_, _, height)| height));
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

    pub fn pixels(&self) -> Vec<[u8; 4]> {
        let drawn = self.colors.iter().zip(&self.depths);
        let pixel = |(color, depth): (&[f64; 3], &f64)| {
            let [r, g, b] = color.map(|value| value.clamp(0.0, 255.0) as u8);
            [r, g, b, if *depth > DRAWN { 255 } else { 0 }]
        };
        drawn.map(pixel).collect()
    }
}

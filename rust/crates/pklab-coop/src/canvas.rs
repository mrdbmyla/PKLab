use crate::partner::{Screen, Sprite};
use crate::text::{Lettering, Mask, Mode};

pub type Rgb = [u8; 3];

pub fn paint(sprite: &mut Sprite, x: i32, y: i32, [r, g, b]: Rgb) {
    if let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) {
        sprite.set(x, y, [r, g, b, 255]);
    }
}

pub fn fill(sprite: &mut Sprite, [x0, y0, x1, y1]: [i32; 4], color: Rgb) {
    let (width, height) = (sprite.width as i32, sprite.height as i32);
    for y in y0.max(0)..y1.min(height) {
        for x in x0.max(0)..x1.min(width) {
            paint(sprite, x, y, color);
        }
    }
}

pub fn round(sprite: &mut Sprite, [x0, y0, x1, y1]: [i32; 4], corner: &[i32], color: Rgb) {
    for y in y0..y1 {
        let depth = usize::try_from((y - y0).min(y1 - 1 - y)).unwrap_or(0);
        let inset = corner.get(depth).copied().unwrap_or(0);
        fill(sprite, [x0 + inset, y, x1 - inset, y + 1], color);
    }
}

pub fn stamp(sprite: &mut Sprite, mask: &Mask, x: i32, y: i32, color: Rgb) {
    for row in 0..mask.height as i32 {
        for column in 0..mask.width as i32 {
            if mask.get(column, row) > 127 {
                paint(sprite, x + mask.left + column, y + row, color);
            }
        }
    }
}

pub fn write(
    sprite: &mut Sprite,
    (x, y): (i32, i32),
    text: &str,
    font: &impl Lettering,
    [ink, shadow]: [Rgb; 2],
) {
    shade(
        sprite,
        &font.mask(text, Mode::Mono, 0),
        (x, y),
        [ink, shadow],
    );
}

pub fn shade(sprite: &mut Sprite, mask: &Mask, (x, y): (i32, i32), [ink, shadow]: [Rgb; 2]) {
    for (dx, dy) in [(1, 0), (0, 1), (1, 1)] {
        stamp(sprite, mask, x + dx, y + dy, shadow);
    }
    stamp(sprite, mask, x, y, ink);
}

pub fn overlay(screen: &mut Screen, sprite: &Sprite, x: i32, y: i32) {
    let rows = sprite.pixels.chunks_exact(sprite.width.max(1));
    for (row, pixels) in rows.enumerate() {
        let at = usize::try_from(y + row as i32).ok();
        let inside = x >= 0 && x as usize + sprite.width <= screen.width;
        let line = at
            .filter(|at| inside && *at < screen.height)
            .map(|at| at * screen.width + x as usize)
            .and_then(|start| screen.pixels.get_mut(start..start + sprite.width));
        let Some(line) = line else {
            for (column, color) in pixels.iter().enumerate() {
                screen.blend(x + column as i32, y + row as i32, *color);
            }
            continue;
        };
        for (under, color) in line.iter_mut().zip(pixels) {
            match color[3] {
                0 => {}
                255 => *under = u32::from_le_bytes(*color),
                _ => *under = mixed(*under, *color),
            }
        }
    }
}

fn mixed(under: u32, color: [u8; 4]) -> u32 {
    let mut pixel = [under];
    let mut screen = Screen {
        width: 1,
        height: 1,
        pixels: &mut pixel,
    };
    screen.blend(0, 0, color);
    let [pixel] = pixel;
    pixel
}

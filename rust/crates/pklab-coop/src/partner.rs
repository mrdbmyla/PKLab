#[derive(Clone, Debug, Default, PartialEq)]
pub struct Partner {
    pub peer: String,
    pub nickname: String,
    pub here: bool,
    pub at: Option<(i32, i32)>,
    pub battle: bool,
    pub color: Option<String>,
    pub look: u16,
    pub face: u8,
    pub gait: u8,
    pub invited: Option<u8>,
}

pub struct Screen<'a> {
    pub width: usize,
    pub height: usize,
    pub pixels: &'a mut [u32],
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sprite {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
}

impl Sprite {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0; 4]; width * height],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> [u8; 4] {
        if x < self.width {
            self.pixels.get(y * self.width + x).copied()
        } else {
            None
        }
        .unwrap_or_default()
    }

    pub fn set(&mut self, x: usize, y: usize, color: [u8; 4]) {
        if x < self.width {
            if let Some(pixel) = self.pixels.get_mut(y * self.width + x) {
                *pixel = color;
            }
        }
    }
}

impl Screen<'_> {
    pub fn blend(&mut self, x: i32, y: i32, [r, g, b, a]: [u8; 4]) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };
        if a == 0 || x >= self.width || y >= self.height {
            return;
        }
        let Some(pixel) = self.pixels.get_mut(y * self.width + x) else {
            return;
        };
        let under = pixel.to_le_bytes();
        let mix = |over: u8, under: u8| {
            let (over, under, a) = (u32::from(over), u32::from(under), u32::from(a));
            ((over * a + under * (255 - a) + 127) / 255) as u8
        };
        *pixel = u32::from_le_bytes([mix(r, under[0]), mix(g, under[1]), mix(b, under[2]), 255]);
    }

    pub fn draw(&mut self, sprite: &Sprite, x: i32, y: i32) {
        for (i, color) in sprite.pixels.iter().enumerate() {
            let (dx, dy) = (i % sprite.width.max(1), i / sprite.width.max(1));
            self.blend(x + dx as i32, y + dy as i32, *color);
        }
    }
}

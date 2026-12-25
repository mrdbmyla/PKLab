use crate::app::held;
use image_webp::{ColorType as WebColor, WebPEncoder};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use pklab_coop::partner::Screen;
use pklab_play::Image;
use pklab_wire::video::VIDEO_LIMIT;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

const PATIENCE: Duration = Duration::from_millis(50);
const SMALLEST: u32 = 16;
const FLAT: u8 = 6;
const QUALITIES: [(u8, SamplingFactor); 5] = [
    (95, SamplingFactor::R_4_4_4),
    (87, SamplingFactor::R_4_4_4),
    (80, SamplingFactor::R_4_2_0),
    (65, SamplingFactor::R_4_2_0),
    (45, SamplingFactor::R_4_2_0),
];

#[derive(Default)]
pub struct Lens {
    wanted: AtomicBool,
    shot: Mutex<Arc<Image>>,
    ready: Condvar,
}

impl Lens {
    pub fn film(&self, screen: &Screen) {
        if !self.wanted.swap(false, Ordering::Relaxed) {
            return;
        }
        let mut shot = held(&self.shot);
        *shot = Arc::new(Image {
            number: shot.number + 1,
            width: screen.width as u32,
            height: screen.height as u32,
            pixels: screen.pixels.to_vec(),
        });
        self.ready.notify_all();
    }

    pub fn look(&self) -> Arc<Image> {
        let shot = held(&self.shot);
        let known = shot.number;
        self.wanted.store(true, Ordering::Relaxed);
        let waited = self
            .ready
            .wait_timeout_while(shot, PATIENCE, |shot| shot.number == known);
        Arc::clone(&waited.unwrap_or_else(PoisonError::into_inner).0)
    }
}

#[derive(Default)]
struct Sent {
    quality: usize,
    last: Option<(u64, bool)>,
}

#[derive(Default)]
pub struct Darkroom(Mutex<Sent>);

impl Darkroom {
    pub fn develop(&self, image: &Image, lossless: bool, restarted: bool) -> Option<Vec<u8>> {
        let mut sent = held(&self.0);
        if restarted {
            *sent = Sent::default();
        }
        let now = Some((image.number, lossless));
        if sent.last == now {
            return None;
        }
        sent.last = now;
        encode(image, lossless, &mut sent.quality)
    }
}

fn is_flat(colors: &[u8]) -> bool {
    (0..3).all(|channel| {
        let values = || colors.iter().skip(channel).step_by(3);
        let (low, high) = (values().min(), values().max());
        low.zip(high).is_none_or(|(low, high)| high - low < FLAT)
    })
}

fn encode(image: &Image, lossless: bool, quality: &mut usize) -> Option<Vec<u8>> {
    let (width, height) = (image.width, image.height);
    if width.min(height) < SMALLEST || image.pixels.len() != (width * height) as usize {
        return None;
    }
    let pixels = image.pixels.iter().flat_map(|pixel| {
        let [red, green, blue, _] = pixel.to_le_bytes();
        [red, green, blue]
    });
    let colors: Vec<u8> = pixels.collect();
    if is_flat(&colors) {
        return None;
    }
    if lossless {
        let mut out = vec![];
        let done = WebPEncoder::new(&mut out).encode(&colors, width, height, WebColor::Rgb8);
        if done.is_ok() && out.len() <= VIDEO_LIMIT {
            return Some(out);
        }
    }
    let (width, height) = (width.try_into().ok()?, height.try_into().ok()?);
    for (index, (level, sampling)) in QUALITIES.iter().enumerate().skip(*quality) {
        let mut out = vec![];
        let mut encoder = Encoder::new(&mut out, *level);
        encoder.set_sampling_factor(*sampling);
        encoder
            .encode(&colors, width, height, ColorType::Rgb)
            .ok()?;
        if out.len() <= VIDEO_LIMIT {
            *quality = index;
            return Some(out);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use pklab_wire::video::video_frame_valid;

    fn image(number: u64, color: impl Fn(u32) -> u32) -> Image {
        Image {
            number,
            width: 256,
            height: 384,
            pixels: (0..256 * 384).map(color).collect(),
        }
    }

    fn noise(at: u32) -> u32 {
        at.wrapping_mul(2_654_435_761).rotate_left(at % 31) | 0xFF00_0000
    }

    #[test]
    fn the_relay_accepts_every_picture_even_the_heaviest() {
        for lossless in [true, false] {
            let room = Darkroom::default();
            let drawn = image(1, |at| 0xFF00_0000 | (at % 7) << 5 | (at / 900) << 12);
            let light = room.develop(&drawn, lossless, true).unwrap();
            assert_eq!(light.starts_with(b"RIFF"), lossless);
            let heavy = room.develop(&image(2, noise), lossless, false).unwrap();
            for frame in [light, heavy] {
                assert!(video_frame_valid(&frame) && frame.len() <= VIDEO_LIMIT);
            }
        }
    }

    #[test]
    fn an_exact_picture_keeps_its_colors() {
        let drawn = image(1, |at| 0xFF00_0000 | (at % 200) | (at / 700) << 9);
        let frame = Darkroom::default().develop(&drawn, true, true).unwrap();
        let mut reader = image_webp::WebPDecoder::new(std::io::Cursor::new(&frame)).unwrap();
        let mut colors = vec![0; reader.output_buffer_size().unwrap()];
        reader.read_image(&mut colors).unwrap();
        let wanted = drawn.pixels.iter().flat_map(|pixel| {
            let [red, green, blue, _] = pixel.to_le_bytes();
            [red, green, blue]
        });
        assert!(colors.into_iter().eq(wanted));
    }

    #[test]
    fn a_blank_or_known_picture_is_not_sent_but_a_new_viewer_gets_the_last_one() {
        let room = Darkroom::default();
        let blank = image(1, |_| 0xFF10_2030);
        assert!(room.develop(&blank, true, true).is_none());
        let drawn = image(2, |at| 0xFF00_0000 | (at % 90));
        assert!(room.develop(&drawn, true, false).is_some());
        assert!(room.develop(&drawn, true, false).is_none());
        assert!(room.develop(&drawn, true, true).is_some());
        assert!(room.develop(&Image::default(), true, true).is_none());
    }

    #[test]
    fn the_game_copies_its_picture_only_when_asked() {
        let lens = Lens::default();
        let mut pixels = vec![7; 32 * 32];
        let mut film = |lens: &Lens| {
            lens.film(&Screen {
                width: 32,
                height: 32,
                pixels: &mut pixels,
            });
        };
        film(&lens);
        assert_eq!(lens.look().number, 0);
        film(&lens);
        film(&lens);
        assert_eq!(lens.look().number, 1);
    }
}

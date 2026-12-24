use super::Steps;
use crate::partner::{Screen, Sprite};

const SIDE: usize = 32;
const SHIFT: usize = 3;
const AREA: usize = SIDE + 2 * SHIFT;
const WIDTH: i64 = 256;
const HEIGHT: i64 = 192;
const DARK: u32 = 90;
const WORST: f64 = 40.0;
const GRAIN: f32 = 0.02;

type Dot = (usize, [i32; 3]);

pub struct Tint {
    looks: Vec<Vec<Dot>>,
    pub gain: Option<[f32; 3]>,
    pub error: Option<f64>,
    check_at: f64,
    levels: Option<Vec<[u8; 3]>>,
}

struct Fit {
    error: f64,
    gain: [f64; 3],
}

fn dots(stand: &Sprite) -> Vec<Dot> {
    let solid = |(i, [r, g, b, a]): (usize, &[u8; 4])| {
        let is_bright = [r, g, b].map(|value| u32::from(*value)).iter().sum::<u32>() >= DARK;
        let at = i / SIDE * AREA + i % SIDE;
        (*a == 255 && is_bright).then(|| (at, [*r, *g, *b].map(i32::from)))
    };
    stand.pixels.iter().enumerate().filter_map(solid).collect()
}

fn fit(look: &[Dot], window: &[[i32; 3]]) -> Fit {
    let mut sums = [[0_i32; 3]; 3];
    for (at, color) in look {
        let Some(shown) = window.get(*at) else {
            continue;
        };
        for ((color, shown), [cross, power, seen]) in color.iter().zip(shown).zip(&mut sums) {
            *cross += color * shown;
            *power += color * color;
            *seen += shown * shown;
        }
    }
    let mut error = 0.0;
    let gain = sums.map(|sums| {
        let [cross, power, seen] = sums.map(f64::from);
        let gain = (cross / power.max(1.0)).clamp(0.3, 1.2);
        error += seen - 2.0 * gain * cross + gain * gain * power;
        gain
    });
    Fit {
        error: error / (look.len() as f64).max(1.0),
        gain,
    }
}

impl Tint {
    pub fn new(walk: &[Steps]) -> Self {
        let genders = [walk.first(), walk.get(3)];
        let steps = genders.into_iter().flatten().flatten();
        Self {
            looks: steps.map(|[stand, ..]| dots(stand)).collect(),
            gain: None,
            error: None,
            check_at: 0.0,
            levels: None,
        }
    }

    pub fn measure(&mut self, now: f64, screen: &Screen, origin: (f64, f64)) {
        if now < self.check_at {
            return;
        }
        self.check_at = now + if self.gain.is_none() { 1.5 } else { 3.0 };
        let start = |value: f64| (value.round_ties_even() as i64).saturating_sub(SHIFT as i64);
        let (left, top) = (start(origin.0), start(origin.1));
        let last = AREA as i64;
        if !(0..=WIDTH - last).contains(&left) || !(0..=HEIGHT - last).contains(&top) {
            return;
        }
        let lines = screen.pixels.chunks(screen.width.max(1));
        let area: Vec<[i32; 3]> = lines
            .skip(top as usize)
            .take(AREA)
            .flat_map(|line| line.iter().skip(left as usize).take(AREA))
            .map(|pixel| {
                let [r, g, b, _] = pixel.to_le_bytes().map(i32::from);
                [r, g, b]
            })
            .collect();
        let side = 2 * SHIFT + 1;
        let starts = (0..side * side).map(|i| i / side * AREA + i % side);
        let windows: Vec<&[[i32; 3]]> = starts.filter_map(|at| area.get(at..)).collect();
        let looks = self.looks.iter();
        let fits = looks.flat_map(|look| windows.iter().map(|window| fit(look, window)));
        if let Some(best) = fits.min_by(|a, b| a.error.total_cmp(&b.error)) {
            self.accept(&best);
        }
    }

    fn accept(&mut self, best: &Fit) {
        let error = best.error.max(0.0).sqrt();
        self.error = Some(error);
        if error > WORST {
            return;
        }
        let grains = best
            .gain
            .map(|gain| (gain as f32 / GRAIN).round_ties_even());
        let gain = grains.map(|grains| grains * GRAIN);
        let least = gain.into_iter().fold(f32::MAX, f32::min);
        let most = gain.into_iter().fold(0.0, f32::max);
        if least < 0.45 || most > 1.1 || most > 1.8 * least {
            return;
        }
        let has_moved = |old: [f32; 3]| old.iter().zip(gain).any(|(a, b)| (b - a).abs() >= 0.03);
        if self.gain.is_none_or(has_moved) {
            let is_plain = gain.iter().all(|gain| (gain - 1.0).abs() < 0.03);
            let level = |value: u8| {
                gain.map(|gain| (f64::from(value) * f64::from(gain)).clamp(0.0, 255.0) as u8)
            };
            self.gain = Some(gain);
            self.levels = (!is_plain).then(|| (0..=255).map(level).collect());
        }
    }

    pub fn apply(&self, color: [u8; 4]) -> [u8; 4] {
        let Some(levels) = &self.levels else {
            return color;
        };
        let level = |value: u8| levels.get(usize::from(value)).copied().unwrap_or_default();
        let [r, g, b, alpha] = color;
        let ([r, _, _], [_, g, _], [_, _, b]) = (level(r), level(g), level(b));
        [r, g, b, alpha]
    }
}

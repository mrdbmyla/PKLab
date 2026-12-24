use crate::partner::{Screen, Sprite};
use std::collections::HashMap;

pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 192;
const SIZE: usize = WIDTH * HEIGHT;
const UPRIGHT: f64 = 0.75;
const MARGIN: f64 = 3.0;
const BLOCK: usize = 8;
const BLOCKS: usize = WIDTH / BLOCK;
const SAME: i32 = 24;
const APART: i32 = 40;
const SHOWN: f64 = 0.35;
const LIT: f64 = 0.2;
const WIDEST: usize = 460;
const FEWEST: u32 = 39;

pub struct Depth<'a> {
    pub colors: &'a [u32],
    pub values: &'a [u32],
}

pub struct Ground {
    pub slope: f64,
    pub intercept: f64,
}

#[derive(Debug, PartialEq)]
pub enum Field {
    Hidden,
    Shown(Option<Vec<bool>>),
}

pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub foot: (f64, f64),
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let half = values.len() / 2;
    let at = |i: usize| values.get(i).copied().unwrap_or_default();
    if values.len() % 2 == 1 {
        at(half)
    } else {
        (at(half.saturating_sub(1)) + at(half)) / 2.0
    }
}

fn line_through(points: &[(f64, f64)]) -> (f64, f64) {
    let count = points.len() as f64;
    let x = points.iter().map(|(x, _)| x).sum::<f64>() / count;
    let y = points.iter().map(|(_, y)| y).sum::<f64>() / count;
    let across: f64 = points.iter().map(|point| (point.0 - x).powi(2)).sum();
    let both = points.iter().map(|point| (point.0 - x) * (point.1 - y));
    let slope = both.sum::<f64>() / across;
    (slope, y - slope * x)
}

fn cell(spot: &Spot, sprite: &Sprite, i: usize) -> Option<(usize, usize)> {
    let width = sprite.width.max(1);
    let x = (spot.x + ((i % width) as f64 + 0.5) * spot.size).floor();
    let y = (spot.y + ((i / width) as f64 + 0.5) * spot.size).floor();
    let is_inside = (0.0..WIDTH as f64).contains(&x) && (0.0..HEIGHT as f64).contains(&y);
    is_inside.then_some((x as usize, y as usize))
}

impl Depth<'_> {
    fn is_whole(&self) -> bool {
        self.colors.len() >= SIZE && self.values.len() >= SIZE
    }

    fn at(&self, x: usize, y: usize) -> f64 {
        let value = self.values.get(y * WIDTH + x);
        f64::from(value.copied().unwrap_or(u32::MAX))
    }

    pub fn field(&self, screen: &Screen) -> Field {
        if !self.is_whole() {
            return Field::Hidden;
        }
        let (mut lit, mut same) = (0_u32, 0_u32);
        let mut apart = [0_u32; SIZE / BLOCK / BLOCK];
        let lines = screen.pixels.chunks(screen.width.max(1)).take(HEIGHT);
        for (y, (line, colors)) in lines.zip(self.colors.chunks(WIDTH)).enumerate() {
            for (x, (shown, color)) in line.iter().zip(colors).enumerate() {
                let [r, g, b, _] = shown.to_le_bytes().map(i32::from);
                let [red, green, blue] = [0, 6, 12].map(|bit| (color >> bit & 63) as i32 * 4);
                let far = (r - red).abs().max((g - green).abs()).max((b - blue).abs());
                let is_lit = r.max(g).max(b).max(red).max(green).max(blue) > SAME;
                lit += u32::from(is_lit);
                same += u32::from(is_lit && far <= SAME);
                if let Some(count) = apart.get_mut(y / BLOCK * BLOCKS + x / BLOCK) {
                    *count += u32::from(far > APART);
                }
            }
        }
        let is_dark = f64::from(lit) < LIT * SIZE as f64;
        if is_dark || f64::from(same) < SHOWN * f64::from(lit) {
            return Field::Hidden;
        }
        let cover: Vec<bool> = apart.iter().map(|count| *count >= FEWEST).collect();
        let covered = cover.iter().filter(|covered| **covered).count();
        Field::Shown((1..=WIDEST).contains(&covered).then_some(cover))
    }

    pub fn ground(&self) -> Option<Ground> {
        if !self.is_whole() {
            return None;
        }
        let rows = self.values.chunks(WIDTH).take(HEIGHT).step_by(2);
        let points: Vec<(f64, f64)> = rows
            .enumerate()
            .map(|(i, row)| {
                let mut middle: Vec<u32> = row.iter().skip(32).take(192).copied().collect();
                let (low, high, _) = middle.select_nth_unstable(96);
                let low = low.iter().max().copied().unwrap_or_default();
                (2.0 * i as f64, (f64::from(low) + f64::from(*high)) / 2.0)
            })
            .collect();
        let mut kept = points.clone();
        let (mut slope, mut intercept) = (0.0, 0.0);
        for _ in 0..3 {
            if kept.len() < 12 {
                return None;
            }
            (slope, intercept) = line_through(&kept);
            let error = |(x, y): &(f64, f64)| (y - (slope * x + intercept)).abs();
            let mut errors: Vec<f64> = kept.iter().map(error).collect();
            let limit = (slope.abs() * 3.0).max(median(&mut errors) * 3.0);
            let near = points.iter().filter(|point| error(point) <= limit);
            kept = near.copied().collect();
        }
        (slope < 0.0).then_some(Ground { slope, intercept })
    }

    pub fn feet(&self, ground: &Ground, (x, y): (f64, f64)) -> f64 {
        let line = ground.slope * y + ground.intercept;
        let row = y.round_ties_even() as i64;
        let left = (x as i64).saturating_sub(12).max(0);
        let right = (x as i64).saturating_add(13).min(WIDTH as i64);
        if !(0..HEIGHT as i64).contains(&row) || right.saturating_sub(left) < 6 {
            return line;
        }
        let values = (left..right).map(|x| self.at(x as usize, row as usize));
        let near = values.filter(|value| (value - line).abs() < ground.slope.abs() * 12.0);
        near.reduce(f64::max).unwrap_or(line)
    }

    pub fn hidden(&self, ground: &Ground, sprite: &Sprite, spot: &Spot) -> Vec<bool> {
        let feet = self.feet(ground, spot.foot);
        let is_hidden = |i: usize| {
            let Some((x, y)) = cell(spot, sprite, i) else {
                return false;
            };
            let away = y as f64 - spot.foot.1;
            let upright = feet - ground.slope * UPRIGHT * away.min(0.0);
            let partner = upright + ground.slope * away.max(0.0);
            self.at(x, y) < partner + ground.slope * MARGIN
        };
        (0..sprite.pixels.len()).map(is_hidden).collect()
    }
}

pub fn hide_covered(hidden: &mut [bool], cover: &[bool], sprite: &Sprite, spot: &Spot) {
    for (i, hidden) in hidden.iter_mut().enumerate() {
        let block = cell(spot, sprite, i).map(|(x, y)| y / BLOCK * BLOCKS + x / BLOCK);
        *hidden |= block.is_some_and(|at| cover.get(at) == Some(&true));
    }
}

type Key = (String, usize, bool);

struct Recent {
    mask: Vec<bool>,
    share: f64,
    jumps: u8,
}

#[derive(Default)]
pub struct Steady(HashMap<Key, Recent>);

impl Steady {
    pub fn settle(&mut self, key: Key, mask: Vec<bool>, sprite: &Sprite) -> Vec<bool> {
        let solid = || sprite.pixels.iter().map(|[.., alpha]| *alpha > 0);
        let total = solid().filter(|is_solid| *is_solid).count().max(1);
        let both = solid().zip(&mask).filter(|pair| *pair == (true, &true));
        let share = both.count() as f64 / total as f64;
        if let Some(last) = self.0.get_mut(&key) {
            let is_jump = (share - last.share).abs() > 0.4;
            if last.mask.len() == mask.len() && is_jump && last.jumps < 2 {
                last.jumps += 1;
                return last.mask.clone();
            }
        }
        let recent = Recent {
            mask: mask.clone(),
            share,
            jumps: 0,
        };
        self.0.insert(key, recent);
        mask
    }

    pub fn keep(&mut self, is_known: impl Fn(&str) -> bool) {
        self.0.retain(|(peer, ..), _| is_known(peer));
    }
}

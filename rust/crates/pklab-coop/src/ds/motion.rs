use super::Facing;
use std::collections::VecDeque;

const STEP: f64 = 0.2;
const LATENCY: f64 = 0.04;
const SNAP: f64 = 8.0;
const FINE_LIMIT: usize = 16;
const FINE_REACH: f64 = 1.01;
const RESCAN: f64 = 1.0;
const PACES: [f64; 3] = [1.0, 2.0, 4.0];
const STILL: f64 = 1e-3;

type Point = (f64, f64);

fn point((x, y): (i32, i32)) -> Point {
    (f64::from(x), f64::from(y))
}

fn word(ram: &[u8], at: usize) -> Option<u32> {
    let raw = ram.get(at..at.checked_add(4)?)?;
    raw.try_into().ok().map(u32::from_le_bytes)
}

#[derive(Default)]
pub struct FineTracker {
    places: Vec<usize>,
    scan_at: f64,
    history: VecDeque<(f64, Point)>,
}

impl FineTracker {
    fn scan(ram: &[u8], (x, y): (i32, i32)) -> Vec<usize> {
        let center = |tile: i32| u32::try_from((i64::from(tile) * 16 + 8) * 4096).ok();
        let (Some(x), Some(y)) = (center(x), center(y)) else {
            return vec![];
        };
        let words = ram.as_chunks::<4>().0.iter().enumerate();
        let same = words.filter(|(_, raw)| u32::from_le_bytes(**raw) == x);
        let places = same.map(|(i, _)| 4 * i);
        let paired = places.filter(|at| word(ram, at + 8) == Some(y));
        paired.take(FINE_LIMIT).collect()
    }

    pub fn read(&mut self, now: f64, ram: &[u8], at: (i32, i32)) -> Option<Point> {
        let (x, y) = point(at);
        let tile = |at: usize| Some(f64::from(word(ram, at)? as i32) / 65536.0 - 0.5);
        let places = self.places.iter();
        let mut found: Vec<Point> = places
            .filter_map(|at| Some((tile(*at)?, tile(at + 8)?)))
            .filter(|(fx, fy)| (fx - x).abs() <= FINE_REACH && (fy - y).abs() <= FINE_REACH)
            .collect();
        if found.is_empty() {
            self.history.clear();
            if now >= self.scan_at {
                self.scan_at = now + RESCAN;
                self.places = Self::scan(ram, at);
            }
            return None;
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let middle = found.get(found.len() / 2).copied()?;
        self.history.push_back((now, middle));
        let is_old = |entry: &(f64, Point)| entry.0 <= now - LATENCY;
        while self.history.len() > 2 && self.history.get(1).is_some_and(is_old) {
            self.history.pop_front();
        }
        let first = self.history.front().filter(|first| is_old(first));
        Some(first.map_or(middle, |(_, place)| *place))
    }
}

struct Move {
    to: (i32, i32),
    zone: u16,
    from: Point,
    start: f64,
    duration: f64,
}

#[derive(Default)]
pub struct Camera(Option<Move>);

impl Camera {
    pub fn follow(&mut self, now: f64, to: (i32, i32), zone: u16) -> Point {
        let jump = Move {
            to,
            zone,
            from: point(to),
            start: now - 1.0,
            duration: STEP,
        };
        let state = match self.0.take().filter(|state| state.zone == zone) {
            Some(state) if state.to == to => state,
            Some(state) if state.away(to) <= 1.0 => {
                let gap = now - state.start;
                Move {
                    from: state.position(now),
                    start: now,
                    duration: if (0.06..=STEP).contains(&gap) {
                        gap
                    } else {
                        STEP
                    },
                    ..jump
                }
            }
            _ => jump,
        };
        self.0.insert(state).position(now)
    }
}

impl Move {
    fn away(&self, to: (i32, i32)) -> f64 {
        let ((x, y), (last_x, last_y)) = (point(to), point(self.to));
        (last_x - x).abs() + (last_y - y).abs()
    }

    fn position(&self, now: f64) -> Point {
        let progress = ((now - self.start - LATENCY) / self.duration).clamp(0.0, 1.0);
        let ((x, y), (from_x, from_y)) = (point(self.to), self.from);
        (
            from_x + (x - from_x) * progress,
            from_y + (y - from_y) * progress,
        )
    }
}

pub struct Walker {
    pub x: f64,
    pub y: f64,
    pub facing: Facing,
    pub travel: f64,
    target: Option<(Point, f64)>,
    pub rate: Option<f64>,
}

impl Walker {
    pub fn new(at: (i32, i32)) -> Self {
        let (x, y) = point(at);
        Self {
            x,
            y,
            facing: Facing::Down,
            travel: 0.0,
            target: None,
            rate: None,
        }
    }

    fn track(&mut self, now: f64, target: Point, pace: f64) -> f64 {
        if let Some((last, since)) = self.target {
            if last == target {
                return since;
            }
            let moved = (target.0 - last.0).abs() + (target.1 - last.1).abs();
            if now > since && moved <= SNAP * pace {
                let rate = (moved / (now - since)).min(3.0 * pace / STEP);
                self.rate = Some(self.rate.map_or(rate, |old| old * 0.6 + rate * 0.4));
            }
        }
        self.target = Some((target, now));
        now
    }

    pub fn step(&mut self, dt: f64, to: (i32, i32), gait: u8, now: f64) -> bool {
        let target = point(to);
        let (dx, dy) = (target.0 - self.x, target.1 - self.y);
        let distance = dx.abs() + dy.abs();
        let pace = PACES.get(usize::from(gait)).copied().unwrap_or(1.0);
        let since = self.track(now, target, pace);
        if distance > SNAP * pace || distance < STILL {
            (self.x, self.y) = target;
            return false;
        }
        let base = pace / STEP;
        let known = self.rate.filter(|_| now - since <= 0.6);
        let wanted = known.filter(|rate| *rate != 0.0).map_or(base, |r| r * 1.05);
        let reach = wanted.max(distance / 0.6).min(3.0 * base) * dt;
        let is_across = dx.abs() > STILL;
        let left = if is_across { dx } else { dy };
        let moved = reach.min(left.abs());
        let shift = if left > 0.0 { moved } else { -moved };
        if is_across {
            self.x += shift;
        } else {
            self.y += shift;
        }
        self.facing = match (is_across, left > 0.0) {
            (true, true) => Facing::Right,
            (true, false) => Facing::Left,
            (false, true) => Facing::Down,
            (false, false) => Facing::Up,
        };
        self.travel += moved;
        true
    }

    pub fn frame(&self, moving: bool) -> usize {
        match (self.travel * 2.0) as u64 % 4 {
            0 if moving => 1,
            2 if moving => 2,
            _ => 0,
        }
    }
}

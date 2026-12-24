use super::local::Spot;
use super::tables::Facing;
use crate::partner::{Partner, Sprite};
use std::sync::Arc;

const STEP: i64 = 16;
const JUMP: f64 = 10.0;
const NEAR: f64 = 0.001;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum LabelKey {
    Name(String, Option<String>),
    Trade(u8),
}

impl LabelKey {
    pub fn of(partner: &Partner) -> Self {
        match partner.invited.filter(|_| !partner.battle) {
            Some(frame) => Self::Trade(frame),
            None => Self::Name(partner.nickname.clone(), partner.color.clone()),
        }
    }
}

pub(super) struct Walker {
    pub peer: String,
    pub target: (i32, i32),
    pub at: (f64, f64),
    pub gone: bool,
    pub battle: bool,
    pub look: u16,
    pub running: bool,
    pub label: Option<(LabelKey, Arc<Sprite>)>,
    pub drawn: Option<super::Drawn>,
    face: u8,
    facing: Facing,
    travel: f64,
    speed: Option<f64>,
    moved_at: i64,
}

fn toward(from: &mut f64, gap: f64, speed: f64) -> f64 {
    let step = speed.min(gap.abs());
    *from += if gap > 0.0 { step } else { -step };
    step
}

impl Walker {
    pub fn new(partner: &Partner, target: (i32, i32), frame: i64) -> Self {
        Self {
            peer: partner.peer.clone(),
            target,
            at: (target.0.into(), target.1.into()),
            gone: false,
            battle: partner.battle,
            look: 0,
            running: false,
            label: None,
            drawn: None,
            face: 0,
            facing: Facing::Down,
            travel: 0.0,
            speed: None,
            moved_at: frame,
        }
    }

    pub fn active(&self) -> bool {
        !self.gone && !self.battle
    }

    pub fn update(&mut self, partner: &Partner, target: (i32, i32), frame: i64) {
        if self.target != target {
            let gap = |a: i32, b: i32| (i64::from(a) - i64::from(b)).abs();
            let moved = gap(target.0, self.target.0) + gap(target.1, self.target.1);
            if moved <= JUMP as i64 {
                let rate = moved as f64 / (frame - self.moved_at).max(1) as f64;
                let rate = rate.min(0.5);
                let blended = self.speed.map(|speed| speed * 0.6 + rate * 0.4);
                self.speed = Some(blended.unwrap_or(rate));
            }
            self.moved_at = frame;
        }
        self.target = target;
        self.gone = false;
        self.battle = partner.battle;
        self.look = partner.look;
        self.face = partner.face;
        self.running = partner.gait == 1;
    }

    pub fn advance(&mut self, frame: i64) -> (Facing, usize) {
        let across = f64::from(self.target.0) - self.at.0;
        let down = f64::from(self.target.1) - self.at.1;
        let distance = across.abs() + down.abs();
        let moving = distance > NEAR && distance <= JUMP;
        if distance > JUMP {
            self.at = (self.target.0.into(), self.target.1.into());
        } else if moving {
            let recent = frame - self.moved_at <= 60;
            let known = self.speed.filter(|_| recent).unwrap_or_default();
            let speed = (1.0 / STEP as f64).max(known * 1.15).max(distance / 24.0);
            if across.abs() > NEAR {
                self.travel += toward(&mut self.at.0, across, speed);
                self.facing = if across > 0.0 {
                    Facing::Right
                } else {
                    Facing::Left
                };
            } else {
                self.travel += toward(&mut self.at.1, down, speed);
                self.facing = if down > 0.0 { Facing::Down } else { Facing::Up };
            }
        }
        if !moving {
            self.facing = Facing::from_code(self.face).unwrap_or(self.facing);
            return (self.facing, 0);
        }
        let step = match (self.travel * 2.0).floor().rem_euclid(4.0) as u8 {
            0 => 1,
            2 => 2,
            _ => 0,
        };
        (self.facing, step)
    }

    pub fn stands_on(&self, x: i64, y: i64) -> bool {
        let near = |at: f64| (at + 0.5).floor() as i64;
        let target = (i64::from(self.target.0), i64::from(self.target.1));
        self.active() && (target == (x, y) || (near(self.at.0), near(self.at.1)) == (x, y))
    }
}

enum Motion {
    Scroll {
        seen: (u8, u8),
        ahead: (i32, i32),
        still: u32,
    },
    Glide {
        from: (f64, f64),
        start: i64,
        length: i64,
        last: i64,
    },
}

pub(super) struct Camera {
    place: Spot,
    motion: Motion,
}

impl Camera {
    pub fn new(place: Spot, scroll: Option<(u8, u8)>, frame: i64) -> Self {
        let motion = match scroll {
            Some(seen) => Motion::Scroll {
                seen,
                ahead: (0, 0),
                still: 0,
            },
            None => Motion::Glide {
                from: (place.x.into(), place.y.into()),
                start: frame,
                length: STEP,
                last: frame,
            },
        };
        Self { place, motion }
    }

    pub fn place(&self) -> Spot {
        self.place
    }

    pub fn follows(&self, place: Spot) -> bool {
        let moved = (self.place.x - place.x).abs() + (self.place.y - place.y).abs();
        self.place.map == place.map && moved <= 1
    }

    pub fn advance(&mut self, place: Spot, scroll: Option<(u8, u8)>, frame: i64) -> (f64, f64) {
        let before = std::mem::replace(&mut self.place, place);
        let moved = (place.x - before.x, place.y - before.y);
        let here = (f64::from(place.x), f64::from(place.y));
        match &mut self.motion {
            Motion::Scroll { seen, ahead, still } => {
                let now = scroll.unwrap_or(*seen);
                let last = std::mem::replace(seen, now);
                let across = i32::from(now.0.wrapping_sub(last.0) as i8);
                let down = i32::from(now.1.wrapping_sub(last.1) as i8);
                if across.abs() <= 4 && down.abs() <= 4 && (across, down) != (0, 0) {
                    *ahead = (ahead.0 + across, ahead.1 + down);
                    *still = 0;
                } else {
                    *still += 1;
                }
                *ahead = (ahead.0 - moved.0 * 16, ahead.1 - moved.1 * 16);
                if *still > 24 {
                    *ahead = (0, 0);
                }
                *ahead = (ahead.0.clamp(-16, 16), ahead.1.clamp(-16, 16));
                (
                    here.0 + f64::from(ahead.0) / 16.0,
                    here.1 + f64::from(ahead.1) / 16.0,
                )
            }
            Motion::Glide {
                from,
                start,
                length,
                last,
            } => {
                let between = |from: (f64, f64), to: (f64, f64), start: i64, length: i64| {
                    let part = ((frame - start) as f64 / length as f64).min(1.0);
                    (
                        from.0 + (to.0 - from.0) * part,
                        from.1 + (to.1 - from.1) * part,
                    )
                };
                if moved != (0, 0) {
                    let gap = frame - *last;
                    let old = (f64::from(before.x), f64::from(before.y));
                    *from = between(*from, old, *start, *length);
                    *length = if (3..=STEP).contains(&gap) { gap } else { STEP };
                    (*start, *last) = (frame, frame);
                }
                between(*from, here, *start, *length)
            }
        }
    }
}

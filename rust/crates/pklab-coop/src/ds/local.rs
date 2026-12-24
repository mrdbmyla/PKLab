use crate::place::Look;
use std::collections::VecDeque;

const GENDER_EVERY: f64 = 2.0;
const LONGEST_STEP: i32 = 8;
const MEMORY: f64 = 0.6;
const STILL: f64 = 0.4;
const SHORTEST: f64 = 0.15;
const RUN: f64 = 5.5;
const RIDE: f64 = 10.5;

type Spot = (u16, i32, i32);

#[derive(Debug, Default)]
pub struct Local {
    asked: Option<f64>,
    is_girl: bool,
    face: Option<u8>,
    steps: VecDeque<(f64, Spot)>,
}

impl Local {
    pub fn look(&mut self, now: f64, spot: Spot, gender: impl FnOnce() -> Option<u8>) -> Look {
        if self.asked.is_none_or(|asked| now - asked >= GENDER_EVERY) {
            self.asked = Some(now);
            self.is_girl = gender() == Some(1);
        }
        self.note(now, spot);
        Look {
            look: 1 + u16::from(self.is_girl),
            face: self.face.unwrap_or(1),
            gait: self.gait(now),
        }
    }

    fn note(&mut self, now: f64, spot: Spot) {
        let last = self.steps.back().map(|(_, spot)| *spot);
        if last != Some(spot) {
            if let Some(last) = last {
                let (dx, dy) = gap(last, spot);
                let length = dx.saturating_abs().saturating_add(dy.saturating_abs());
                if last.0 == spot.0 && length <= LONGEST_STEP {
                    self.face = Some(match dx.abs() >= dy.abs() {
                        true if dx < 0 => 3,
                        true => 4,
                        false if dy < 0 => 2,
                        false => 1,
                    });
                } else {
                    self.steps.clear();
                }
            }
            self.steps.push_back((now, spot));
        }
        while self.steps.get(1).is_some_and(|(at, _)| now - at > MEMORY) {
            self.steps.pop_front();
        }
    }

    fn gait(&self, now: f64) -> u8 {
        let (Some((first, _)), Some((last, _))) = (self.steps.front(), self.steps.back()) else {
            return 0;
        };
        if self.steps.len() < 2 || now - last >= STILL {
            return 0;
        }
        let pairs = self.steps.iter().zip(self.steps.iter().skip(1));
        let gaps = pairs.map(|((_, from), (_, to))| gap(*from, *to));
        let moved: i32 = gaps.map(|(dx, dy)| dx.abs() + dy.abs()).sum();
        let rate = f64::from(moved) / (last - first).max(SHORTEST);
        u8::from(rate >= RUN) + u8::from(rate >= RIDE)
    }
}

fn gap(from: Spot, to: Spot) -> (i32, i32) {
    (to.1.saturating_sub(from.1), to.2.saturating_sub(from.2))
}

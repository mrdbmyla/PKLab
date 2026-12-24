const TILE: f64 = 65536.0;
const WALK: f64 = 3.75;
const SNAP: f64 = 12.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    pub zone: i32,
    pub x: i32,
    pub height: i32,
    pub z: i32,
    pub facing: u8,
    pub gait: Option<u8>,
    pub cap: Option<u8>,
    pub battle: bool,
}

#[derive(Default)]
pub struct LocalCoopPose {
    pose: Option<Pose>,
    sampled_at: f64,
    gait: Option<u8>,
    battle_pose: Option<Pose>,
}

impl LocalCoopPose {
    pub fn observe(&mut self, pose: Option<&Pose>, now: f64) {
        let Some(pose) = pose else {
            return;
        };
        if self
            .pose
            .as_ref()
            .is_none_or(|known| known.zone != pose.zone)
        {
            self.gait = None;
        }
        self.pose = Some(pose.clone());
        self.sampled_at = now;
        self.gait = self.gait.max(pose.gait);
    }

    pub fn packet(&mut self, now: f64, battle: bool) -> Option<Pose> {
        let gait = self.gait.take();
        if battle {
            if self.battle_pose.is_none() && now - self.sampled_at < 2.0 {
                self.battle_pose = self.pose.clone().map(|pose| Pose {
                    gait: Some(0),
                    battle: true,
                    ..pose
                });
            }
            return self.battle_pose.clone();
        }
        self.battle_pose = None;
        if now - self.sampled_at >= 0.18 {
            return None;
        }
        self.pose.clone().map(|pose| Pose {
            gait: gait.or(pose.gait),
            ..pose
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    height: f64,
    z: f64,
}

#[derive(Default)]
pub struct PartnerPosition {
    target: Option<Pose>,
    current: Option<Point>,
    clock: f64,
    rate: Option<f64>,
    changed: Option<f64>,
    running_until: f64,
    animated_until: f64,
}

impl PartnerPosition {
    fn place(&mut self, pose: Option<&Pose>, now: f64) {
        self.current = pose.map(|pose| Point {
            x: f64::from(pose.x),
            height: f64::from(pose.height),
            z: f64::from(pose.z),
        });
        self.clock = now;
    }

    fn gap(&self) -> f64 {
        match (&self.target, self.current) {
            (Some(target), Some(current)) => {
                let x = (f64::from(target.x) - current.x).abs();
                x.max((f64::from(target.z) - current.z).abs())
            }
            _ => 0.0,
        }
    }

    fn advance(&mut self, now: f64) -> bool {
        let gap = self.gap();
        let (Some(target), Some(current)) = (&self.target, &mut self.current) else {
            return false;
        };
        let dt = (now - self.clock).clamp(0.0, 0.25);
        self.clock = now;
        let rise = f64::from(target.height) - current.height;
        current.height += rise * (dt * 12.0).min(1.0);
        let (x, z) = (f64::from(target.x), f64::from(target.z));
        if gap < 1.0 {
            (current.x, current.z) = (x, z);
            return false;
        }
        let fresh = self.changed.is_some_and(|changed| now - changed <= 0.6);
        let rate = self
            .rate
            .filter(|rate| *rate != 0.0 && fresh)
            .unwrap_or(WALK * TILE);
        let speed = (4.0 * rate.max(WALK * TILE)).min((rate * 1.05).max(gap / 0.6));
        let fraction = (speed * dt / gap).min(1.0);
        current.x += (x - current.x) * fraction;
        current.z += (z - current.z) * fraction;
        true
    }

    pub fn receive(&mut self, pose: Option<&Pose>, now: f64) {
        if pose == self.target.as_ref() {
            return;
        }
        let (Some(next), Some(previous), Some(_)) = (pose, self.target.clone(), self.current)
        else {
            return self.restart(pose, now);
        };
        if next.zone != previous.zone {
            return self.restart(pose, now);
        }
        self.advance(now);
        self.target = Some(next.clone());
        let moved = |a: i32, b: i32| (i64::from(a) - i64::from(b)).abs();
        let distance = moved(next.x, previous.x).max(moved(next.z, previous.z)) as f64;
        if let Some(gait) = next.gait {
            if gait == 2 {
                self.running_until = now + 0.18;
            }
            if distance > 0.0 {
                self.animated_until = now + 0.18;
            } else if self.animated_until > now {
                self.animated_until = self.animated_until.min(now + 0.08);
            }
        }
        if distance > 0.0 {
            if let Some(changed) = self
                .changed
                .filter(|changed| now > *changed && distance <= SNAP * TILE)
            {
                let rate = (distance / (now - changed)).min(40.0 * TILE);
                self.rate = Some(self.rate.map_or(rate, |known| known * 0.6 + rate * 0.4));
            }
            self.changed = Some(now);
        }
        if self.gap() > SNAP * TILE {
            self.place(pose, now);
        }
    }

    fn restart(&mut self, pose: Option<&Pose>, now: f64) {
        self.target = pose.cloned();
        (self.running_until, self.animated_until) = (0.0, 0.0);
        (self.rate, self.changed) = (None, Some(now));
        self.place(pose, now);
    }

    pub fn at(&mut self, now: f64) -> Option<Pose> {
        let mut pose = self.target.clone()?;
        let moving = self.advance(now);
        if let Some(current) = self.current {
            pose.x = current.x.round_ties_even() as i32;
            pose.height = current.height.round_ties_even() as i32;
            pose.z = current.z.round_ties_even() as i32;
        }
        pose.gait = pose.gait.map(|_| {
            if !moving && now >= self.animated_until {
                0
            } else if now < self.running_until {
                2
            } else {
                1
            }
        });
        Some(pose)
    }
}

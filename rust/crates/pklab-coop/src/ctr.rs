pub mod mail;

use pklab_live::ctr::Spot;
use pklab_net::pose::Pose;

const SCALE: f64 = 2048.0;
const SHIFT: i32 = 0x1000 << 16;
const ZONES: std::ops::RangeInclusive<u16> = 2..=614;
const STEP: f32 = 1.0;

#[derive(Default)]
pub struct Walker {
    last: Option<Spot>,
    facing: Option<u8>,
    is_away: bool,
}

impl Walker {
    pub fn pose(&mut self, spot: Option<Spot>) -> Option<Pose> {
        let Some(spot) = spot.filter(|spot| encode(spot, 0).is_some()) else {
            self.is_away = true;
            return None;
        };
        let is_away = std::mem::take(&mut self.is_away);
        match self.last.filter(|last| last.zone == spot.zone) {
            Some(last) if last.point == spot.point => {}
            Some(last) if !is_away => {
                let x = spot.point[0] - last.point[0];
                let z = spot.point[2] - last.point[2];
                if x.abs().max(z.abs()) >= STEP {
                    self.facing = heading(x, z).or(self.facing);
                    self.last = Some(spot);
                }
            }
            _ => {
                self.last = Some(spot);
            }
        }
        encode(&spot, self.facing?)
    }
}

fn heading(x: f32, z: f32) -> Option<u8> {
    if x.abs() > z.abs() {
        Some(if x < 0.0 { 2 } else { 3 })
    } else if z.abs() > x.abs() {
        Some(u8::from(z > 0.0))
    } else {
        None
    }
}

fn fixed(value: f32) -> Option<i32> {
    let scaled = (f64::from(value) * SCALE).round();
    (scaled.abs() < f64::from(SHIFT)).then_some(scaled as i32)
}

fn encode(spot: &Spot, facing: u8) -> Option<Pose> {
    let [x, height, z] = spot.point;
    ZONES.contains(&spot.zone).then_some(())?;
    Some(Pose {
        zone: spot.zone.into(),
        x: SHIFT + fixed(x)?,
        height: fixed(height)?,
        z: SHIFT + fixed(z)?,
        facing,
        cap: Some(spot.is_girl.into()),
        ..Pose::default()
    })
}

pub fn spot_of(pose: &Pose) -> Option<Spot> {
    let zone = u16::try_from(pose.zone)
        .ok()
        .filter(|zone| ZONES.contains(zone))?;
    let value = |fixed: i32| (f64::from(fixed) / SCALE) as f32;
    Some(Spot {
        zone,
        point: [
            value(pose.x.checked_sub(SHIFT)?),
            value(pose.height),
            value(pose.z.checked_sub(SHIFT)?),
        ],
        is_girl: pose.cap != Some(0),
    })
}

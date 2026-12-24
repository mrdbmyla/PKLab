use crate::partner::Partner;

const FAR: i64 = 131_072;
const NEAR: i64 = 8_192;
const STEP: i64 = 32_768;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    pub zone: i64,
    pub x: i64,
    pub z: i64,
    pub height: i64,
    pub facing: u8,
    pub battle: bool,
}

pub type Friend = (String, String);

#[derive(Default)]
pub struct Edge(bool);

impl Edge {
    pub fn press(&mut self, down: bool) -> bool {
        let before = std::mem::replace(&mut self.0, down);
        down && !before
    }
}

pub fn name_of<'a>(friends: &'a [Friend], peer: &str) -> Option<&'a str> {
    friends
        .iter()
        .find(|(found, _)| found == peer)
        .map(|(_, name)| name.as_str())
}

pub fn nearby_partners(
    local: Option<&Pose>,
    peers: &[(String, Option<Pose>)],
    friends: &[Friend],
    facing: bool,
) -> Vec<Friend> {
    let Some(local) = local else {
        return Vec::new();
    };
    let (ahead_x, ahead_z) = match local.facing {
        0 => (0, -1),
        1 => (0, 1),
        2 => (-1, 0),
        3 => (1, 0),
        _ => (0, 0),
    };
    let mut eligible = Vec::new();
    for (peer, pose) in peers {
        let name = name_of(friends, peer).filter(|name| !name.is_empty());
        let (Some(name), Some(pose)) = (name, pose) else {
            continue;
        };
        let x = pose.x.saturating_sub(local.x);
        let z = pose.z.saturating_sub(local.z);
        let distance = x.saturating_abs().saturating_add(z.saturating_abs());
        let rise = local.height.saturating_sub(pose.height).saturating_abs();
        if local.zone != pose.zone || distance > FAR || rise > STEP {
            continue;
        }
        if facing && distance > NEAR && x * ahead_x + z * ahead_z <= 0 {
            continue;
        }
        eligible.push((distance, peer.clone(), name.to_string()));
    }
    eligible.sort();
    eligible
        .into_iter()
        .map(|(_, peer, name)| (peer, name))
        .collect()
}

pub fn facing_partner(
    local: Option<(f64, f64)>,
    face: Option<(f64, f64)>,
    partners: &[Partner],
    reach: f64,
    close: f64,
) -> Option<&str> {
    let (x, y) = local?;
    let (face_x, face_y) = face.unwrap_or_default();
    let mut best: Option<(f64, &str)> = None;
    for partner in partners.iter().filter(|p| p.here && !p.battle) {
        let Some((px, py)) = partner.at else {
            continue;
        };
        let (dx, dy) = (f64::from(px) - x, f64::from(py) - y);
        let distance = dx.hypot(dy);
        let ahead =
            distance <= close.max(reach * 0.25) || (dx * face_x + dy * face_y) / distance >= 0.7;
        if distance <= reach && ahead && best.is_none_or(|(least, _)| distance < least) {
            best = Some((distance, &partner.peer));
        }
    }
    best.map(|(_, peer)| peer)
}

pub fn yaw_vector(yaw: f64) -> (f64, f64) {
    yaw.sin_cos()
}

use super::spot_of;
use crate::place::map_code;
use pklab_live::ctr::{Memory, Spot};
use pklab_net::pose::Pose;

pub const CAPACITY: usize = 3;
pub const HEADER: [u8; 8] = *b"PKLM\x01\x00\x03\x00";
const ENTRY: usize = 20;
pub const SIZE: usize = HEADER.len() + 8 + CAPACITY * ENTRY;
const WORLD_LIMIT: f32 = 70_000.0;
const GLIDE: u8 = 6;
const LEAP: f32 = 90.0;

pub fn address(game: &str) -> Option<u32> {
    match game {
        "POKEMON OR" | "POKEMON AS" => Some(0x006A_F100),
        "POKEMON Y" | "POKEMON X" => Some(0x0066_1100),
        "POKEMON S" | "POKEMON M" => Some(0x006A_4100),
        "POKEMON US" | "POKEMON UM" => Some(0x006D_5100),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Friend {
    id: u32,
    spot: Spot,
    facing: u8,
    gait: u8,
    has_sex: bool,
}

impl Friend {
    fn entry(&self) -> [u8; ENTRY] {
        let mut entry = [0; ENTRY];
        entry[..4].copy_from_slice(&self.id.to_le_bytes());
        entry[4..6].copy_from_slice(&self.spot.zone.to_le_bytes());
        entry[6] = self.facing | (self.gait << 2);
        entry[7] = self.spot.is_girl.into();
        for (cell, value) in entry[8..].as_chunks_mut().0.iter_mut().zip(self.spot.point) {
            *cell = value.to_le_bytes();
        }
        entry
    }
}

pub fn friends(local: Option<Spot>, far: &[(String, Pose)]) -> Vec<Friend> {
    let local_zone = local.map(|local| local.zone);
    let shown = far.iter().filter_map(|(peer, pose)| {
        let spot = spot_of(pose).filter(|spot| {
            local_zone.is_none_or(|zone| spot.zone == zone)
                && spot.point.iter().all(|value| value.abs() < WORLD_LIMIT)
        })?;
        (pose.facing <= 3).then_some(Friend {
            id: map_code("friend", peer),
            spot,
            facing: pose.facing,
            gait: pose.gait.unwrap_or(0).min(2),
            has_sex: pose.cap.is_some(),
        })
    });
    let mut friends: Vec<Friend> = shown.collect();
    friends.sort_by_key(|friend| friend.id);
    friends.dedup_by_key(|friend| friend.id);
    friends.truncate(CAPACITY);
    friends
}

struct Glide {
    shown: Friend,
    aim: Spot,
    left: u8,
}

impl Glide {
    fn follow(&mut self, mut friend: Friend) {
        if friend.has_sex {
            self.shown.spot.is_girl = friend.spot.is_girl;
        } else {
            friend.spot.is_girl = self.shown.spot.is_girl;
        }
        let far = |(a, b): (f32, f32)| (a - b).abs() > LEAP;
        let mut gaps = friend.spot.point.into_iter().zip(self.shown.spot.point);
        if friend.spot.zone != self.shown.spot.zone || gaps.any(far) {
            *self = Self::at(friend);
            return;
        }
        if friend.spot != self.aim {
            (self.aim, self.left) = (friend.spot, GLIDE);
        }
        self.shown.facing = friend.facing;
        self.shown.gait = friend.gait;
        if self.left > 0 {
            let part = 1.0 / f32::from(self.left);
            for (value, aim) in self.shown.spot.point.iter_mut().zip(self.aim.point) {
                *value += (aim - *value) * part;
            }
            self.left -= 1;
        }
    }

    fn at(friend: Friend) -> Self {
        Self {
            shown: friend,
            aim: friend.spot,
            left: 0,
        }
    }
}

#[derive(Default)]
pub struct Postman {
    beat: u32,
    glides: Vec<Glide>,
}

impl Postman {
    pub fn shown(&self) -> Vec<(u32, Spot)> {
        self.glides
            .iter()
            .take(CAPACITY)
            .map(|glide| (glide.shown.id, glide.shown.spot))
            .collect()
    }

    fn glide(&mut self, friends: &[Friend]) {
        let is_here = |glide: &Glide| friends.iter().any(|friend| friend.id == glide.shown.id);
        self.glides.retain(is_here);
        for friend in friends {
            match self.glides.iter_mut().find(|g| g.shown.id == friend.id) {
                Some(glide) => glide.follow(*friend),
                None => self.glides.push(Glide::at(*friend)),
            }
        }
    }

    pub fn deliver(&mut self, memory: &mut dyn Memory, at: u32, friends: &[Friend]) -> bool {
        let found = memory.read(&[(at, HEADER.len())]).pop().flatten();
        if found.as_deref() != Some(&HEADER) {
            return false;
        }
        self.beat = self.beat.wrapping_add(1);
        self.glide(friends);
        let count = self.glides.len().min(CAPACITY) as u32;
        let mut body = [self.beat.to_le_bytes(), count.to_le_bytes()].concat();
        let shown = self.glides.iter().take(CAPACITY);
        body.extend(shown.flat_map(|glide| glide.shown.entry()));
        body.resize(SIZE - HEADER.len(), 0);
        memory.write(at + HEADER.len() as u32, &body)
    }
}

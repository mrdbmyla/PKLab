use super::spot_of;
use crate::place::map_code;
use pklab_live::ctr::{Memory, Spot};
use pklab_net::pose::Pose;

pub const CAPACITY: usize = 3;
pub const HEADER: [u8; 8] = *b"PKLM\x01\x00\x03\x00";
const ENTRY: usize = 20;
pub const SIZE: usize = HEADER.len() + 8 + CAPACITY * ENTRY;
const WORLD_LIMIT: f32 = 70_000.0;

pub fn address(game: &str) -> Option<u32> {
    (game == "POKEMON OR").then_some(0x0057_9700)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Friend {
    id: u32,
    spot: Spot,
    facing: u8,
}

impl Friend {
    fn entry(&self) -> [u8; ENTRY] {
        let mut entry = [0; ENTRY];
        entry[..4].copy_from_slice(&self.id.to_le_bytes());
        entry[4..6].copy_from_slice(&self.spot.zone.to_le_bytes());
        entry[6] = self.facing;
        for (cell, value) in entry[8..].as_chunks_mut().0.iter_mut().zip(self.spot.point) {
            *cell = value.to_le_bytes();
        }
        entry
    }
}

pub fn friends(local: Option<Spot>, far: &[(String, Pose)]) -> Vec<Friend> {
    let Some(local) = local else {
        return Vec::new();
    };
    let shown = far.iter().filter_map(|(peer, pose)| {
        let spot = spot_of(pose).filter(|spot| {
            spot.zone == local.zone && spot.point.iter().all(|value| value.abs() < WORLD_LIMIT)
        })?;
        (pose.facing <= 3).then_some(Friend {
            id: map_code("friend", peer),
            spot,
            facing: pose.facing,
        })
    });
    let mut friends: Vec<Friend> = shown.collect();
    friends.sort_by_key(|friend| friend.id);
    friends.dedup_by_key(|friend| friend.id);
    friends.truncate(CAPACITY);
    friends
}

#[derive(Default)]
pub struct Postman {
    beat: u32,
}

impl Postman {
    pub fn deliver(&mut self, memory: &mut dyn Memory, at: u32, friends: &[Friend]) -> bool {
        let found = memory.read(&[(at, HEADER.len())]).pop().flatten();
        if found.as_deref() != Some(&HEADER) {
            return false;
        }
        self.beat = self.beat.wrapping_add(1);
        let count = friends.len().min(CAPACITY) as u32;
        let mut body = [self.beat.to_le_bytes(), count.to_le_bytes()].concat();
        body.extend(friends.iter().take(CAPACITY).flat_map(Friend::entry));
        body.resize(SIZE - HEADER.len(), 0);
        memory.write(at + HEADER.len() as u32, &body)
    }
}

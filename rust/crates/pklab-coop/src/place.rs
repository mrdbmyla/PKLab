use crate::partner::Partner;
use pklab_net::pose::Pose;
use std::collections::HashMap;

const LIMIT: u32 = 0x2000 << 16;
const TILES: i32 = 0x2000;
const ZONES: u32 = 600;

pub type Key = (i32, i32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub look: u16,
    pub face: u8,
    pub gait: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub code: u32,
    pub x: i32,
    pub y: i32,
    pub look: Look,
}

#[derive(Clone, Debug, Default)]
pub struct Player {
    pub peer: String,
    pub nickname: String,
    pub battle: bool,
    pub color: Option<String>,
    pub pose: Option<Pose>,
    pub raw: Option<Pose>,
}

pub fn map_code(game: &str, map: &str) -> u32 {
    let bytes = game.bytes().chain(*b":").chain(map.bytes());
    !bytes.fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            crc >> 1 ^ if crc & 1 == 0 { 0 } else { 0xEDB8_8320 }
        })
    })
}

pub fn key_of(code: u32) -> Key {
    ((2 + code % ZONES) as i32, ((code >> 10) % LIMIT) as i32)
}

impl Place {
    pub fn pose(&self) -> Option<Pose> {
        let tiles = 0..TILES;
        if !tiles.contains(&self.x) || !tiles.contains(&self.y) {
            return None;
        }
        let (zone, height) = key_of(self.code);
        let extra = i32::from(self.look.face & 7) | i32::from(self.look.gait & 7) << 3;
        Some(Pose {
            zone,
            x: self.x << 16 | i32::from(self.look.look),
            height,
            z: self.y << 16 | extra,
            facing: 0,
            ..Pose::default()
        })
    }
}

fn decode(pose: &Pose) -> (Key, i32, i32, Look) {
    let look = Look {
        look: pose.x as u16,
        face: (pose.z & 7) as u8,
        gait: (pose.z >> 3 & 7) as u8,
    };
    ((pose.zone, pose.height), pose.x >> 16, pose.z >> 16, look)
}

fn seen(
    player: &Player,
    place: Option<&Place>,
    links: &HashMap<Key, (i32, i32)>,
) -> Option<(i32, i32, Look)> {
    let place = place?;
    if let Some(pose) = &player.pose {
        let (key, x, y, look) = decode(pose);
        if key == key_of(place.code) {
            return Some((x, y, look));
        }
    }
    let (key, x, y, look) = decode(player.raw.as_ref().filter(|_| place.pose().is_some())?);
    let (dx, dy) = links.get(&key)?;
    Some((x.saturating_add(*dx), y.saturating_add(*dy), look))
}

pub fn partners(
    players: Vec<Player>,
    place: Option<&Place>,
    links: &HashMap<Key, (i32, i32)>,
) -> Vec<Partner> {
    let players = players.into_iter().map(|player| {
        let seen = seen(&player, place, links);
        let look = seen.map(|(_, _, look)| look).unwrap_or_default();
        Partner {
            here: seen.is_some(),
            at: seen.map(|(x, y, _)| (x, y)),
            peer: player.peer,
            nickname: player.nickname,
            battle: player.battle,
            color: player.color,
            look: look.look,
            face: look.face,
            gait: look.gait,
            invited: None,
        }
    });
    players.collect()
}

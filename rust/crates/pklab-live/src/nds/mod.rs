mod battle4;
mod battle5;
mod cheats;
mod decode;
mod dialogue;
pub mod maps4;
pub mod maps5;
mod nitro;
mod order;
pub mod pc;
mod places4;
mod ram;
mod reader;
mod render;
mod rom;
#[cfg(test)]
mod tests;
mod watch;
pub mod water;

pub use cheats::{Cheat, Failure};
pub use decode::decode;
pub(crate) use decode::{individual_values, party_status};
pub use dialogue::Texts;
pub use ram::{MainRam, BASE, SIZE};
pub use reader::{Location, Reader, Snapshot};
pub use watch::Watch;

use crate::tables::DS_GAMES;
use ram::View;

pub const PARTY_SLOTS: u32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Battle {
    Pointed {
        foes: u32,
        inside: u32,
        flag: u32,
    },
    Fixed {
        foes: i32,
        wild: i32,
        flag: Option<u32>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Game {
    pub key: &'static str,
    pub gen: u8,
    pub slot: u32,
    pub root: u32,
    pub party: u32,
    pub battle: Battle,
    pub place: (i32, i32, i32),
    pub zones: u16,
    pub money: i32,
    pub items: i32,
    pub balls: Option<i32>,
    pub medicine: Option<i32>,
    pub repel: i32,
    pub held_balls: (i32, usize),
    pub dex: (i32, i32, u16),
}

const TITLE: u32 = 0x023F_FE00;
const TITLE_SIZE: usize = 12;
const LANGUAGE: u32 = TITLE + 15;

impl Game {
    pub fn all() -> &'static [Game] {
        DS_GAMES
    }

    pub fn of(key: &str) -> Option<&'static Game> {
        DS_GAMES.iter().find(|game| game.key == key)
    }

    pub fn detect(ram: &[u8]) -> Option<&'static Game> {
        Self::of_title(View::new(ram).bytes(TITLE, TITLE_SIZE).ok()?)
    }

    pub fn of_title(head: &[u8]) -> Option<&'static Game> {
        let raw = head.get(..TITLE_SIZE)?;
        let title = raw.split(|byte| *byte == 0).next()?;
        let end = title.iter().rposition(|byte| *byte != b' ')? + 1;
        let title = title.get(..end)?;
        DS_GAMES.iter().find(|game| game.key.as_bytes() == title)
    }

    pub fn boxes(&self) -> (i32, u32, u32) {
        match self.key {
            _ if self.gen == 5 => (-0x18A08, 0x1000, 24),
            "POKEMON PL" => (0xCE90, 0xFF0, 18),
            "POKEMON HG" | "POKEMON SS" => (0xF668, 0x1000, 18),
            _ => (0xC06C, 0xFF0, 18),
        }
    }

    pub fn is_sequel(&self) -> bool {
        matches!(self.key, "POKEMON B2" | "POKEMON W2")
    }
}

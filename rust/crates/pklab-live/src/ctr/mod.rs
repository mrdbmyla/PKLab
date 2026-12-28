mod battle;
pub mod camera;
mod cheats;
mod decode;
mod dialogue;
pub mod maps;
mod memory;
mod order;
mod reader;
#[cfg(test)]
mod tests;

pub use cheats::Failure;
pub use decode::decode;
pub use memory::{Memory, Span};
pub use reader::{Held, Reader, Snapshot, Spot};

use crate::tables::CTR_GAMES;

#[derive(Debug, PartialEq, Eq)]
pub struct Game {
    pub key: &'static str,
    pub title: u64,
    pub gen: u8,
    pub party: u32,
    pub event: u32,
    pub battle: (u32, u32),
    pub me: u32,
    pub zone: u32,
    pub money: u32,
    pub items: (u32, u32),
    pub medicine: (u32, u32),
    pub key_items: (u32, u32),
    pub repel: (u32, u16),
    pub exp_all: (u32, u8),
    pub exp_code: u32,
    pub clock: Option<u32>,
    pub dex: (u32, u16),
    pub boxes: (u32, u32),
}

const MODDED: u64 = 0x8000_0000;
const MOD_MARK: u64 = 0xFF00_0000;

impl Game {
    fn position(&self) -> Option<u32> {
        match self.key {
            "POKEMON Y" | "POKEMON X" => Some(0x08C6_7190),
            "POKEMON OR" | "POKEMON AS" => Some(0x08C6_A7C0),
            "POKEMON S" | "POKEMON M" => Some(0x006A_5014),
            "POKEMON US" | "POKEMON UM" => Some(0x006D_6014),
            _ => None,
        }
    }

    pub fn all() -> &'static [Game] {
        CTR_GAMES
    }

    pub fn of(key: &str) -> Option<&'static Game> {
        CTR_GAMES.iter().find(|game| game.key == key)
    }

    pub fn of_title(title: u64) -> Option<&'static Game> {
        let base = if title & MODDED == 0 {
            title
        } else {
            title & !MOD_MARK
        };
        CTR_GAMES.iter().find(|game| game.title == base)
    }

    fn slots(&self, raw: &[u8]) -> impl Iterator<Item = (u16, u16)> + '_ {
        let packed = self.gen == 7;
        let words: Vec<u32> = raw
            .as_chunks()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect();
        words.into_iter().map(move |word| {
            if packed {
                ((word & 0x3FF) as u16, (word >> 10 & 0x3FF) as u16)
            } else {
                (word as u16, (word >> 16) as u16)
            }
        })
    }
}

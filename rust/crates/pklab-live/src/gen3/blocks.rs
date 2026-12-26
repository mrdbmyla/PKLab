use super::config::{Config, Game, Place};
use super::party::{byte, decode, read_party, RawMon, MON_SIZE};
use super::Reader;
use crate::console::Console;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

const WORK_RAM: Range<u32> = 0x0200_0000..0x0204_0000;
pub(super) const FIRST_BLOCK: Range<u32> = 0x0200_0000..0x0203_C000;
const FIRST_BLOCK_SIZE: u64 = 0x4000;
const SEARCH_EVERY: f64 = 2.0;
const MISS_SECONDS: i64 = 3;
const DEFAULT_OFFSET: u32 = 0x238;
pub(super) const FRENCH_SHIFT: u32 = 0x10;
const EMPTY_BEFORE_CLEAR: u32 = 4;
pub(super) const EMERALD_PARTY: u32 = 0x0202_44EC;

#[derive(Default)]
pub(super) struct Blocks {
    seen: HashMap<u32, (u32, u16)>,
    picked: Option<u32>,
}

pub(super) struct BagCache {
    first: u32,
    key: u32,
    second: u32,
}

pub(super) struct BagMiss {
    first: u32,
    at: i64,
}

fn linked_blocks(console: &mut dyn Console, pointers: [u32; 3]) -> Option<(u32, u32)> {
    pointers.into_iter().find_map(|pointer| {
        let [first, second, third] = [0, 4, 8].map(|i| console.load32(pointer + i));
        let linked = FIRST_BLOCK.contains(&first)
            && first.checked_sub(second) == Some(0xFA4)
            && third.checked_sub(first) == Some(0x3DE8);
        linked.then_some((first, second))
    })
}

pub(super) fn storage(console: &mut dyn Console, config: &Config) -> Option<u32> {
    match config.place {
        Place::Candidates { first, .. } => {
            let (block, _) = linked_blocks(console, first)?;
            block.checked_add(0x3DE8)
        }
        Place::Pointers { first, .. } => {
            let block = console.load32(first);
            let storage = console.load32(first + 8);
            (FIRST_BLOCK.contains(&block) && storage.checked_sub(block) == Some(0x3E08))
                .then_some(storage)
        }
        Place::Fixed { .. } => Some(0x0203_00A0),
    }
}

fn key_fits(console: &mut dyn Console, config: &Config, first: u32, key: u32) -> bool {
    let base = first.wrapping_add(config.items.at);
    (0..config.items.slots).all(|slot| {
        let at = base.wrapping_add(slot * 4);
        let item = console.load16(at);
        let quantity = console.load16(at.wrapping_add(2)) ^ key as u16;
        if item == 0 {
            quantity == 0
        } else {
            (1..=99).contains(&quantity)
        }
    })
}

fn searched_key(
    console: &mut dyn Console,
    config: &Config,
    first: u32,
    key_at: u32,
) -> Option<(u32, u32)> {
    (0x0300_0000..0x0300_8000).step_by(4).find_map(|at| {
        let second = console.load32(at);
        if !WORK_RAM.contains(&second) {
            return None;
        }
        let key = console.load32(second.wrapping_add(key_at));
        key_fits(console, config, first, key).then_some((key, second))
    })
}

pub(super) fn resolve_key(console: &mut dyn Console, config: &Config, first: u32) -> Option<u32> {
    if key_fits(console, config, first, 0) {
        return Some(0);
    }
    let key_at = match config.place {
        Place::Fixed { .. } => return None,
        Place::Candidates { key, .. } => key,
        Place::Pointers { second, key, .. } => {
            let second = console.load32(second);
            let found = console.load32(second.wrapping_add(key));
            if key_fits(console, config, first, found) {
                return Some(found);
            }
            key
        }
    };
    searched_key(console, config, first, key_at).map(|(key, _)| key)
}

impl Reader {
    pub(super) fn first_block(&mut self, console: &mut dyn Console, config: &Config) -> u32 {
        let pointers = match config.place {
            Place::Fixed { first, .. } => return first,
            Place::Pointers { first, .. } => return console.load32(first),
            Place::Candidates { first, .. } => first,
        };
        if let Some((first, _)) = linked_blocks(console, pointers) {
            return first;
        }
        let values = pointers.map(|pointer| console.load32(pointer));
        for value in values {
            if FIRST_BLOCK.contains(&value) {
                let sign = (console.load32(value), console.load16(value + 4));
                let before = self.blocks.seen.insert(value, sign);
                if before.is_some_and(|before| before != sign) {
                    self.blocks.picked = Some(value);
                }
            }
        }
        if let Some(picked) = self.blocks.picked.filter(|picked| values.contains(picked)) {
            return picked;
        }
        let party = |value: &u32| decode(console, value.wrapping_add(config.party)).is_some();
        if let Some(found) = values.into_iter().find(party) {
            return found;
        }
        let position = |value: &u32| {
            FIRST_BLOCK.contains(value) && {
                let (x, y) = (console.load16(*value), console.load16(value + 2));
                x < 1000 && y < 1000 && byte(console, value + 4) <= 42 && (x > 0 || y > 0)
            }
        };
        let [fallback, ..] = values;
        values.into_iter().find(position).unwrap_or(fallback)
    }

    pub(super) fn save_party_offset(&self) -> u32 {
        self.party_offset.unwrap_or(DEFAULT_OFFSET)
    }

    fn emerald_party(&mut self, console: &mut dyn Console, first: u32) -> Vec<RawMon> {
        let party = read_party(console, EMERALD_PARTY);
        if !party.is_empty() {
            return party;
        }
        let last = self.save_party_offset();
        let others = (0x200..=0x280).step_by(4).filter(|offset| *offset != last);
        for offset in [last].into_iter().chain(others) {
            let party = read_party(console, first.wrapping_add(offset));
            if !party.is_empty() {
                self.party_offset = Some(offset);
                return party;
            }
        }
        vec![]
    }

    fn steady_party(&mut self, console: &mut dyn Console, first: u32) -> Vec<RawMon> {
        let party = self.emerald_party(console, first);
        if !party.is_empty() {
            self.last_party = party;
            self.missed_parties = 0;
        } else {
            self.missed_parties = self.missed_parties.saturating_add(1);
            if self.missed_parties >= EMPTY_BEFORE_CLEAR {
                self.last_party.clear();
            }
        }
        self.last_party.clone()
    }

    pub(super) fn player_party(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        first: u32,
        now: f64,
    ) -> (Vec<RawMon>, u32) {
        if config.game == Game::Emerald {
            return (self.steady_party(console, first), config.enemy);
        }
        let live = self.live_party(console, config, first, now);
        let party = live.unwrap_or(first.wrapping_add(config.party));
        let enemy = live
            .zip(config.enemy_from_party)
            .map(|(live, gap)| live.wrapping_add_signed(gap));
        (read_party(console, party), enemy.unwrap_or(config.enemy))
    }

    pub(super) fn live_party(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        first: u32,
        now: f64,
    ) -> Option<u32> {
        let places = config.fixed_party().map(|at| [at, at + FRENCH_SHIFT]);
        let fixed = places.into_iter().flatten().find(|at| {
            let count = byte(console, at.wrapping_add_signed(config.count_from_party));
            count != 0 && read_party(console, *at).len() == usize::from(count)
        });
        if fixed.is_some() {
            self.live_party = fixed;
            return fixed;
        }
        self.live_party = self.live_party.filter(|at| decode(console, *at).is_some());
        if self.live_party.is_some() {
            return self.live_party;
        }
        let recent = |last: f64| now - last < SEARCH_EVERY;
        if self.last_search.is_some_and(recent) {
            return None;
        }
        self.last_search = Some(now);
        let saved = read_party(console, first.wrapping_add(config.party));
        let pids: HashSet<u32> = saved.iter().map(|mon| mon.pid).collect();
        self.live_party = if pids.is_empty() {
            let at = config.fixed_party()?;
            decode(console, at).map(|_| at)
        } else {
            let save = u64::from(first)..u64::from(first) + FIRST_BLOCK_SIZE;
            let ranges = [0x0200_0000..=0x0203_FF9C, 0x0300_0000..=0x0300_7F9C_u32];
            let mut places = ranges.into_iter().flat_map(|range| range.step_by(4));
            places.find(|at| {
                pids.contains(&console.load32(*at))
                    && !save.contains(&u64::from(*at))
                    && decode(console, *at).is_some()
                    && !decode(console, at - MON_SIZE).is_some_and(|mon| pids.contains(&mon.pid))
            })
        };
        self.live_party
    }

    pub(super) fn resolve_bag(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        first: u32,
        now: f64,
    ) -> Option<(u32, u32)> {
        let known = self.bag.take().filter(|bag| bag.first == first);
        let known = known.filter(|bag| key_fits(console, config, first, bag.key));
        if let Some(bag) = known {
            let found = (bag.key, bag.second);
            self.bag = Some(bag);
            return Some(found);
        }
        let (key, second) = match config.place {
            Place::Fixed { second, .. } => (0, second),
            Place::Pointers { second, key, .. } => {
                let second = console.load32(second);
                (console.load32(second.wrapping_add(key)), second)
            }
            Place::Candidates {
                first: pointers,
                key,
            } => match linked_blocks(console, pointers) {
                Some((_, second)) => (console.load32(second.wrapping_add(key)), second),
                None => self.searched_bag(console, config, first, key, now)?,
            },
        };
        if !key_fits(console, config, first, key) {
            return None;
        }
        self.bag = Some(BagCache { first, key, second });
        Some((key, second))
    }

    fn searched_bag(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        first: u32,
        key_at: u32,
        now: f64,
    ) -> Option<(u32, u32)> {
        let now = now.floor() as i64;
        let recent = |miss: &BagMiss| miss.first == first && (now - miss.at).abs() < MISS_SECONDS;
        if self.bag_miss.as_ref().is_some_and(recent) {
            return None;
        }
        let found = searched_key(console, config, first, key_at);
        if found.is_none() {
            self.bag_miss = Some(BagMiss { first, at: now });
        }
        found
    }
}

use super::battle::{field, find_table, refresh, TABLE};
use super::decode::{decode, EGG, STATS, STATS_SIZE};
use super::dialogue;
use super::memory::{block, exactly, Memory};
use super::order::{check_free, EVENT_BACK, EVENT_SIZE};
use super::Game;
use crate::bytes::{array, u16_at, u32_at};
use crate::live::{numbers, Balls};
use crate::mon::Mon;
use crate::nds::PARTY_SLOTS;
use pklab_save::pk::{pk6_decrypt, pk6_sum_ok, PK6_BOX};
use std::collections::{BTreeSet, HashMap};

pub(super) const SLOT: usize = 0x1E4;
pub(super) const PARTY_MON: usize = STATS + STATS_SIZE;
pub(super) const PLACES: usize = PARTY_SLOTS as usize;
const PARTY: usize = SLOT * (PLACES - 1) + PARTY_MON;
pub(super) const LIST_BACK: u32 = 0x8C;
pub(super) const LIST_SIZE: usize = 4 * PLACES + 1;
pub(super) const HOLDER_BACK: u32 = 0x40;
const BOX_MONS: usize = 30;
const DETECT_EVERY: f64 = 1.0;
const SCAN_EVERY: f64 = 0.5;
const CLOCK_BACK: u32 = 0x48;
const CLOCK_SIZE: usize = 0x50;
const CLOCK_MARK: &[u8] = &[0x11, 0x09, 0x11, 0x20];
const LONGEST_SHIFT: u64 = 48 * 3600;
const WORLD_LIMIT: f32 = 70_000.0;
const SEX: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub zone: u16,
    pub point: [f32; 3],
    pub is_girl: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub party: Vec<Mon>,
    pub foes: Vec<Mon>,
    pub wild: Option<bool>,
    pub zone: Option<u16>,
}

#[derive(Default)]
pub struct Reader {
    pub(super) game: Option<&'static Game>,
    lost: bool,
    detected: f64,
    table: Option<u32>,
    scanned: f64,
    talk: Option<u32>,
    talk_tried: f64,
    announced: Option<(u32, u32)>,
    pub(super) exp_at: Option<u32>,
    pub(super) exp_old: Option<[u8; 8]>,
    pub(super) exp_kept: bool,
}

fn list(game: &Game) -> (u32, usize) {
    (game.party - LIST_BACK, LIST_SIZE)
}

pub(super) fn listed(game: &Game, raw: &[u8]) -> Option<Vec<usize>> {
    let (words, count) = raw.split_at_checked(4 * PLACES)?;
    let first = game.party - HOLDER_BACK;
    let mut places = vec![];
    for word in words.as_chunks().0 {
        let from = u32::from_le_bytes(*word).checked_sub(first)? as usize;
        let place = from / SLOT;
        if !from.is_multiple_of(SLOT) || place >= PLACES || places.contains(&place) {
            return None;
        }
        places.push(place);
    }
    let count = usize::from(*count.first()?);
    places.get(..count).map(<[usize]>::to_vec)
}

fn order(game: &Game, raw: Option<Vec<u8>>) -> Vec<usize> {
    let listed = raw.and_then(|raw| listed(game, &raw));
    listed.unwrap_or_else(|| (0..PLACES).collect())
}

pub(super) fn places(memory: &mut dyn Memory, game: &Game) -> Vec<u32> {
    let (at, size) = list(game);
    let order = order(game, block(memory, at, size)).into_iter();
    order.map(|i| game.party + (SLOT * i) as u32).collect()
}

fn party(raw: &[u8], order: &[usize]) -> Vec<Mon> {
    let slots = order
        .iter()
        .map(|i| raw.get(SLOT * i..SLOT * i + PARTY_MON));
    slots.map_while(|raw| decode(raw?, STATS)).collect()
}

fn is_wild(foes: &[Mon], me: Option<(u16, u16)>) -> Option<bool> {
    let me = me.filter(|_| !foes.is_empty())?;
    Some(foes.iter().all(|foe| foe.trainer == Some(me)))
}

impl Game {
    pub fn boxed_matches(
        &self,
        memory: &mut dyn Memory,
        targets: &HashMap<u32, u16>,
    ) -> Option<BTreeSet<u32>> {
        let (at, pages) = self.boxes;
        let raw = block(memory, at, pages as usize * BOX_MONS * PK6_BOX)?;
        let mut found = BTreeSet::new();
        for cell in raw.as_chunks::<PK6_BOX>().0 {
            let pk = pk6_decrypt(cell);
            if !pk6_sum_ok(&pk) {
                return None;
            }
            let (species, pid) = (u16_at(&pk, 8)?, u32_at(&pk, 0x18)?);
            let is_egg = u32_at(&pk, 0x74)? & EGG != 0;
            if !is_egg && targets.get(&pid) == Some(&species) {
                found.insert(pid);
            }
        }
        Some(found)
    }
}

impl Reader {
    pub fn game(&self) -> Option<&'static Game> {
        self.game.filter(|_| !self.lost)
    }

    pub fn watch(&mut self, title: Option<u64>, now: f64) -> Option<(&'static Game, bool)> {
        if let Some(game) = self.game() {
            return Some((game, false));
        }
        if now - self.detected < DETECT_EVERY {
            return None;
        }
        self.detected = now;
        self.lost = false;
        self.game = title.and_then(Game::of_title);
        self.game.map(|game| (game, true))
    }

    pub fn spot(&self, memory: &mut dyn Memory) -> Option<Spot> {
        let game = self.game()?;
        let position = game.position()?;
        let raw = memory.read(&[
            (game.event - EVENT_BACK, EVENT_SIZE),
            (game.zone, 2),
            (position, 12),
            (game.me + SEX, 1),
        ]);
        let event = raw
            .first()?
            .as_ref()
            .filter(|bytes| bytes.len() == EVENT_SIZE)?;
        check_free(game, event).ok()?;
        let zone = raw.get(1)?.as_ref().filter(|bytes| bytes.len() == 2)?;
        let point = raw.get(2)?.as_ref().filter(|bytes| bytes.len() == 12)?;
        let is_girl = raw.get(3)?.as_deref() == Some(&[1]);
        let zone = u16_at(zone, 0)?;
        if zone == 0 || zone == u16::MAX {
            return None;
        }
        let point = [
            f32::from_le_bytes(array(point, 0)?),
            f32::from_le_bytes(array(point, 4)?),
            f32::from_le_bytes(array(point, 8)?),
        ];
        point
            .iter()
            .all(|value| value.is_finite() && value.abs() < WORLD_LIMIT)
            .then_some(Spot {
                zone,
                point,
                is_girl,
            })
    }

    pub fn snapshot(&mut self, memory: &mut dyn Memory, now: f64) -> Option<Snapshot> {
        let game = self.game()?;
        let mut spans = vec![
            list(game),
            (game.party, PARTY),
            (game.me, 4),
            (game.zone, 2),
        ];
        spans.extend(self.table.map(|table| (table, TABLE)));
        let mut raws = exactly(memory, &spans);
        let mut next = || raws.next().flatten();
        let (list, raw, me, zone, table) = (next(), next(), next(), next(), next());
        drop(raws);
        let Some(raw) = raw else {
            self.lost = true;
            return None;
        };
        let mut party = party(&raw, &order(game, list));
        let me = me.and_then(|raw| Some((u16_at(&raw, 0)?, u16_at(&raw, 2)?)));
        let me = me.filter(|me| *me != (0, 0));
        let foes = self.foes(memory, game, table, &mut party, me, now);
        Some(Snapshot {
            wild: is_wild(&foes, me),
            party,
            foes,
            zone: zone.and_then(|raw| u16_at(&raw, 0)),
        })
    }

    fn foes(
        &mut self,
        memory: &mut dyn Memory,
        game: &Game,
        known: Option<Vec<u8>>,
        party: &mut [Mon],
        me: Option<(u16, u16)>,
        now: f64,
    ) -> Vec<Mon> {
        let known = known.zip(self.table);
        let mut found = known.and_then(|(raw, table)| field(memory, game, table, &raw));
        if found.is_none() {
            self.table = None;
            if now - self.scanned < SCAN_EVERY {
                return vec![];
            }
            self.scanned = now;
            self.table = find_table(memory, game);
            found = self.table.and_then(|table| {
                let raw = block(memory, table, TABLE)?;
                field(memory, game, table, &raw)
            });
        }
        let Some(mut found) = found else {
            self.table = None;
            return vec![];
        };
        refresh(party, found.mine);
        let wild = is_wild(&found.foes, me) == Some(true);
        if !wild {
            self.mark_announced(memory, &mut found.foes, &found.bench, now);
        }
        if found.foes.len() > 1 && wild {
            for foe in found.foes.iter_mut().filter(|foe| foe.hp > 0) {
                foe.active = true;
            }
        }
        found.foes
    }

    fn mark_announced(
        &mut self,
        memory: &mut dyn Memory,
        foes: &mut [Mon],
        places: &[u32],
        now: f64,
    ) {
        let known = self.announced.take();
        let Some((down, bench)) = foes.split_first_mut().filter(|(foe, _)| foe.hp == 0) else {
            return;
        };
        let mut bench: Vec<_> = bench.iter_mut().zip(places.iter().skip(1)).collect();
        bench.retain(|(foe, _)| foe.hp > 0);
        let Some(down) = down.pid.filter(|_| !bench.is_empty()) else {
            return;
        };
        let known = known.filter(|(old, _)| *old == down).map(|(_, next)| next);
        let next = known.or_else(|| {
            let name = self.sent(memory, now).filter(|name| !name.is_empty())?;
            let mut named = bench
                .iter()
                .filter(|(_, place)| dialogue::nickname(memory, **place).as_ref() == Some(&name));
            let (foe, _) = named.next()?;
            foe.pid.filter(|_| named.next().is_none())
        });
        let mut same = bench.iter_mut().filter(|(foe, _)| foe.pid == next);
        if let (Some(next), Some((foe, _)), None) = (next, same.next(), same.next()) {
            foe.announced = Some(true);
            self.announced = Some((down, next));
        }
    }

    fn sent(&mut self, memory: &mut dyn Memory, now: f64) -> Option<Vec<u16>> {
        let table = self.table?;
        if let Some(found) = self.talk.and_then(|at| dialogue::sent(memory, table, at)) {
            return found;
        }
        self.talk = None;
        if now - self.talk_tried < SCAN_EVERY {
            return None;
        }
        self.talk_tried = now;
        self.talk = dialogue::find(memory, table);
        self.talk
            .and_then(|at| dialogue::sent(memory, table, at))
            .flatten()
    }

    pub fn held(&self, memory: &mut dyn Memory) -> Held {
        let Some(game) = self.game else {
            return Held::default();
        };
        let (dex, last) = game.dex;
        let (at, count) = game.items;
        let mut spans = vec![
            (at, 4 * count as usize),
            (dex, usize::from(last).div_ceil(8)),
        ];
        let clock = game
            .clock
            .map(|at| (at.wrapping_sub(CLOCK_BACK), CLOCK_SIZE));
        spans.extend(clock);
        let mut raws = exactly(memory, &spans);
        let mut next = || raws.next().flatten();
        Held {
            balls: next().map(|raw| {
                let slots = game.slots(&raw).filter(|(id, count)| {
                    *count != 0 && matches!(id, 1..=16 | 492..=500 | 576 | 851)
                });
                slots.collect()
            }),
            owned: next().map(|raw| numbers(&raw, last)),
            shift: next().and_then(|raw| shift(&raw)),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    pub balls: Option<Balls>,
    pub owned: Option<BTreeSet<u16>>,
    pub shift: Option<u8>,
}

fn shift(raw: &[u8]) -> Option<u8> {
    let seconds = u64::from_le_bytes(array(raw, CLOCK_BACK as usize)?);
    let sound = raw.starts_with(CLOCK_MARK) && seconds <= LONGEST_SHIFT;
    sound.then_some((seconds / 3600 % 24) as u8)
}

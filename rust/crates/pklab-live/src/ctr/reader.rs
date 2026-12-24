use super::battle::{field, find_table, refresh, TABLE};
use super::decode::{decode, STATS, STATS_SIZE};
use super::memory::{block, exactly, Memory};
use super::Game;
use crate::bytes::{array, u16_at};
use crate::live::{numbers, Balls};
use crate::mon::Mon;
use crate::nds::PARTY_SLOTS;
use std::collections::BTreeSet;

pub(super) const SLOT: usize = 0x1E4;
pub(super) const PARTY_MON: usize = STATS + STATS_SIZE;
const PARTY: usize = SLOT * (PARTY_SLOTS as usize - 1) + PARTY_MON;
const DETECT_EVERY: f64 = 1.0;
const SCAN_EVERY: f64 = 0.5;
const CLOCK_BACK: u32 = 0x48;
const CLOCK_SIZE: usize = 0x50;
const CLOCK_MARK: &[u8] = &[0x11, 0x09, 0x11, 0x20];
const LONGEST_SHIFT: u64 = 48 * 3600;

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
    pub(super) exp_at: Option<u32>,
    pub(super) exp_old: Option<[u8; 8]>,
    pub(super) exp_kept: bool,
}

fn party(raw: &[u8]) -> Vec<Mon> {
    let slots = (0..PARTY_SLOTS as usize).map(|i| raw.get(SLOT * i..SLOT * i + PARTY_MON));
    slots.map_while(|raw| decode(raw?, STATS)).collect()
}

fn is_wild(foes: &[Mon], me: Option<(u16, u16)>) -> Option<bool> {
    let me = me.filter(|_| !foes.is_empty())?;
    Some(foes.iter().all(|foe| foe.trainer == Some(me)))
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

    pub fn snapshot(&mut self, memory: &mut dyn Memory, now: f64) -> Option<Snapshot> {
        let game = self.game()?;
        let mut spans = vec![(game.party, PARTY), (game.me, 4), (game.zone, 2)];
        spans.extend(self.table.map(|table| (table, TABLE)));
        let mut raws = exactly(memory, &spans);
        let mut next = || raws.next().flatten();
        let (raw, me, zone, table) = (next(), next(), next(), next());
        drop(raws);
        let Some(raw) = raw else {
            self.lost = true;
            return None;
        };
        let mut party = party(&raw);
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
        if found.foes.len() > 1 && is_wild(&found.foes, me) == Some(true) {
            for foe in found.foes.iter_mut().filter(|foe| foe.hp > 0) {
                foe.active = true;
            }
        }
        found.foes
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

use super::ram::{in_ram, View};
use super::reader::{moved, Reader};
use super::Battle;
use crate::bytes::{array, u16_at, u32_at};
use crate::mon::{Mon, Stages};
use std::collections::BTreeSet;

const FIGHTER: usize = 0x7A;
const ITEM_AT: usize = 0x78;
const LAST_ITEM: u16 = 536;
const PID_AT: u32 = 0x68;
const LAST_MOVE: u16 = 467;
const MOST_PP: u8 = 64;
const MOST_MISSES: u32 = 3;
const SCAN_EVERY: f64 = 1.0;
const TWO_TEAMS: u32 = 8 | 16;

fn live_moves(raw: &[u8]) -> Option<([u16; 4], [u8; 4])> {
    let moves = [0x0C, 0x0E, 0x10, 0x12].map(|at| u16_at(raw, at).unwrap_or_default());
    let pp: [u8; 4] = array(raw, 0x2C)?;
    let [first, ..] = moves;
    let odd = |(id, pp): (&u16, &u8)| *id > LAST_MOVE || *pp > MOST_PP || (*id == 0 && *pp != 0);
    (first != 0 && !moves.iter().zip(&pp).any(odd)).then_some((moves, pp))
}

pub(super) fn stages(raw: [u8; 7]) -> Option<Stages> {
    let known = raw.iter().all(|stage| *stage <= 12);
    known.then(|| raw.map(|stage| stage as i8 - 6))
}

fn follow(view: View, at: u32, mon: &mut Mon) -> bool {
    let read = || {
        let raw = view.bytes(at, FIGHTER).ok()?;
        let (hp, most) = (u32_at(raw, 0x4C)?, u32_at(raw, 0x50)?);
        let same = u16_at(raw, 0)? == mon.species
            && Some(most) == mon.hp_max.map(u32::from)
            && u32_at(raw, 0x68) == mon.pid;
        (same && hp <= most).then_some((raw, hp as u16))
    };
    let Some((raw, hp)) = read() else {
        return false;
    };
    mon.hp = hp;
    mon.status = u32_at(raw, 0x6C).unwrap_or_default() & 0xFF;
    if let Some((moves, pp)) = live_moves(raw) {
        (mon.moves, mon.pp) = (Some(moves), Some(pp));
    }
    let held = u16_at(raw, ITEM_AT).filter(|item| *item <= LAST_ITEM);
    mon.item = held.unwrap_or(mon.item);
    mon.stages = array(raw, 0x19).and_then(stages).or(mon.stages);
    mon.active = true;
    true
}

impl Reader {
    pub(super) fn second_team(&self, view: View, foes: u32) -> Vec<Mon> {
        let Battle::Pointed { inside, .. } = self.game.battle else {
            return vec![];
        };
        let read = || {
            let words = view.words::<5>(foes.wrapping_sub(inside)).ok()?;
            let [kind, _, first, _, other] = words;
            let paired = first == foes.wrapping_sub(8) && kind & TWO_TEAMS != 0;
            if !paired || !in_ram(other) {
                return None;
            }
            self.read_party(view, other.wrapping_add(8)).ok()?
        };
        read().unwrap_or_default()
    }

    pub(super) fn is_wild4(&self, view: View, foes: &[Mon], party: u32) -> Option<bool> {
        if foes.len() > 2 {
            return None;
        }
        let me = moved(party, self.game.money - 4);
        let me = (view.u16(me).ok()?, view.u16(me.wrapping_add(2)).ok()?);
        Some(foes.iter().all(|mon| mon.trainer == Some(me)))
    }

    pub(super) fn follow_live4(
        &mut self,
        view: View,
        foes: &mut [Mon],
        party: &mut [Mon],
        now: f64,
    ) {
        let mut missing = vec![];
        let slots: BTreeSet<u32> = self.live.values().copied().collect();
        for mon in foes.iter_mut().chain(party) {
            let Some(pid) = mon.pid else {
                continue;
            };
            match slots.iter().find(|at| follow(view, **at, mon)) {
                Some(at) => {
                    self.live.insert(pid, *at);
                }
                None => missing.push((pid, mon)),
            }
        }
        missing.retain(|(pid, _)| self.missed.get(pid).copied().unwrap_or(0) < MOST_MISSES);
        if missing.is_empty() || now - self.scanned < SCAN_EVERY {
            return;
        }
        self.scanned = now;
        for (pid, mon) in missing {
            let mut places = view.addresses_of(pid).map(|at| at.wrapping_sub(PID_AT));
            match places.find(|at| follow(view, *at, mon)) {
                Some(at) => {
                    self.live.insert(pid, at);
                    self.missed.remove(&pid);
                }
                None => *self.missed.entry(pid).or_default() += 1,
            }
        }
    }
}

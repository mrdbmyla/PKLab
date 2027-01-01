use super::battle4::stages;
use super::dialogue::{self, Texts};
use super::ram::{is_pointer, Read, Unreadable, View};
use super::reader::{same_mon, Identity, Reader};
use super::LANGUAGE;
use crate::bytes::{array, u16_at, u32_at};
use crate::engine::species_name;
use crate::mon::{Mon, Stages};
use pklab_save::mon::Decoded;
use pklab_save::pk::decode_pk45;
use pklab_save::text::casefold;
use std::collections::HashSet;
use std::sync::Arc;

const FIGHTER: usize = 0x13C;
const MOVES_AT: usize = 0x104;
const MOVE_SIZE: usize = 14;
const LAST_MOVE: u16 = 1000;
const LAST_ITEM: u16 = 638;
const MOST_PP: u8 = 64;
const MOST_MISSES: u32 = 3;
const SCAN_EVERY: f64 = 1.0;
const GROUP: usize = 0x1C;
const GROUPS: usize = 6;
const COUNT_AT: usize = 0x18;
const TRIPLE: u8 = 3;
const FIRST_DELAY: f64 = 0.3;
const LAST_DELAY: f64 = 2.4;

pub(super) struct Dialogue {
    core: Option<u32>,
    scan_at: f64,
    delay: f64,
    last: Option<String>,
}

impl Default for Dialogue {
    fn default() -> Self {
        Self {
            core: None,
            scan_at: 0.0,
            delay: FIRST_DELAY,
            last: None,
        }
    }
}

type Moves = ([u16; 4], [u8; 4], [u8; 4]);

struct Live {
    hp: u16,
    item: Option<u16>,
    status: u32,
    moves: Option<Moves>,
    stages: Option<Stages>,
}

fn live_status(raw: &[u8]) -> Option<u32> {
    let word = |i: usize| u32_at(raw, 0x20 + 4 * i);
    let on = |word: u32| word & 7 != 0;
    let sleep = word(1)?;
    Some(if on(sleep) {
        (sleep >> 3 & 0xFF).clamp(1, 7)
    } else if on(word(2)?) {
        0x20
    } else if on(word(0)?) {
        0x40
    } else if on(word(3)?) {
        0x10
    } else if on(word(4)?) {
        0x08
    } else {
        0
    })
}

fn live_moves(raw: &[u8]) -> Option<Moves> {
    let (mut moves, mut pp, mut most) = ([0; 4], [0; 4], [0; 4]);
    let cells = moves.iter_mut().zip(&mut pp).zip(&mut most);
    for (i, ((id, left), limit)) in cells.enumerate() {
        let at = MOVES_AT + MOVE_SIZE * i;
        *id = u16_at(raw, at)?;
        [*left, *limit] = array(raw, at + 2)?;
        let odd = *id > LAST_MOVE || u16_at(raw, at + 6)? != *id;
        let odd = odd || *left > *limit || *limit > MOST_PP;
        if odd || (*id == 0) != (*limit == 0) {
            return None;
        }
    }
    let [first, ..] = moves;
    (first != 0).then_some((moves, pp, most))
}

fn live_stages(raw: &[u8]) -> Option<Stages> {
    let [atk, def, spa, spd, spe, accuracy, evasion] = array(raw, 0xFC)?;
    stages([atk, def, spe, spa, spd, accuracy, evasion])
}

fn is_mon(raw: &[u8], mon: &Mon) -> bool {
    let word = |at: usize| u16_at(raw, at);
    let most = word(0xE);
    word(0xC) == Some(mon.species) && most == mon.hp_max && word(0x10) <= most
}

fn live(raw: &[u8]) -> Option<Live> {
    Some(Live {
        hp: u16_at(raw, 0x10)?,
        item: u16_at(raw, 0x12).filter(|item| *item <= LAST_ITEM),
        status: live_status(raw)?,
        moves: live_moves(raw),
        stages: live_stages(raw),
    })
}

fn put(mon: &mut Mon, live: Live) {
    (mon.hp, mon.status) = (live.hp, live.status);
    mon.item = live.item.unwrap_or(mon.item);
    if let Some((moves, pp, most)) = live.moves {
        (mon.moves, mon.pp, mon.pp_max) = (Some(moves), Some(pp), Some(most));
    }
    mon.stages = live.stages.or(mon.stages);
}

fn fighter_of(view: View, stored: u32, mon: &Mon) -> Option<(u32, Live)> {
    view.addresses_of(stored).find_map(|at| {
        let raw = view.bytes(at, FIGHTER).ok()?;
        is_mon(raw, mon).then(|| Some((at, live(raw)?)))?
    })
}

fn only(party: &[Mon], wanted: impl Fn(&Mon) -> bool) -> Option<usize> {
    let mut found = (0..party.len()).filter(|i| party.get(*i).is_some_and(&wanted));
    found.next().filter(|_| found.next().is_none())
}

fn living(foes: &[Mon]) -> Vec<(usize, Identity)> {
    let alive = foes.iter().enumerate().filter(|(_, mon)| mon.hp > 0);
    let named = alive.filter_map(|(i, mon)| Some((i, (mon.pid?, mon.species, mon.trainer?))));
    named.collect()
}

impl Reader {
    fn live_at(&self, view: View, at: u32, stored: u32, mon: &Mon) -> Option<Live> {
        let raw = view.bytes(at, FIGHTER).ok()?;
        let owner = u32_at(raw, 0)?;
        let owned = owner == stored || Some(&owner) == self.alias.get(&stored);
        (owned && is_mon(raw, mon)).then(|| live(raw))?
    }

    pub(super) fn follow_live5(
        &mut self,
        view: View,
        (foes_at, foes): (u32, &mut [Mon]),
        (party_at, party): (u32, &mut [Mon]),
        now: f64,
    ) {
        let size = self.game.slot as usize;
        let foes = (foes_at..).step_by(size).zip(foes);
        let party = (party_at..).step_by(size).zip(party);
        let mut missing = vec![];
        for (stored, mon) in foes.chain(party) {
            let known = self.live.get(&stored);
            match known.and_then(|at| self.live_at(view, *at, stored, mon)) {
                Some(live) => put(mon, live),
                None if self.missed.get(&stored).copied().unwrap_or(0) < MOST_MISSES => {
                    missing.push((stored, mon));
                }
                None => {}
            }
        }
        if missing.is_empty() || now - self.scanned < SCAN_EVERY {
            return;
        }
        self.scanned = now;
        for (stored, mon) in missing {
            let mut found = fighter_of(view, stored, mon);
            if let (None, Some(pid)) = (&found, mon.pid) {
                let copies = view.addresses_of(pid).filter(|copy| *copy != stored);
                for copy in copies {
                    found = fighter_of(view, copy, mon);
                    if found.is_some() {
                        self.alias.insert(stored, copy);
                        break;
                    }
                }
            }
            match found {
                Some((at, live)) => {
                    self.missed.remove(&stored);
                    self.live.insert(stored, at);
                    put(mon, live);
                }
                None => *self.missed.entry(stored).or_default() += 1,
            }
        }
    }

    fn slots(&self, view: View, party: u32, mine: bool) -> Vec<u32> {
        let (table, style) = if self.game.is_sequel() {
            (0x38F80, 0x76978)
        } else {
            (0x34E84, 0x71944)
        };
        let table = view.bytes(party.wrapping_add(table), GROUPS * GROUP);
        let (Ok(table), Ok(style)) = (table, view.u8(party.wrapping_add(style))) else {
            return vec![];
        };
        let word = |at: usize| u32_at(table, at).unwrap_or_default();
        let filled = |group: &usize| word(group * GROUP + COUNT_AT) != 0;
        let groups = (0..GROUPS).take_while(filled).count();
        let first = usize::from(!mine);
        match groups {
            2 if style <= TRIPLE => {
                let shown = usize::from(style + 1).min(3);
                (0..shown).map(|i| word(first * GROUP + 4 * i)).collect()
            }
            4 | 6 => {
                let side = (first..groups).step_by(2);
                side.map(|group| word(group * GROUP)).collect()
            }
            _ => vec![],
        }
    }

    pub(super) fn mark_mine(&self, view: View, party_at: u32, party: &mut [Mon]) {
        for at in self.slots(view, party_at, true) {
            let stored = view.u32(at).ok().filter(|_| is_pointer(at));
            let Some(stored) = stored.filter(|stored| is_pointer(*stored)) else {
                continue;
            };
            let Ok(Some(shown)) = self.decode(view, stored) else {
                continue;
            };
            let grown = |mon: &Mon| mon.pid == shown.pid && mon.trainer == shown.trainer;
            let place = only(party, |mon| same_mon(mon, &shown)).or_else(|| only(party, grown));
            if let Some(mon) = place.and_then(|place| party.get_mut(place)) {
                mon.active = true;
            }
        }
    }

    pub(super) fn mark_foes(
        &self,
        view: View,
        party: u32,
        foes_at: u32,
        foes: &mut Vec<Mon>,
    ) -> usize {
        let known = foes.len();
        let slots = self.slots(view, party, false);
        for at in &slots {
            let stored = view.u32(*at).ok().filter(|_| is_pointer(*at));
            let Some(stored) = stored.filter(|stored| is_pointer(*stored)) else {
                continue;
            };
            let place = stored
                .checked_sub(foes_at)
                .filter(|by| by % self.game.slot == 0);
            let place = place.map(|by| (by / self.game.slot) as usize);
            let mut newcomer = None;
            let index = match place.filter(|place| *place < known) {
                Some(index) => Some(index),
                None => {
                    let shown = self.decode(view, stored).ok().flatten();
                    let sound = |mon: &Mon| mon.hp_max.is_some() && mon.level.is_some();
                    let Some(shown) = shown.filter(sound) else {
                        continue;
                    };
                    let same = |mon: &Mon| same_mon(mon, &shown) && mon.species == shown.species;
                    let mut same = (0..foes.len()).filter(|i| foes.get(*i).is_some_and(same));
                    let first = same.next();
                    if same.next().is_some() {
                        continue;
                    }
                    if first.is_none() {
                        newcomer = Some(shown);
                    }
                    first
                }
            };
            let mon = match index {
                Some(index) => foes.get_mut(index),
                None => newcomer.as_mut(),
            };
            let Some(mon) = mon else {
                continue;
            };
            let Some(live) = self.live_at(view, *at, stored, mon) else {
                continue;
            };
            put(mon, live);
            mon.active = true;
            foes.extend(newcomer);
        }
        slots.len()
    }

    fn dialogue(&mut self, view: View, now: f64) -> Option<String> {
        if let Some(core) = self.dialogue.core {
            if let Some(text) = dialogue::shown_at(view, core) {
                return Some(text);
            }
            self.dialogue.core = None;
        }
        if now < self.dialogue.scan_at {
            return None;
        }
        self.dialogue.scan_at = now + self.dialogue.delay;
        self.dialogue.delay = LAST_DELAY.min(self.dialogue.delay * 2.0);
        let (core, text) = dialogue::find(view)?;
        self.dialogue.core = Some(core);
        self.dialogue.delay = FIRST_DELAY;
        self.dialogue.scan_at = now + FIRST_DELAY;
        Some(text)
    }

    fn named(
        &self,
        view: View,
        foes_at: u32,
        foes: &[Mon],
        living: &[(usize, Identity)],
        name: &str,
    ) -> Read<Vec<Identity>> {
        let mut found = vec![];
        for (i, identity) in living {
            let Some(mon) = foes.get(*i) else {
                continue;
            };
            if casefold(species_name(mon.species).unwrap_or_default()) == name {
                found.push(*identity);
                continue;
            }
            let at = foes_at.wrapping_add(*i as u32 * self.game.slot);
            let Ok(raw) = view.bytes(at, self.game.slot as usize) else {
                continue;
            };
            match decode_pk45(raw, 5) {
                Some(Decoded::Good(stored)) if Some(stored.pid) == mon.pid => {
                    if casefold(&stored.nickname) == name {
                        found.push(*identity);
                    }
                }
                Some(Decoded::Bad { pid, .. }) if pid == mon.pid => return Err(Unreadable),
                _ => {}
            }
        }
        Ok(found)
    }

    pub(super) fn mark_announced(
        &mut self,
        view: View,
        foes_at: u32,
        foes: &mut [Mon],
        slots: usize,
        texts: &mut dyn FnMut() -> Arc<Texts>,
        now: f64,
    ) -> Read<()> {
        let texts = texts();
        let french = texts.send_out.is_empty();
        if french && view.u8(LANGUAGE) != Ok(b'F') {
            return Ok(());
        }
        let living = living(foes);
        let is_active = |i: &usize| foes.get(*i).is_some_and(|mon| mon.active);
        let field = living.iter().filter(|(i, _)| is_active(i));
        let field: HashSet<Identity> = field.map(|(_, identity)| *identity).collect();
        let gone: HashSet<Identity> = self.field.difference(&field).copied().collect();
        self.announced.retain(|identity| {
            living.iter().any(|(_, alive)| alive == identity) && !gone.contains(identity)
        });
        self.field.clone_from(&field);

        let text = self.dialogue(view, now);
        let empty = text.as_ref().is_none_or(String::is_empty);
        if empty && self.dialogue.last.is_none() {
            return Ok(());
        }
        if let Some(text) = text.filter(|text| Some(text) != self.dialogue.last.as_ref()) {
            let choosing = !text.is_empty() && texts.is_choice(&text, french);
            if !choosing || !field.is_empty() {
                self.dialogue.last = Some(text.clone());
                if choosing {
                    self.announced = field;
                }
                let mut named = HashSet::new();
                for name in texts.sent_out(&text, french) {
                    let name = casefold(&name);
                    let name = name.trim_matches(dialogue::is_space);
                    let mut found = self.named(view, foes_at, foes, &living, name)?;
                    let bare = name.strip_prefix("a ").or(name.strip_prefix("an "));
                    if let (true, Some(bare)) = (found.is_empty(), bare) {
                        found = self.named(view, foes_at, foes, &living, bare)?;
                    }
                    if let [only] = found.as_slice() {
                        named.insert(*only);
                    }
                }
                if !named.is_empty() {
                    if slots <= 1 {
                        self.announced.clear();
                    }
                    self.announced.extend(named);
                }
            }
        }
        for (i, mon) in foes.iter_mut().enumerate() {
            let alive = living.iter().find(|(place, _)| *place == i);
            let told = alive.is_some_and(|(_, identity)| self.announced.contains(identity));
            mon.announced = Some(told);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nds::{Game, BASE, SIZE};

    #[test]
    fn a_lost_dialogue_is_searched_less_and_less_often() {
        let mut reader = Reader::new(Game::of("POKEMON B2").unwrap(), 8);
        let mut ram = vec![0; SIZE];
        let mut scans = 0;
        for (now, wanted) in [
            (10.0, 1),
            (10.31, 2),
            (10.7, 2),
            (11.0, 3),
            (12.0, 3),
            (12.3, 4),
            (14.0, 4),
        ] {
            let before = reader.dialogue.scan_at;
            assert_eq!(reader.dialogue(View::new(&ram), now), None);
            scans += u32::from(reader.dialogue.scan_at != before);
            assert_eq!(scans, wanted, "{now}");
        }
        crate::nds::tests::say(&mut ram, BASE + 0x10_0000, "OK");
        for now in [15.0, 15.0] {
            let text = reader.dialogue(View::new(&ram), now);
            assert_eq!(text.as_deref(), Some("OK"));
        }
        assert_eq!(reader.dialogue.scan_at, 15.0 + FIRST_DELAY);
        ram.fill(0);
        assert_eq!(reader.dialogue(View::new(&ram), 15.31), None);
        assert_eq!(reader.dialogue.scan_at, 15.31 + FIRST_DELAY);
    }
}

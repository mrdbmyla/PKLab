use super::battle5::Dialogue;
use super::cheats::Sites;
use super::dialogue::Texts;
use super::ram::{in_ram, Read, View};
use super::{decode, Battle, Game, PARTY_SLOTS};
use crate::bytes::u32_at;
use crate::mon::Mon;
use pklab_save::mon::Decoded;
use pklab_save::pk::decode_pk45;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

const SEARCH: u32 = 0x2000;
const RECHECK_EVERY: f64 = 3.0;
const CLOCK_EVERY: f64 = 10.0;
const DEX_MAGIC: u32 = 0xBEEF_CAFE;
const TEXT_MAGIC: u32 = 0xB6F8_D2EC;
const MOST_MONEY: u32 = 999_999;
const LAST_ITEM: u16 = 700;
const MOST_ITEMS: u16 = 999;
const MAP_LIMIT: u16 = 0x2000;
const GENDER5: u32 = 0x619;
const BOX_MON: usize = 136;
const BOX_MONS: usize = 30;
const SETUP: &[u8] = b"btl_setup.c\0";
const SETUP_AT: u32 = 0x0220_0000;
const SETUP_SIZE: usize = 0x10_0000;

pub(super) type Identity = (u32, u16, (u16, u16));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    pub zone: u16,
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub party_at: u32,
    pub party: Vec<Mon>,
    pub foes: Vec<Mon>,
    pub in_battle: bool,
}

pub struct Reader {
    pub game: &'static Game,
    pub shiny_threshold: u32,
    pub(super) anchor: u32,
    empty: bool,
    rechecked: f64,
    pub(super) live: HashMap<u32, u32>,
    pub(super) alias: HashMap<u32, u32>,
    pub(super) missed: HashMap<u32, u32>,
    pub(super) scanned: f64,
    pub(super) dialogue: Dialogue,
    pub(super) announced: HashSet<Identity>,
    pub(super) field: HashSet<Identity>,
    clock: Option<u32>,
    clock_scanned: f64,
    pub(super) exp: Option<Sites>,
    pub(super) exp_mask: u8,
}

pub(super) fn moved(address: u32, by: i32) -> u32 {
    address.wrapping_add_signed(by)
}

impl Reader {
    pub fn new(game: &'static Game, shiny_threshold: u32) -> Self {
        Self {
            game,
            shiny_threshold,
            anchor: game.root,
            empty: false,
            rechecked: 0.0,
            live: HashMap::new(),
            alias: HashMap::new(),
            missed: HashMap::new(),
            scanned: 0.0,
            dialogue: Dialogue::default(),
            announced: HashSet::new(),
            field: HashSet::new(),
            clock: None,
            clock_scanned: 0.0,
            exp: None,
            exp_mask: 0x3F,
        }
    }

    pub fn locate(ram: &[u8], game: &'static Game, shiny_threshold: u32) -> Option<Self> {
        let mut reader = Self::new(game, shiny_threshold);
        (reader.anchor, reader.empty) = reader.search(View::new(ram), game.gen == 4)?;
        Some(reader)
    }

    pub fn anchor(&self) -> u32 {
        self.anchor
    }

    fn party_of(&self, at: u32, word: u32) -> u32 {
        if self.game.gen == 4 {
            word.wrapping_add(self.game.party)
        } else {
            at
        }
    }

    fn search(&self, view: View, allow_empty: bool) -> Option<(u32, bool)> {
        let first = self.game.root - SEARCH;
        let words = view.words::<{ 2 * SEARCH as usize / 4 }>(first).ok()?;
        let mut order: Vec<(u32, u32)> = (first..).step_by(4).zip(words).collect();
        order.sort_by_key(|(at, _)| at.abs_diff(self.game.root));
        let passes: &[bool] = if allow_empty {
            &[false, true]
        } else {
            &[false]
        };
        passes.iter().find_map(|empty| {
            let sound =
                |(at, word): &&(u32, u32)| self.is_player(view, self.party_of(*at, *word), *empty);
            order.iter().find(sound).map(|(at, _)| (*at, *empty))
        })
    }

    pub(super) fn is_player(&self, view: View, party: u32, empty: bool) -> bool {
        self.has_party(view, party, empty).unwrap_or(false)
            && self.has_save(view, party, empty).unwrap_or(false)
    }

    pub(super) fn is_party(&self, view: View, party: u32) -> bool {
        self.is_player(view, party, false) || self.is_player(view, party, true)
    }

    fn has_party(&self, view: View, party: u32, empty: bool) -> Read<bool> {
        if !in_ram(party) {
            return Ok(false);
        }
        let count = view.u32(party.wrapping_sub(4))?;
        if empty {
            let slot = view.bytes(party, self.game.slot as usize)?;
            let blank = slot.iter().all(|byte| *byte == 0);
            return Ok(count == 0 && blank && self.location_in(view, party).is_some());
        }
        if !(1..=PARTY_SLOTS).contains(&count) {
            return Ok(false);
        }
        let first = self.decode(view, party)?;
        Ok(first.is_some_and(|mon| mon.hp_max.is_some() && mon.level.is_some()))
    }

    fn has_save(&self, view: View, party: u32, empty: bool) -> Read<bool> {
        let money = view.u32(moved(party, self.game.money))?;
        if !(u32::from(empty)..=MOST_MONEY).contains(&money) {
            return Ok(false);
        }
        let pockets = [Some(self.game.items), self.game.balls, self.game.medicine];
        for pocket in pockets.into_iter().flatten() {
            let at = moved(party, pocket);
            let (item, count) = (view.u16(at)?, view.u16(at.wrapping_add(2))?);
            if item > LAST_ITEM || count > MOST_ITEMS || (item == 0) != (count == 0) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn recheck(&mut self, view: View, now: f64) -> bool {
        if now - self.rechecked < RECHECK_EVERY {
            return false;
        }
        self.rechecked = now;
        match self.search(view, false) {
            Some((anchor, _)) if anchor != self.anchor => {
                self.anchor = anchor;
                self.empty = false;
                true
            }
            _ => false,
        }
    }

    pub(super) fn decode(&self, view: View, address: u32) -> Read<Option<Mon>> {
        let raw = view.bytes(address, decode::HEAD)?;
        Ok(decode::decode(raw, self.game.gen, self.shiny_threshold))
    }

    pub(super) fn read_party(&self, view: View, party: u32) -> Read<Option<Vec<Mon>>> {
        let count = view.u32(party.wrapping_sub(4))?;
        if count > PARTY_SLOTS {
            return Ok(None);
        }
        let mut mons = vec![];
        for i in 0..count {
            match self.decode(view, party.wrapping_add(i * self.game.slot))? {
                Some(mon) if mon.hp_max.is_some() && mon.level.is_some() => mons.push(mon),
                _ => return Ok(None),
            }
        }
        Ok(Some(mons))
    }

    fn location_in(&self, view: View, party: u32) -> Option<Location> {
        let (zone, x, y) = self.game.place;
        let read = |by: i32| view.u16(moved(party, by)).ok();
        let found = Location {
            zone: read(zone)?,
            x: read(x)?,
            y: read(y)?,
        };
        let known = (2..self.game.zones).contains(&found.zone);
        (known && found.x < MAP_LIMIT && found.y < MAP_LIMIT).then_some(found)
    }

    pub fn location(&self, ram: &[u8], party: u32) -> Option<Location> {
        self.location_in(View::new(ram), party)
    }

    pub fn player_gender(&self, ram: &[u8], party: u32) -> Option<u8> {
        let at = if self.game.gen == 4 {
            moved(party, self.game.money + 4)
        } else {
            party.wrapping_add(GENDER5)
        };
        let gender = View::new(ram).u8(at).ok()?;
        (gender <= 1).then_some(gender)
    }

    pub fn boxed_matches(
        &self,
        ram: &[u8],
        party: u32,
        targets: &HashMap<u32, u16>,
    ) -> Option<BTreeSet<u32>> {
        let view = View::new(ram);
        let (at, stride, count) = self.game.boxes();
        let start = moved(party, at);
        let boxes = view.bytes(start, (stride * count) as usize).ok()?;
        if !self.is_player(view, party, false) {
            return None;
        }
        let mut found = BTreeSet::new();
        for page in boxes.chunks(stride as usize) {
            for raw in page.as_chunks::<BOX_MON>().0.iter().take(BOX_MONS) {
                let Some((pid, species)) = targets.get_key_value(&u32_at(raw, 0)?) else {
                    continue;
                };
                let Some(Decoded::Good(mon)) = decode_pk45(raw, self.game.gen) else {
                    return None;
                };
                if mon.species == Some(u32::from(*species)) && !mon.egg {
                    found.insert(*pid);
                }
            }
        }
        Some(found)
    }

    pub fn balls(&self, ram: &[u8], party: u32) -> Option<Vec<(u16, u16)>> {
        let (pocket, slots) = self.game.held_balls;
        let raw = View::new(ram).bytes(moved(party, pocket), 4 * slots).ok()?;
        let slots = raw.as_chunks::<4>().0.iter();
        let slots =
            slots.map(|[a, b, c, d]| (u16::from_le_bytes([*a, *b]), u16::from_le_bytes([*c, *d])));
        let is_ball = |item: u16| matches!(item, 1..=16 | 492..=500 | 576);
        let held = slots.filter(|(item, count)| is_ball(*item) && (1..=MOST_ITEMS).contains(count));
        Some(held.collect())
    }

    pub fn owned(&self, ram: &[u8], party: u32) -> Option<BTreeSet<u16>> {
        let (at, skip, last) = self.game.dex;
        let view = View::new(ram);
        let at = moved(party, at);
        if view.u32(at).ok()? != DEX_MAGIC {
            return None;
        }
        let bits = view
            .bytes(moved(at, skip), usize::from(last).div_ceil(8))
            .ok()?;
        Some(crate::live::numbers(bits, last))
    }

    fn battle_state(&self, view: View, root: u32, party: u32) -> Read<(Option<bool>, Option<u32>)> {
        match self.game.battle {
            Battle::Pointed { foes, inside, flag } => {
                let fighting = view.u32(root.wrapping_add(flag))? != 0;
                let foes = view.u32(root.wrapping_add(foes))?;
                let foes = in_ram(foes).then(|| foes.wrapping_add(inside));
                Ok((Some(fighting), foes))
            }
            Battle::Fixed { foes, flag, .. } => {
                let fighting = match flag.map(|flag| view.u32(flag)).transpose()? {
                    Some(0) => Some(false),
                    Some(1) => Some(true),
                    _ => None,
                };
                Ok((fighting, Some(moved(party, foes))))
            }
        }
    }

    pub fn is_wild(&self, ram: &[u8], foes: &[Mon], party: u32) -> Option<bool> {
        self.wild_in(View::new(ram), foes, party)
    }

    pub(super) fn wild_in(&self, view: View, foes: &[Mon], party: u32) -> Option<bool> {
        let first = foes.first()?;
        match self.game.battle {
            Battle::Pointed { .. } => self.is_wild4(view, foes, party),
            Battle::Fixed { wild, .. } => {
                let wild = self.decode(view, moved(party, wild)).ok()??;
                let second = match foes {
                    [first, second] => second.pid == wild.pid && first.trainer == wild.trainer,
                    _ => false,
                };
                Some(first.pid == wild.pid || second)
            }
        }
    }

    pub fn snapshot(
        &mut self,
        ram: &[u8],
        texts: &mut dyn FnMut() -> Arc<Texts>,
        now: f64,
    ) -> Option<Snapshot> {
        self.read(View::new(ram), texts, now).ok().flatten()
    }

    fn read(
        &mut self,
        view: View,
        texts: &mut dyn FnMut() -> Arc<Texts>,
        now: f64,
    ) -> Read<Option<Snapshot>> {
        let mut root = self.anchor;
        if self.game.gen == 4 {
            root = view.u32(self.anchor)?;
            if !in_ram(root) {
                return Ok(None);
            }
        }
        let party_at = root.wrapping_add(self.game.party);
        let party = self.read_party(view, party_at)?;
        let nobody = party.as_ref().is_some_and(Vec::is_empty);
        if nobody && self.empty && self.recheck(view, now) {
            return self.read(view, texts, now);
        }
        let started = |party: &Vec<Mon>| {
            let place = || self.location_in(view, party_at);
            !party.is_empty() || (self.game.gen == 4 && place().is_some())
        };
        let Some(mut party) = party.filter(started) else {
            return Ok(None);
        };
        let (fighting, foes_at) = self.battle_state(view, root, party_at)?;
        let mut foes = vec![];
        if let Some(at) = foes_at.filter(|_| fighting != Some(false)) {
            foes = self.read_party(view, at)?.unwrap_or_default();
            if self.game.gen == 4 && !foes.is_empty() {
                foes.extend(self.second_team(view, at));
            }
        }
        let in_battle = fighting.unwrap_or(!foes.is_empty());
        match foes_at.filter(|_| !foes.is_empty()) {
            None => self.leave_battle(),
            Some(_) if self.game.gen == 4 => self.follow_live4(view, &mut foes, &mut party, now),
            Some(at) => {
                self.follow_live5(view, (at, &mut foes), (party_at, &mut party), now);
                let slots = self.mark_foes(view, party_at, at, &mut foes);
                self.mark_mine(view, party_at, &mut party);
                if self.wild_in(view, &foes, party_at) != Some(true) {
                    self.mark_announced(view, at, &mut foes, slots, texts, now)?;
                }
            }
        }
        Ok(Some(Snapshot {
            party_at,
            party,
            foes,
            in_battle,
        }))
    }

    fn leave_battle(&mut self) {
        self.live.clear();
        self.alias.clear();
        self.missed.clear();
        self.dialogue = Dialogue::default();
        self.announced.clear();
        self.field.clear();
    }

    pub fn clock(&mut self, ram: &[u8], now: f64) -> Option<(u8, u8)> {
        let view = View::new(ram);
        if let Some(at) = self.clock {
            let shown = view.words::<11>(at).ok().and_then(|words| {
                let [year, month, _, _, hour, ..] = words;
                let known = (20..=30).contains(&year) && (1..=12).contains(&month);
                let same = words.first_chunk::<4>() == words.last_chunk::<4>();
                (known && hour <= 23 && same).then_some((month as u8, hour as u8))
            });
            if shown.is_some() {
                return shown;
            }
            self.clock = None;
        }
        if now - self.clock_scanned < CLOCK_EVERY {
            return None;
        }
        self.clock_scanned = now;
        let years = view.aligned().filter(|(_, year)| (20..=30).contains(year));
        let (at, month, hour) = years.into_iter().find_map(|(at, _)| {
            let words = view.words::<11>(at).ok()?;
            let [_, month, day, weekday, hour, minute, second, ..] = words;
            let date = (1..=12).contains(&month) && (1..=31).contains(&day) && weekday <= 6;
            let time = hour <= 23 && minute <= 59 && second <= 59;
            let same = words.first_chunk::<4>() == words.last_chunk::<4>();
            (date && time && same).then_some((at, month as u8, hour as u8))
        })?;
        self.clock = Some(at);
        Some((month, hour))
    }

    pub fn trainer_candidates(&self, ram: &[u8]) -> Vec<(u32, u32)> {
        let found = View::new(ram).bytes(SETUP_AT, SETUP_SIZE);
        let Some(data) = found.ok().filter(|_| self.game.gen == 5) else {
            return vec![];
        };
        let mut out = vec![];
        let mut next = crate::bytes::find(data, SETUP, 0);
        while let Some(at) = next {
            let end = (at + 0x40).min(SETUP_SIZE - 0x18);
            let trainer = ((at + 15) & !3..end).step_by(4).find_map(|at| {
                let word = |by: usize| u32_at(data, at + by);
                let (id, class, flags, text) = (word(0)?, word(4)?, word(8)?, word(0x14)?);
                let text = text.checked_sub(SETUP_AT)? as usize;
                let sound = (1..1000).contains(&id) && class < 256 && flags < 0x10000;
                let sound = sound && text < SETUP_SIZE - 8;
                (sound && u32_at(data, text + 4)? == TEXT_MAGIC).then_some((id, class))
            });
            if let Some(trainer) = trainer.filter(|trainer| !out.contains(trainer)) {
                out.push(trainer);
            }
            next = crate::bytes::find(data, SETUP, at + 1);
        }
        out
    }
}

pub(super) fn same_mon(a: &Mon, b: &Mon) -> bool {
    a.pid == b.pid && a.trainer == b.trainer && a.hp_max == b.hp_max
}

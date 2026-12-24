use super::field::{Active, Mem};
use super::hook::Hook;
use super::story::story_view;
use pklab_live::nds::MainRam;
use pklab_save::file::Pending;
use pklab_save::gen5::{self, Gen5};
use pklab_save::Family;
use pklab_wire::error::{refuse, Error, Result};
use pklab_wire::value::{Dict, Value};
use std::path::Path;

const UNREADABLE: &str = "coop_save_unreadable";
const SAVE_SIZE: usize = 0x80000;
const EVENTS: (usize, usize, usize) = (0x1FF00, 0x4E0, 0x5A);
const WORK: usize = 0xA9 * 2;
const STAGE: usize = WORK - 2;
const FLAGS: usize = 0x35E;
const INTRO: usize = 0x73;
const TM_POCKET: usize = 0x18400 + (310 + 83) * 4;
const TM_BYTES: usize = 109 * 4;
const TM83: u16 = 410;
const GYM_ZONE: u32 = 489;
const CHEREN: &str = "aspertia.gym.cheren";
const TRAINERS: [(&str, usize); 2] = [
    ("aspertia.gym.pedro", 0x69B),
    ("aspertia.gym.serena", 0x69C),
];
const CHEREN_SET: [usize; 3] = [0x96E, 0x2E3, 0x3F7];
const CHEREN_CLEAR: usize = 0x2E6;
const MEDAL: usize = 0x25300 + 130 * 4;
const DISCOVERED: u32 = 0x90000;

fn half(raw: &[u8], at: usize) -> u16 {
    let bytes = raw.get(at..at + 2).and_then(|raw| raw.try_into().ok());
    bytes.map_or(0, u16::from_le_bytes)
}

fn put(raw: &mut [u8], at: usize, data: &[u8]) {
    if let Some(cells) = raw.get_mut(at..at + data.len()) {
        cells.copy_from_slice(data);
    }
}

fn flag(events: &[u8], flag: usize) -> bool {
    let byte = events.get(FLAGS + flag / 8);
    byte.is_some_and(|byte| byte >> (flag % 8) & 1 != 0)
}

fn set_flag(events: &mut [u8], flag: usize, on: bool) {
    if let Some(byte) = events.get_mut(FLAGS + flag / 8) {
        let bit = 1 << (flag % 8);
        *byte = if on { *byte | bit } else { *byte & !bit };
    }
}

fn beaten(events: &[u8]) -> Vec<&'static str> {
    let won = TRAINERS.iter().filter(|(_, at)| flag(events, *at));
    won.map(|(name, _)| *name).collect()
}

fn badge_at() -> usize {
    gen5::money_block(Family::B2w2).0 + 4
}

pub struct Blocks {
    pub events: Vec<u8>,
    pub badges: u32,
    pub pocket: Vec<u8>,
}

impl Blocks {
    fn live(mem: Mem, base: u32) -> Option<Self> {
        let at = |offset: usize| base.checked_add(offset as u32);
        Some(Self {
            events: mem.bytes(at(EVENTS.0)?, EVENTS.1)?.to_vec(),
            badges: mem.u32(at(badge_at())?)?,
            pocket: mem.bytes(at(TM_POCKET)?, TM_BYTES)?.to_vec(),
        })
    }

    fn items(&self) -> impl Iterator<Item = (u16, u16)> + '_ {
        let items = self.pocket.chunks(4);
        items.map(|item| (half(item, 0), half(item, 2)))
    }

    fn has_reward(&self) -> bool {
        self.items().any(|(item, count)| item == TM83 && count != 0)
    }

    pub fn wins(&self) -> Option<Vec<&'static str>> {
        let events = &self.events;
        let mut wins = beaten(events);
        if !flag(events, INTRO) || usize::from(half(events, WORK)) != 1 + wins.len() {
            return None;
        }
        let cheren = self.badges & 1 != 0
            && wins.len() == TRAINERS.len()
            && half(events, STAGE) >= 2
            && flag(events, 0x2E3)
            && flag(events, 0x3F7)
            && self.has_reward();
        if cheren {
            wins.push(CHEREN);
        }
        Some(wins)
    }

    pub fn received(
        &self,
        base: u32,
        medal: Option<u32>,
        shared: &[&str],
    ) -> Result<Option<Vec<[u32; 3]>>> {
        let local = self.wins();
        let Some(local) = local.filter(|local| shared.iter().any(|win| !local.contains(win)))
        else {
            return Ok(None);
        };
        let mut changed = self.events.clone();
        for (name, at) in TRAINERS {
            if shared.contains(&name) {
                set_flag(&mut changed, at, true);
            }
        }
        let count = beaten(&changed).len();
        put(&mut changed, WORK, &(count as u16 + 1).to_le_bytes());
        let mut records = Vec::new();
        if shared.contains(&CHEREN) && !local.contains(&CHEREN) {
            if count != TRAINERS.len() || half(&changed, STAGE) > 1 || self.badges & 1 != 0 {
                return refuse("coop_story_prerequisite");
            }
            records = self.badge(base, medal)?;
            for flag in CHEREN_SET {
                set_flag(&mut changed, flag, true);
            }
            set_flag(&mut changed, CHEREN_CLEAR, false);
            put(&mut changed, STAGE, &2u16.to_le_bytes());
        }
        let words = |raw: &[u8]| -> Vec<u32> {
            let words = raw.as_chunks().0.iter();
            words.map(|word| u32::from_le_bytes(*word)).collect()
        };
        let first = base.wrapping_add(EVENTS.0 as u32);
        let pairs = words(&self.events).into_iter().zip(words(&changed));
        let pairs = (first..).step_by(4).zip(pairs);
        records.extend(
            pairs
                .filter(|(_, (old, new))| old != new)
                .map(|(at, (old, new))| [at, old, new]),
        );
        Ok(Some(records))
    }

    fn badge(&self, base: u32, medal: Option<u32>) -> Result<Vec<[u32; 3]>> {
        let at = |offset: usize| base.wrapping_add(offset as u32);
        let mut records = Vec::new();
        if !self.has_reward() {
            let Some(slot) = self.items().position(|item| item == (0, 0)) else {
                return refuse("coop_story_bag_full");
            };
            let gift = u32::from(TM83) | 1 << 16;
            records.push([at(TM_POCKET + slot * 4), 0, gift]);
        }
        records.push([at(badge_at()), self.badges, self.badges | 1]);
        if medal == Some(0) {
            records.push([at(MEDAL), 0, DISCOVERED]);
        }
        Ok(records)
    }
}

pub fn live_wins(ram: &[u8], hook: &Hook, active: Option<&Active>) -> Vec<&'static str> {
    let mem = Mem(ram);
    let blocks = story_view(mem, hook, active).and_then(|view| Blocks::live(mem, view.base));
    blocks.and_then(|blocks| blocks.wins()).unwrap_or_default()
}

pub fn receive_wins(
    ram: &mut dyn MainRam,
    hook: &mut Hook,
    active: Option<&Active>,
    shared: &[&str],
) -> Result<bool> {
    let mem = Mem(ram.bytes());
    let Some(view) = story_view(mem, hook, active).filter(|view| view.scene.1 == GYM_ZONE) else {
        return Ok(false);
    };
    let Some(blocks) = Blocks::live(mem, view.base) else {
        return refuse("coop_trade_live_field");
    };
    let medal = mem.u32(view.base.wrapping_add(MEDAL as u32));
    let Some(writes) = blocks.received(view.base, medal, shared)? else {
        return Ok(false);
    };
    let sent = hook.store(ram, view.scene, &view.records(writes));
    sent.map_err(|fault| Error::Storage(fault.into()))
}

pub trait Session {
    fn request(&self, action: &str, event: Option<&str>, revision: Option<i64>) -> Result<Dict>;
}

pub struct SavedStory<'a> {
    pub session: &'a dyn Session,
    pub game: &'a str,
    pub digest: &'a str,
    pub path: &'a Path,
}

fn storage(error: std::io::Error) -> Error {
    Error::Storage(error.to_string())
}

fn block((at, len, mirror): (usize, usize, usize)) -> gen5::Block {
    gen5::Block {
        at,
        len,
        check: at + len + 2,
        mirror: gen5::table_span(Family::B2w2).0 + mirror,
    }
}

fn is_sealed(raw: &[u8], block: &gen5::Block) -> bool {
    let sum = gen5::block_sum(raw, 0, block);
    half(raw, block.check) == sum && half(raw, block.mirror) == sum
}

fn read_save(path: &Path) -> Result<Gen5> {
    let raw = std::fs::read(path).map_err(storage)?;
    let sealed = raw.len() == SAVE_SIZE
        && is_sealed(&raw, &block(EVENTS))
        && is_sealed(&raw, &gen5::table_block(Family::B2w2));
    let save = match Gen5::new(&raw, Family::B2w2) {
        Ok((save, problems)) if sealed && problems.is_empty() => save,
        _ => return refuse(UNREADABLE),
    };
    let events = events_of(&save);
    if !flag(events, INTRO) || usize::from(half(events, WORK)) != 1 + beaten(events).len() {
        return refuse("coop_story_prerequisite");
    }
    Ok(save)
}

fn events_of(save: &Gen5) -> &[u8] {
    let (start, len, _) = EVENTS;
    save.raw.get(start..start + len).unwrap_or_default()
}

fn replace(path: &Path, previous: &[u8], updated: &[u8]) -> Result<()> {
    let pending = Pending::write(path, updated).map_err(storage)?;
    if std::fs::read(path).map_err(storage)? != previous {
        return refuse("coop_save_changed");
    }
    pending.replace(path).map_err(storage)
}

fn trainer(event: &Value) -> Result<(&'static str, usize)> {
    let known = TRAINERS
        .into_iter()
        .find(|(name, _)| event.equals_str(name));
    known.map_or_else(|| refuse("coop_story_unsupported"), Ok)
}

fn wins_on_disk(save: &Gen5) -> Option<Vec<&'static str>> {
    if !is_sealed(&save.raw, &block(gen5::bag_block(Family::B2w2))) {
        return None;
    }
    let blocks = Blocks {
        events: events_of(save).to_vec(),
        badges: save.badge_mask().ok()?.into(),
        pocket: save.raw.get(TM_POCKET..TM_POCKET + TM_BYTES)?.to_vec(),
    };
    blocks.wins()
}

impl SavedStory<'_> {
    pub fn state(&self) -> Result<Dict> {
        let state = self.session.request("coop_state", None, None)?;
        if !state.get("game").equals_str(self.game) || !state.get("rom").equals_str(self.digest) {
            return refuse("coop_incompatible_rom");
        }
        if state.get("closed").truthy() || !state.get("joined").truthy() {
            return refuse("coop_session_inactive");
        }
        Ok(state)
    }

    fn saved(&self, revision: i64) -> Result<Dict> {
        self.session.request("coop_saved", None, Some(revision))
    }

    pub fn publish_saved_win(&self, event: &str) -> Result<Dict> {
        let (name, at) = trainer(&event.into())?;
        let mut state = self.state()?;
        if !flag(events_of(&read_save(self.path)?), at) {
            return refuse("coop_save_pending");
        }
        if !state.get("checkpoint").equals_str(name) {
            let next = state.int("revision")?.checked_add(1);
            state = self.session.request("coop_checkpoint", Some(name), next)?;
        }
        self.saved(state.int("revision")?)
    }

    pub fn apply_offline(&self) -> Result<Dict> {
        let state = self.state()?;
        let (_, at) = trainer(state.get("checkpoint"))?;
        let revision = state.int("revision")?;
        let saved = state.get("saved").as_dict().ok_or(Error::Crash("saved"))?;
        let best = saved.iter().filter_map(|(_, value)| value.as_int()).max();
        if best != Some(revision) {
            return refuse("coop_save_pending");
        }
        let save = read_save(self.path)?;
        if !flag(events_of(&save), at) {
            let badges = save.badge_mask().map_err(|_| Error::Crash("badges"))?;
            if state.get("confirmed").equals_int(revision) || badges & 1 != 0 {
                return refuse("coop_story_prerequisite");
            }
            self.write_win(save, at)?;
        }
        self.saved(revision)
    }

    fn write_win(&self, mut save: Gen5, at: usize) -> Result<()> {
        let previous = save.raw.clone();
        let mut events = events_of(&save).to_vec();
        set_flag(&mut events, at, true);
        let count = 1 + beaten(&events).len() as u16;
        put(&mut events, WORK, &count.to_le_bytes());
        put(&mut save.raw, EVENTS.0, &events);
        save.fix(EVENTS)
            .map_err(|_| Error::Refused(UNREADABLE.into()))?;
        replace(self.path, &previous, &save.raw)?;
        if read_save(self.path)?.raw != save.raw {
            return refuse("coop_save_changed");
        }
        Ok(())
    }

    pub fn publish_wins(&self, mut state: Dict, local: &[&str]) -> Result<Dict> {
        for event in local {
            let known = state.get("live_wins").as_list().unwrap_or(&[]);
            if !known.iter().any(|win| win.equals_str(event)) {
                state = self.session.request("coop_live_win", Some(event), None)?;
            }
        }
        Ok(state)
    }

    pub fn confirm(&self, state: Dict, confirmed: &mut i64) -> Result<Dict> {
        let shared = state.get("live_wins").as_list().unwrap_or(&[]);
        let revision = state.int("revision")?;
        if shared.is_empty() || revision <= *confirmed {
            return Ok(state);
        }
        let wins = read_save(self.path).ok();
        let wins = wins
            .and_then(|save| wins_on_disk(&save))
            .unwrap_or_default();
        if !shared
            .iter()
            .all(|event| wins.iter().any(|win| event.equals_str(win)))
        {
            return Ok(state);
        }
        let state = self.saved(revision)?;
        *confirmed = revision;
        Ok(state)
    }
}

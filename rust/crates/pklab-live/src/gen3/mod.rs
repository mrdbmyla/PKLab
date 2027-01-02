mod bag;
mod battle;
mod blocks;
mod boxes;
mod config;
mod decode;
mod exp;
pub mod maps;
mod order;
mod party;
mod pc;
mod places;
mod requests;
mod wild;

use crate::budget::Budget;
use crate::bytes::hex;
use crate::capture::CaptureWatch;
use crate::console::Console;
use crate::mon::Stages;
use crate::preview::Stored;
use battle::MainProbe;
use blocks::{BagCache, BagMiss, Blocks};
use config::Config;
use exp::Site;
use serde_json::{json, Map, Value};

pub use config::Game;
pub use decode::finalize;
pub use party::RawMon;

const SNAPSHOT_EVERY: u32 = 15;
const CODE_AT: usize = 0xAC;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub mon: RawMon,
    pub stages: Option<Stages>,
    pub announced: bool,
}

impl Shown {
    fn to_json(&self) -> Value {
        let mut out = self.mon.to_json();
        if let Some(stages) = self.stages {
            out.insert("stages".into(), json!(stages));
            out.insert("active".into(), true.into());
        }
        if self.announced {
            out.insert("announced".into(), true.into());
        }
        out.insert("evs".into(), self.mon.evs.to_json());
        Value::Object(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub x: i16,
    pub y: i16,
    pub group: u8,
    pub map: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fight {
    pub trainer: bool,
    pub safari: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bag {
    pub balls: Vec<(u16, u16)>,
    pub owned: [u8; 49],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub code: String,
    pub frame: u32,
    pub position: Option<Position>,
    pub fight: Option<Fight>,
    pub uncatchable: bool,
    pub capture_success: bool,
    pub capture_boxes: Option<Vec<crate::mon::Mon>>,
    pub player: Vec<Shown>,
    pub exp_all: bool,
    pub pc: Option<bool>,
    pub enemy: Vec<Shown>,
    pub bag: Option<Bag>,
}

fn mons(list: &[Shown]) -> Value {
    list.iter().map(Shown::to_json).collect()
}

impl Snapshot {
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        let mut put = |key: &str, value: Value| out.insert(key.into(), value);
        put("game", self.code.as_str().into());
        put("frame", self.frame.into());
        put("rng", false.into());
        if let Some(at) = self.position {
            put(
                "pos",
                json!({"x": at.x, "y": at.y, "mapGroup": at.group, "mapNum": at.map}),
            );
        }
        if let Some(fight) = self.fight {
            put("trainer", fight.trainer.into());
            put("safari", fight.safari.into());
        }
        put("player", mons(&self.player));
        put("expAll", self.exp_all.into());
        put("enemy", mons(&self.enemy));
        if let Some(bag) = &self.bag {
            put("balls", json!(bag.balls));
            put("owned", hex(&bag.owned).into());
        }
        Value::Object(out)
    }
}

pub(crate) fn stored_party(data: &[u8]) -> Vec<Shown> {
    let at = blocks::EMERALD_PARTY;
    let party = party::read_party(&mut Stored { at, data }, at);
    let shown = party.into_iter().map(|mon| Shown {
        mon,
        stages: None,
        announced: false,
    });
    shown.collect()
}

const CAUGHT: u8 = 7;
const LINK: u32 = 1 << 1;
const TRAINER: u32 = 1 << 3;
const FIRST_BATTLE: u32 = 1 << 4;
const TUTORIAL: u32 = 1 << 9;
const GHOST: u32 = 1 << 15;
const POKEDUDE: u32 = 1 << 16;
const UNCATCHABLE: u32 = FIRST_BATTLE | TUTORIAL | GHOST | POKEDUDE;

fn game_code(console: &mut dyn Console) -> [u8; 4] {
    let mut code = [0; 4];
    console.read_rom(CODE_AT, &mut code);
    code
}

#[derive(Default)]
pub struct Reader {
    frames: u32,
    main: MainProbe,
    blocks: Blocks,
    party_offset: Option<u32>,
    last_party: Vec<RawMon>,
    missed_parties: u32,
    live_party: Option<u32>,
    last_search: Option<f64>,
    bag: Option<BagCache>,
    bag_miss: Option<BagMiss>,
    battle_mons: Option<u32>,
    exp_sites: Option<Option<Vec<Site>>>,
    lock: Option<Option<u32>>,
    pc: Option<Option<pc::Sites>>,
    capture: CaptureWatch,
    pub budget: Budget,
}

impl Reader {
    pub fn frame(&mut self, console: &mut dyn Console, now: f64) -> Option<Snapshot> {
        self.frames = self.frames.wrapping_add(1);
        self.main.step(console, self.frames);
        self.watch_capture(console);
        let due = self.frames.is_multiple_of(SNAPSHOT_EVERY) && self.budget.allows(now);
        due.then(|| self.snapshot(console, now))
    }

    fn in_battle(&self, console: &mut dyn Console, config: &Config) -> Option<bool> {
        let main = self.main.found()?;
        Some(party::byte(console, main + config.battle_flag) >> 1 & 1 == 1)
    }

    fn watch_capture(&mut self, console: &mut dyn Console) {
        let Some(config) = config::find(&game_code(console)) else {
            return;
        };
        let is_fighting = self.in_battle(console, config) == Some(true);
        let flags = console.load32(config.battle_flags);
        let can_catch = flags & (LINK | TRAINER | UNCATCHABLE) == 0;
        let is_caught = party::byte(console, config.battle_outcome) == CAUGHT;
        self.capture.step(is_fighting, can_catch, is_caught);
    }

    pub fn snapshot(&mut self, console: &mut dyn Console, now: f64) -> Snapshot {
        self.watch_capture(console);
        let code = game_code(console);
        let mut out = Snapshot {
            code: code.iter().map(|byte| char::from(*byte)).collect(),
            frame: console.frame_count(),
            position: None,
            fight: None,
            uncatchable: false,
            capture_success: false,
            capture_boxes: None,
            player: vec![],
            exp_all: false,
            pc: None,
            enemy: vec![],
            bag: None,
        };
        if let Some(config) = config::find(&code) {
            self.fill(console, config, code, now, &mut out);
        }
        out.exp_all = self.exp_all_on(console);
        if let Some(config) = config::find(&code) {
            out.pc = self.pc_ready(console, config, now);
        }
        out
    }

    fn fill(
        &mut self,
        console: &mut dyn Console,
        config: &Config,
        [.., language]: [u8; 4],
        now: f64,
        out: &mut Snapshot,
    ) {
        let first = self.first_block(console, config);
        let (player, enemy_at) = self.player_party(console, config, first, now);
        let in_battle = self.in_battle(console, config);
        let battling = in_battle != Some(false);
        let enemy = if battling {
            party::read_party(console, enemy_at)
        } else {
            vec![]
        };
        out.position = Some(Position {
            x: console.load16(first) as i16,
            y: console.load16(first.wrapping_add(2)) as i16,
            group: party::byte(console, first.wrapping_add(4)),
            map: party::byte(console, first.wrapping_add(5)),
        });
        let flags = console.load32(config.battle_flags);
        let is_fighting = in_battle == Some(true);
        out.uncatchable = is_fighting && flags & UNCATCHABLE != 0;
        out.capture_success = self.capture.is_caught();
        let is_open = is_fighting && flags & (LINK | TRAINER | UNCATCHABLE) == 0;
        if player.len() == 6 && (is_open || out.capture_success) {
            out.capture_boxes = boxes::read(console, config);
        }
        let mut announced = None;
        if !enemy.is_empty() && flags & 4 != 0 && flags < 0x1000_0000 {
            out.fight = Some(Fight {
                trainer: flags & TRAINER != 0,
                safari: flags & 0x80 != 0,
            });
            let language = battle::Language::of(language, config);
            if let Some(language) = language.filter(|_| flags & 9 == 8) {
                announced = self.announced(console, config, enemy_at, &enemy, language);
            }
        }
        let mut shown = |party: Vec<RawMon>, announced: Option<usize>| -> Vec<Shown> {
            let mons = party.into_iter().enumerate();
            mons.map(|(slot, mut mon)| {
                let stages = battling.then(|| self.stages(console, &mon)).flatten();
                let held = stages.and_then(|_| self.held_in_battle(console, &mon));
                mon.item = held.unwrap_or(mon.item);
                Shown {
                    stages,
                    announced: announced == Some(slot),
                    mon,
                }
            })
            .collect()
        };
        out.player = shown(player, None);
        out.enemy = shown(enemy, announced);
        out.bag = self.read_bag(console, config, first, now);
    }
}

#[cfg(test)]
pub(crate) fn pc_is_known(rom: &[u8]) -> bool {
    pc::sites(rom).is_some()
}

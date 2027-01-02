mod boxes;
mod decode;
mod look;
pub mod maps;
mod order;
mod pc;
mod read;
mod requests;

use crate::budget::Budget;
use crate::capture::CaptureWatch;
use crate::console::Console;
use crate::mon::Stages;
use look::Look;
use serde_json::{json, Map, Value};

pub use decode::finalize;
pub(crate) use read::stored_party;

pub(crate) const MON_SIZE: u32 = 48;
const SNAPSHOT_EVERY: u32 = 15;
const TITLE_AT: usize = 0x134;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Game {
    Crystal,
    Gold,
    Silver,
}

impl Game {
    pub fn key(self) -> &'static str {
        match self {
            Game::Crystal => "CRYSTAL",
            Game::Gold => "GOLD",
            Game::Silver => "SILVER",
        }
    }

    pub fn of(key: &str) -> Option<Self> {
        let known = [Game::Crystal, Game::Gold, Game::Silver];
        known.into_iter().find(|game| game.key() == key)
    }

    pub fn detect(console: &mut dyn Console) -> Option<Self> {
        let mut title = [0; 16];
        console.read_rom(TITLE_AT, &mut title);
        let title: Vec<u8> = title.into_iter().filter(|byte| *byte != 0).collect();
        let known = [
            (&b"PM_CRYSTAL"[..], Game::Crystal),
            (b"POKEMON_GLD", Game::Gold),
            (b"POKEMON_SLV", Game::Silver),
        ];
        known
            .into_iter()
            .find(|(prefix, _)| title.starts_with(prefix))
            .map(|(_, game)| game)
    }

    fn layout(self) -> &'static Layout {
        match self {
            Game::Crystal => &CRYSTAL,
            Game::Gold | Game::Silver => &GOLD_SILVER,
        }
    }
}

struct Layout {
    party: u32,
    foe_party: u32,
    foe_slot: u32,
    foe: u32,
    battle_mode: u32,
    battle_type: u32,
    wild_caught: u32,
    battle_mon: u32,
    stages: u32,
    map: u32,
    repel: u32,
    money: u32,
    items: u32,
    balls: u32,
    time_of_day: u32,
    caught: u32,
    field: u32,
    link: u32,
}

const CRYSTAL: Layout = Layout {
    party: 0xDCD7,
    foe_party: 0xD280,
    foe_slot: 0xC663,
    foe: 0xD206,
    battle_mode: 0xD22D,
    battle_type: 0xD230,
    wild_caught: 0xC64E,
    battle_mon: 0xC62C,
    stages: 0xC6CC,
    map: 0xDCB5,
    repel: 0xDCA1,
    money: 0xD84E,
    items: 0xD892,
    balls: 0xD8D7,
    time_of_day: 0xD269,
    caught: 0xDE99,
    field: 0xD432,
    link: 0xC2DC,
};

const GOLD_SILVER: Layout = Layout {
    party: 0xDA22,
    foe_party: 0xDD55,
    foe_slot: 0xCB41,
    foe: 0xD0EF,
    battle_mode: 0xD116,
    battle_type: 0xD119,
    wild_caught: 0xD14F,
    battle_mon: 0xCB0C,
    stages: 0xCBAA,
    map: 0xDA00,
    repel: 0xD9EB,
    money: 0xD573,
    items: 0xD5B7,
    balls: 0xD5FC,
    time_of_day: 0xD157,
    caught: 0xDBE4,
    field: 0xD159,
    link: 0xD042,
};

const ITEM_CAP: u32 = 20;
const BALL_CAP: u32 = 12;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawMon {
    pub species: u8,
    pub level: u8,
    pub hp: u16,
    pub hp_max: u16,
    pub trainer: Option<u16>,
    pub original_trainer: Option<[u8; 11]>,
    pub egg: bool,
    pub item: u8,
    pub status: u8,
    pub attack_defence: u8,
    pub speed_special: u8,
    pub moves: [u8; 4],
    pub pp: [u8; 4],
    pub stages: Option<Stages>,
    pub active: bool,
}

impl RawMon {
    fn dvs(&self) -> [u8; 4] {
        let (a, b) = (self.attack_defence, self.speed_special);
        [a >> 4, a & 15, b >> 4, b & 15]
    }

    fn to_json(&self) -> Value {
        let [atk, def, spe, spc] = self.dvs();
        let Value::Object(mut out) = json!({
            "species": self.species, "level": self.level, "hpCur": self.hp, "hpMax": self.hp_max,
            "otid": self.trainer.map_or(-1, i32::from), "item": self.item, "status": self.status,
            "dv": {"atk": atk, "def": def, "spe": spe, "spc": spc},
            "moves": self.moves, "pp": self.pp,
        }) else {
            return Value::Null;
        };
        if let Some(stages) = self.stages {
            out.insert("stages".into(), json!(stages));
        }
        if self.active {
            out.insert("active".into(), true.into());
        }
        Value::Object(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Battle {
    Wild,
    Trainer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub x: u8,
    pub y: u8,
    pub group: u8,
    pub map: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub game: Game,
    pub frame: u32,
    pub position: Option<Position>,
    pub look: Option<[u8; 3]>,
    pub time_of_day: u8,
    pub battle: Option<Battle>,
    pub battle_type: u8,
    pub capture_success: bool,
    pub capture_boxes: Option<Vec<crate::mon::Mon>>,
    pub player: Vec<RawMon>,
    pub exp_all: bool,
    pub pc: Option<bool>,
    pub enemy: Vec<RawMon>,
    pub balls: Option<Vec<(u8, u8)>>,
    pub owned: [u8; 32],
    pub alone: bool,
}

const FISHING: u8 = 4;
const TUTORIAL: u8 = 3;
const CONTEST: u8 = 6;

fn mons(list: &[RawMon]) -> Value {
    list.iter().map(RawMon::to_json).collect()
}

impl Field {
    pub fn fishing(&self) -> Option<bool> {
        self.battle.map(|_| self.battle_type == FISHING)
    }

    pub fn contest(&self) -> Option<bool> {
        self.battle.map(|_| self.battle_type == CONTEST)
    }

    pub fn uncatchable(&self) -> bool {
        self.battle.is_some() && matches!(self.battle_type, TUTORIAL | CONTEST)
    }

    fn to_json(&self) -> Value {
        let mut out = Map::new();
        let mut put = |key: &str, value: Value| out.insert(key.into(), value);
        put("game", format!("GEN2:{}", self.game.key()).into());
        put("gen", 2.into());
        put("frame", self.frame.into());
        put("rng", false.into());
        if let Some(at) = self.position {
            put(
                "pos",
                json!({"x": at.x, "y": at.y, "mapGroup": at.group, "mapNum": at.map}),
            );
            if let Some(look) = self.look {
                put("look", json!(look));
            }
        }
        put("tod", self.time_of_day.into());
        if let (Some(fishing), Some(contest)) = (self.fishing(), self.contest()) {
            put("fish", fishing.into());
            put("contest", contest.into());
        }
        let battle = self.battle.map(|kind| match kind {
            Battle::Wild => "wild",
            Battle::Trainer => "trainer",
        });
        put("battle", json!(battle));
        put("player", mons(&self.player));
        put("expAll", self.exp_all.into());
        put("enemy", mons(&self.enemy));
        if let Some(balls) = &self.balls {
            put("balls", json!(balls));
        }
        put("owned", crate::bytes::hex(&self.owned).into());
        Value::Object(out)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot(pub Option<Field>);

impl Snapshot {
    pub fn to_json(&self) -> Value {
        match &self.0 {
            Some(field) => field.to_json(),
            None => json!({"game": "?", "player": [], "enemy": []}),
        }
    }
}

type Sites = [(usize, u8, u8); 3];

#[derive(Default)]
pub struct Reader {
    frames: u32,
    look: Look,
    exp_sites: Option<Sites>,
    pc: Option<Option<pc::Sites>>,
    queued: Option<pc::Queued>,
    capture: CaptureWatch,
    pub budget: Budget,
}

impl Reader {
    pub fn frame(&mut self, console: &mut dyn Console, now: f64) -> Option<Snapshot> {
        self.frames = self.frames.wrapping_add(1);
        self.watch_capture(console);
        if self.queued.is_some() {
            if let Some(game) = Game::detect(console) {
                self.watch_pc(console, game.layout());
            }
        }
        let due = self.frames.is_multiple_of(SNAPSHOT_EVERY) && self.budget.allows(now);
        let snapshot = due.then(|| self.snapshot(console));
        self.look.follow(console);
        snapshot
    }
}

#[cfg(test)]
pub(crate) fn pc_is_known(rom: &[u8], game: Game) -> bool {
    pc::sites(rom, game.layout()).is_some()
}

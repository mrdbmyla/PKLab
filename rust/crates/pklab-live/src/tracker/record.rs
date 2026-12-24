use super::store::set;
use super::{BattleKind, Seen, Trainer};
use crate::json::tenth;
use crate::mon::{mon_key, status_key, Mon, Stages};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

const MOST_LOGGED: usize = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Me,
    Foe,
}

impl Side {
    fn key(self) -> &'static str {
        match self {
            Side::Me => "me",
            Side::Foe => "foe",
        }
    }
}

struct Fighter {
    species: u16,
    level: Option<u8>,
    nature: Option<&'static str>,
    genes: Option<Value>,
    hp_max: Option<u16>,
    first_hp: u16,
    hp: u16,
    moves: Vec<u16>,
    first_pp: Vec<u8>,
    pp: Vec<u8>,
    used: Vec<u16>,
    shiny: bool,
    status: Option<&'static str>,
    form: u8,
    stages: Option<Option<Stages>>,
}

fn known_moves(mon: &Mon) -> Vec<u16> {
    let moves = mon.moves.iter().flatten().copied();
    moves.filter(|number| *number != 0).collect()
}

fn points(mon: &Mon) -> Vec<u8> {
    mon.pp.iter().flatten().copied().collect()
}

impl Fighter {
    fn new(mon: &Mon) -> Self {
        Self {
            species: mon.species,
            level: mon.level,
            nature: mon.nature,
            genes: mon.genes.map(|genes| genes.to_json()),
            hp_max: mon.hp_max,
            first_hp: mon.hp,
            hp: mon.hp,
            moves: known_moves(mon),
            first_pp: points(mon),
            pp: points(mon),
            used: vec![],
            shiny: mon.shiny,
            status: status_key(mon.status),
            form: mon.form,
            stages: None,
        }
    }

    fn to_json(&self) -> Value {
        let mut out = json!({
            "sp": self.species, "lv": self.level, "nat": self.nature, "ivs": self.genes,
            "hpMax": self.hp_max, "hp0": self.first_hp, "hp": self.hp, "moves": self.moves,
            "pp0": self.first_pp, "pp": self.pp, "used": self.used, "shiny": self.shiny,
            "st": self.status, "form": self.form,
        });
        if let Some(stages) = self.stages {
            set(&mut out, "sg", json!(stages));
        }
        out
    }

    fn spent(&self) -> u32 {
        let pairs = self.first_pp.iter().zip(&self.pp);
        pairs.map(|(a, b)| u32::from(a.saturating_sub(*b))).sum()
    }
}

#[derive(Default)]
struct Team {
    mons: Vec<(String, Fighter)>,
    order: Vec<String>,
    active: Option<String>,
}

impl Team {
    fn has(&self, key: &str) -> bool {
        self.mons.iter().any(|(known, _)| known == key)
    }

    fn is_down(&self) -> bool {
        !self.mons.is_empty() && self.mons.iter().all(|(_, mon)| mon.hp == 0)
    }

    fn to_json(&self) -> Value {
        let mons = self
            .mons
            .iter()
            .map(|(key, mon)| (key.clone(), mon.to_json()));
        Value::Object(mons.collect())
    }

    fn spent(&self, pressure: bool) -> u32 {
        let spent: u32 = self.mons.iter().map(|(_, mon)| mon.spent()).sum();
        if pressure {
            spent.div_ceil(2)
        } else {
            spent
        }
    }
}

struct Log {
    start: i64,
    events: Vec<Value>,
}

impl Log {
    fn add(&mut self, now: f64, kind: &str, side: Side, id: Option<&str>, more: Value) {
        if self.events.len() >= MOST_LOGGED {
            return;
        }
        let since = tenth(now - self.start as f64);
        let mut event = json!({"t": since, "k": kind, "s": side.key(), "id": id});
        if let (Value::Object(event), Value::Object(more)) = (&mut event, more) {
            event.extend(more);
        }
        self.events.push(event);
    }
}

pub struct Record {
    duration: i64,
    kind: BattleKind,
    area: Option<String>,
    game: Option<String>,
    foe: Team,
    me: Team,
    log: Log,
    pending: HashMap<(String, &'static str), Value>,
    crowd: Option<usize>,
    foe_seen: Option<Vec<String>>,
    captured: bool,
    trainer: Option<Trainer>,
    extras: Vec<&'static str>,
}

fn names(event: &Value, keys: &HashSet<&str>) -> bool {
    ["id", "tg"]
        .iter()
        .any(|field| event[field].as_str().is_some_and(|id| keys.contains(id)))
}

impl Record {
    pub fn new(kind: BattleKind, area: Option<&str>, game: Option<&str>, now: f64) -> Self {
        Self {
            duration: 0,
            kind,
            area: area.map(Into::into),
            game: game.map(Into::into),
            foe: Team::default(),
            me: Team::default(),
            log: Log {
                start: now as i64,
                events: vec![],
            },
            pending: HashMap::new(),
            crowd: None,
            foe_seen: None,
            captured: false,
            trainer: None,
            extras: vec![],
        }
    }

    fn has_extra(&mut self, key: &'static str) {
        if !self.extras.contains(&key) {
            self.extras.push(key);
        }
    }

    pub fn name(&mut self, trainer: &Trainer) {
        self.trainer = Some(trainer.clone());
        self.has_extra("tr");
    }

    pub fn has_foe(&self, key: &str) -> bool {
        self.foe.has(key)
    }

    pub fn has_foes(&self) -> bool {
        !self.foe.mons.is_empty()
    }

    pub fn active(&self) -> Option<&str> {
        self.me.active.as_deref()
    }

    pub fn seen_foes(&self) -> &[String] {
        self.foe_seen.as_deref().unwrap_or_default()
    }

    pub fn turns(&self, foe_pressure: bool, my_pressure: bool) -> u32 {
        self.me.spent(foe_pressure).max(self.foe.spent(my_pressure))
    }

    pub fn capture(&mut self, species: u16) -> bool {
        let mut foes = self.foe.mons.iter();
        let found = foes.any(|(_, foe)| foe.species == species);
        if found {
            self.captured = true;
            self.has_extra("cap");
        }
        found
    }

    pub fn becomes_trainer(&mut self, keys: &[String]) -> Vec<String> {
        self.kind = BattleKind::Trainer;
        let known = self.foe.mons.iter().map(|(key, _)| key.clone());
        let stale: Vec<String> = known.filter(|key| !keys.contains(key)).collect();
        self.foe.mons.retain(|(key, _)| !stale.contains(key));
        self.foe.order.retain(|key| !stale.contains(key));
        self.foe.active = self.foe.active.take().filter(|key| !stale.contains(key));
        let gone = stale.iter().map(String::as_str).collect();
        self.log.events.retain(|event| !names(event, &gone));
        stale
    }

    pub fn log(&mut self, seen: &Seen, area: Option<&str>, game: Option<&str>, now: f64) {
        self.duration = (now - self.log.start as f64) as i64;
        if self.game.is_none() {
            self.game = game.map(Into::into);
        }
        if self.area.as_deref().unwrap_or_default().is_empty() {
            let area = area.filter(|area| !area.is_empty());
            self.area = area.map(Into::into).or(self.area.take());
        }
        let foes = if seen.foes.is_empty() {
            &seen.entries
        } else {
            &seen.foes
        };
        let count = seen.entries.len();
        if count > 1 {
            self.crowd = Some(self.crowd.unwrap_or(1).max(count));
            self.has_extra("n");
        }
        if foes.len() > count {
            self.kind = BattleKind::Trainer;
        }
        if let (BattleKind::Trainer, Some(visible)) = (self.kind, &seen.visible) {
            self.has_extra("foeSeen");
            let known = self.foe_seen.get_or_insert_with(Vec::new);
            for key in visible.iter().map(|mon| mon_key(mon)) {
                if !known.contains(&key) {
                    known.push(key);
                }
            }
        }
        self.follow(Side::Foe, foes, now);
        self.follow(Side::Me, &seen.party, now);
    }

    fn follow(&mut self, side: Side, mons: &[&Mon], now: f64) {
        let herd = side == Side::Foe
            && self.kind == BattleKind::Wild
            && self.crowd.is_some_and(|count| count > 1);
        let (team, other, other_side) = match side {
            Side::Me => (&mut self.me, &self.foe, Side::Foe),
            Side::Foe => (&mut self.foe, &self.me, Side::Me),
        };
        let mut scene = Scene {
            now,
            side,
            herd,
            seen: self.foe_seen.as_deref().filter(|_| side == Side::Foe),
            attacker: (other_side, other.active.as_deref()),
            log: &mut self.log,
            pending: &mut self.pending,
        };
        for mon in mons {
            scene.follow(team, mon);
        }
        scene.send_next(team);
    }

    pub fn to_json(&self) -> Value {
        let mut out = json!({
            "t": self.log.start, "dur": self.duration, "type": self.kind.key(), "area": self.area,
            "game": self.game, "res": null, "foe": self.foe.to_json(),
            "foeOrder": self.foe.order, "me": self.me.to_json(), "meOrder": self.me.order,
            "ev": self.log.events,
        });
        for key in &self.extras {
            let value = match *key {
                "n" => json!(self.crowd),
                "foeSeen" => json!(self.foe_seen),
                "tr" => json!(self
                    .trainer
                    .as_ref()
                    .map(|trainer| { json!({"name": trainer.name, "cls": trainer.class}) })),
                _ if self.captured => true.into(),
                _ => continue,
            };
            set(&mut out, key, value);
        }
        out
    }

    pub fn close(mut self, end: f64) -> Value {
        for (key, mon) in self.foe.mons.iter_mut().chain(&mut self.me.mons) {
            if self.pending.get(&(key.clone(), "hp")) == Some(&json!(0)) {
                mon.hp = 0;
            }
        }
        self.duration = self.duration.max((end - self.log.start as f64) as i64);
        let result = if std::mem::take(&mut self.captured) {
            "cap"
        } else if self.foe.is_down() {
            match self.kind {
                BattleKind::Wild => "ko",
                BattleKind::Trainer => "vic",
            }
        } else if self.me.is_down() {
            "lose"
        } else {
            "run"
        };
        let used: HashSet<&str> = self
            .log
            .events
            .iter()
            .filter_map(|event| {
                let field = match (event["k"].as_str()?, event["s"].as_str()?) {
                    ("move" | "in", "me") => "id",
                    ("hit", "foe") => "tg",
                    _ => return None,
                };
                event[field].as_str()
            })
            .collect();
        let me = &mut self.me;
        if me.order.iter().any(|key| used.contains(key.as_str())) {
            me.order.retain(|key| used.contains(key.as_str()));
        } else {
            me.order.truncate(1);
        }
        me.mons.retain(|(key, _)| me.order.contains(key));
        let mut out = self.to_json();
        set(&mut out, "res", result.into());
        out
    }
}

struct Scene<'a> {
    now: f64,
    side: Side,
    herd: bool,
    seen: Option<&'a [String]>,
    attacker: (Side, Option<&'a str>),
    log: &'a mut Log,
    pending: &'a mut HashMap<(String, &'static str), Value>,
}

impl Scene<'_> {
    fn add(&mut self, kind: &str, key: &str, more: Value) {
        self.log.add(self.now, kind, self.side, Some(key), more);
    }

    fn stable(&mut self, key: &str, field: &'static str, value: Value) -> bool {
        let before = self.pending.insert((key.into(), field), value.clone());
        before == Some(value)
    }

    fn is_seen(&self, key: &str) -> bool {
        self.seen
            .is_none_or(|seen| seen.iter().any(|known| known == key))
    }

    fn follow(&mut self, team: &mut Team, mon: &Mon) {
        let key = mon_key(mon);
        let Team {
            mons,
            order,
            active,
        } = team;
        let Some((_, fighter)) = mons.iter_mut().find(|(known, _)| *known == key) else {
            mons.push((key.clone(), Fighter::new(mon)));
            order.push(key.clone());
            if active.is_none() && mon.hp > 0 && self.is_seen(&key) {
                *active = Some(key.clone());
                self.add("in", &key, Value::Null);
            }
            return;
        };
        fighter.shiny |= mon.shiny;
        if !self.is_seen(&key) {
            if mon.hp != fighter.hp && self.stable(&key, "hp", mon.hp.into()) {
                fighter.hp = mon.hp;
            }
            return;
        }
        if fighter.moves.is_empty() && !known_moves(mon).is_empty() {
            fighter.moves = known_moves(mon);
            fighter.first_pp = points(mon);
            fighter.pp = points(mon);
        }
        self.level(fighter, mon, &key);
        self.points(fighter, mon, &key, active);
        self.health(fighter, mon, &key, active);
        self.stages(fighter, mon, &key, active);
        let status = status_key(mon.status);
        if status != fighter.status && self.stable(&key, "st", json!(status)) {
            fighter.status = status;
            if status.is_some() {
                self.add("st", &key, json!({"st": status}));
            }
        }
    }

    fn level(&mut self, fighter: &mut Fighter, mon: &Mon, key: &str) {
        let Some(level) = mon.level.filter(|level| *level != 0) else {
            return;
        };
        if fighter.level == Some(level) || !self.stable(key, "lv", level.into()) {
            return;
        }
        let before = fighter
            .level
            .filter(|before| *before != 0 && *before < level);
        if let (Side::Me, Some(before)) = (self.side, before) {
            self.add("lv", key, json!({"v": level, "fr": before}));
        }
        fighter.level = Some(level);
    }

    fn points(&mut self, fighter: &mut Fighter, mon: &Mon, key: &str, active: &mut Option<String>) {
        let pp = points(mon);
        let same_size = !pp.is_empty() && pp.len() == fighter.pp.len();
        if !same_size || pp == fighter.pp || !self.stable(key, "pp", json!(pp)) {
            return;
        }
        let spent: Vec<u16> = fighter
            .moves
            .iter()
            .zip(fighter.pp.iter().zip(&pp))
            .filter(|(_, (before, after))| after < before)
            .map(|(number, _)| *number)
            .collect();
        for number in spent {
            if active.as_deref() != Some(key) {
                *active = Some(key.into());
                if !self.herd {
                    fighter.stages = Some(None);
                    self.add("in", key, Value::Null);
                }
            }
            if !fighter.used.contains(&number) {
                fighter.used.push(number);
            }
            self.add("move", key, json!({"mv": number}));
        }
        fighter.pp = pp;
    }

    fn health(&mut self, fighter: &mut Fighter, mon: &Mon, key: &str, active: &mut Option<String>) {
        if mon.hp == fighter.hp || !self.stable(key, "hp", mon.hp.into()) {
            return;
        }
        let mut change = i32::from(mon.hp) - i32::from(fighter.hp);
        fighter.hp = mon.hp;
        let before = fighter.hp_max.filter(|most| *most != 0);
        let most = mon.hp_max.filter(|most| *most != 0);
        let gain = before.map_or(0, |before| most.unwrap_or(0).saturating_sub(before));
        fighter.hp_max = most.or(fighter.hp_max);
        if change > 0 {
            change -= change.min(gain.into());
        }
        if change < 0 {
            if active.as_deref() != Some(key) && self.side == Side::Me {
                *active = Some(key.into());
                fighter.stages = Some(None);
                self.add("in", key, Value::Null);
            }
            let (side, attacker) = self.attacker;
            let more = json!({"tg": key, "v": -change});
            self.log.add(self.now, "hit", side, attacker, more);
            if mon.hp == 0 {
                self.add("ko", key, Value::Null);
                if active.as_deref() == Some(key) {
                    *active = None;
                }
            }
        } else if change > 0 {
            self.add("heal", key, json!({"v": change}));
        }
    }

    fn stages(&mut self, fighter: &mut Fighter, mon: &Mon, key: &str, active: &Option<String>) {
        let Some(stages) = mon.stages else {
            return;
        };
        let away = active.as_deref() != Some(key) && !self.herd;
        let Some(before) = fighter.stages.flatten().filter(|_| !away) else {
            fighter.stages = Some(Some(stages));
            return;
        };
        if stages == before || !self.stable(key, "sg", json!(stages)) {
            return;
        }
        let pairs = before.iter().zip(stages).enumerate();
        let changes: Vec<[i64; 2]> = pairs
            .filter(|(_, (before, after))| *before != after)
            .map(|(i, (before, after))| [i as i64, i64::from(after) - i64::from(*before)])
            .collect();
        fighter.stages = Some(Some(stages));
        if stages.iter().any(|value| *value != 0) {
            self.add("sg", key, json!({"v": changes}));
        }
    }

    fn send_next(&mut self, team: &mut Team) {
        if team.active.is_some() {
            return;
        }
        let ready = |key: &&String| {
            let alive = |(known, mon): &(String, Fighter)| known == *key && mon.hp > 0;
            team.mons.iter().any(alive) && self.is_seen(key)
        };
        let Some(next) = team.order.iter().find(ready).cloned() else {
            return;
        };
        if !self.herd {
            for (_, mon) in team.mons.iter_mut().filter(|(key, _)| *key == next) {
                mon.stages = Some(None);
            }
            self.add("in", &next, Value::Null);
        }
        team.active = Some(next);
    }
}

pub fn add_level(record: &mut Value, key: &str, mon: &Mon, level: u8, before: u64, now: f64) {
    let start = record["t"].as_f64().unwrap_or(now);
    let since = record["dur"].as_f64().unwrap_or_default();
    let since = if now - start > since {
        json!(tenth(now - start))
    } else {
        record["dur"].clone()
    };
    let event = json!({"t": since, "k": "lv", "s": "me", "id": key, "v": level, "fr": before});
    if let Some(events) = record.get_mut("ev").and_then(Value::as_array_mut) {
        events.push(event);
    }
    let fighter = record.get_mut("me").and_then(|me| me.get_mut(key));
    if let Some(fighter) = fighter {
        set(fighter, "lv", level.into());
        if let Some(most) = mon.hp_max.filter(|most| *most != 0) {
            set(fighter, "hpMax", most.into());
        }
    }
}

pub fn public(record: &Value) -> Value {
    let (Some(seen), Some(foes)) = (record["foeSeen"].as_array(), record["foe"].as_object()) else {
        return record.clone();
    };
    let shown = |key: &str| seen.iter().any(|known| known == key);
    let hidden: HashSet<&str> = foes
        .keys()
        .map(String::as_str)
        .filter(|key| !shown(key))
        .collect();
    let kept: Map<String, Value> = foes
        .iter()
        .filter(|(key, _)| shown(key))
        .map(|(key, mon)| (key.clone(), mon.clone()))
        .collect();
    let order: Vec<&Value> = seen
        .iter()
        .filter(|key| key.as_str().is_some_and(|key| foes.contains_key(key)))
        .collect();
    let events = record["ev"].as_array().into_iter().flatten();
    let events: Vec<&Value> = events.filter(|event| !names(event, &hidden)).collect();
    let (order, events) = (json!(order), json!(events));
    let mut out = record.clone();
    set(&mut out, "foe", kept.into());
    set(&mut out, "foeOrder", order);
    set(&mut out, "ev", events);
    out
}

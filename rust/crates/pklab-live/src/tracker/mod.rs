mod handheld;
mod record;
mod soul;
mod store;

use crate::engine::species_name;
use crate::mon::{identity, mon_key, Mon};
use record::Record;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;

use soul::{party_identities, Caught, Soul, SoulBattle};
pub use soul::{Boxes, SoulAsk, SoulEdit, SoulError, SoulPlace, Team};
pub use store::Error;
use store::{Journal, Result};

const CAPTURE_WINDOW: f64 = 180.0;
const BATTLE_GAP: f64 = 4.0;
const LATE_LEVELS: f64 = 20.0;
const SAVE_EVERY: f64 = 10.0;
const MOST_EVENTS: usize = 60;
const MOST_BATTLES: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BattleKind {
    Wild,
    Trainer,
}

impl BattleKind {
    pub fn key(self) -> &'static str {
        match self {
            BattleKind::Wild => "wild",
            BattleKind::Trainer => "trainer",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Seen<'a> {
    pub entries: Vec<&'a Mon>,
    pub visible: Option<Vec<&'a Mon>>,
    pub foes: Vec<&'a Mon>,
    pub party: Vec<&'a Mon>,
    pub battle: Option<BattleKind>,
    pub area: Option<&'a str>,
    pub game: Option<&'a str>,
    pub trainer: Option<&'a Trainer>,
    pub soul: SoulPlace<'a>,
    pub handheld_capture: Option<bool>,
    pub handheld_boxes: Option<&'a [Mon]>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trainer {
    pub name: String,
    pub class: String,
}

#[derive(Clone)]
struct Battle {
    kind: BattleKind,
    species: u16,
    area: Option<String>,
    seen: f64,
    end: Option<f64>,
    known: Vec<String>,
    species_met: Vec<u16>,
    route_checked: bool,
    new_route: Option<String>,
    stale: Vec<String>,
    soul: SoulBattle,
    handheld: Option<handheld::HandheldBattle>,
}

impl Battle {
    fn is_transformed(&self, seen: &Seen, foe: &Mon) -> bool {
        let handheld = self.handheld.as_ref();
        handheld.is_some_and(|battle| battle.is_transformed(seen, foe))
    }
}

fn filled(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

fn shown_name(species: u16) -> String {
    species_name(species).map_or_else(|| format!("#{species}"), Into::into)
}

#[derive(Default)]
struct Session {
    last_tick: Option<f64>,
    seeded: bool,
    battle: Option<(Battle, Record)>,
    last_battle: Option<Battle>,
    hp: HashMap<String, u16>,
    fainting: HashMap<String, u32>,
    closed: Option<f64>,
}

pub struct Tracker {
    folder: PathBuf,
    rom: Option<String>,
    load_failed: Option<String>,
    data: Option<Journal>,
    dirty: bool,
    last_save: f64,
    session: Session,
    late_levels: HashMap<String, u8>,
    game: Option<String>,
    soul: Soul,
}

impl Tracker {
    pub fn new(base: impl Into<PathBuf>) -> Self {
        Self {
            folder: base.into().join("journal"),
            rom: None,
            load_failed: None,
            data: None,
            dirty: false,
            last_save: 0.0,
            session: Session::default(),
            late_levels: HashMap::new(),
            game: None,
            soul: Soul::default(),
        }
    }

    pub fn path(&self, rom: &str) -> std::io::Result<PathBuf> {
        store::path(&self.folder, rom)
    }

    pub fn save(&mut self, force: bool, now: f64) {
        let (Some(rom), Some(data)) = (&self.rom, &mut self.data) else {
            return;
        };
        if !self.dirty || (!force && now - self.last_save < SAVE_EVERY) {
            return;
        }
        data.0.insert("updated".into(), (now as i64).into());
        if store::write(&self.folder, rom, data).is_ok() {
            self.dirty = false;
            self.last_save = now;
        }
    }

    fn switch(&mut self, rom: Option<&str>, now: f64) -> Result<()> {
        if rom == self.rom.as_deref() {
            return Ok(());
        }
        self.save(true, now);
        self.data = match filled(rom) {
            Some(rom) => Some(store::load(&self.folder, rom)?),
            None => None,
        };
        self.rom = rom.map(Into::into);
        self.session = Session::default();
        self.soul = Soul::default();
        Ok(())
    }

    pub fn renew(&mut self, rom: &str) -> std::io::Result<()> {
        if self.rom.as_deref() == Some(rom) {
            self.rom = None;
            self.data = None;
            self.dirty = false;
        }
        let path = self.path(rom)?;
        if path.is_file() {
            store::set_aside(&path, "ancien")?;
        }
        Ok(())
    }

    fn journal(&mut self) -> Result<&mut Journal> {
        self.dirty = true;
        self.data.as_mut().ok_or(Error::Damaged("journal"))
    }

    fn event(&mut self, now: f64, kind: &str, fields: Value) -> Result<()> {
        let mut event = Map::new();
        event.insert("t".into(), (now as i64).into());
        event.insert("k".into(), kind.into());
        if let Value::Object(fields) = fields {
            event.extend(fields);
        }
        let events = self.journal()?.list("events")?;
        events.push(event.into());
        events.drain(..events.len().saturating_sub(MOST_EVENTS));
        Ok(())
    }

    pub fn update(&mut self, rom: Option<&str>, seen: &Seen, now: f64) -> Result<()> {
        if let Err(error) = self.switch(rom, now) {
            let again = self.load_failed.as_deref() == rom;
            self.load_failed = rom.map(Into::into);
            return if again { Ok(()) } else { Err(error) };
        }
        self.load_failed = None;
        if let Some(game) = filled(seen.game) {
            self.game = Some(game.into());
        }
        self.soul_stands(seen, now);
        if self.data.is_none() {
            return Ok(());
        }
        if let Some(last) = self.session.last_tick {
            self.journal()?.add_play(now - last)?;
        }
        self.session.last_tick = Some(now);
        self.visit(filled(seen.area), now)?;
        self.soul_sees(&seen.party);
        if !seen.party.is_empty() {
            if self.session.seeded {
                self.follow(seen, now)?;
            } else {
                self.seed(&seen.party)?;
            }
        }
        self.save(false, now);
        Ok(())
    }

    fn visit(&mut self, area: Option<&str>, now: f64) -> Result<()> {
        let (Some(area), Some(data)) = (area, &mut self.data) else {
            return Ok(());
        };
        let areas = data.list("areas")?;
        if areas.iter().any(|known| known == area) {
            return Ok(());
        }
        areas.push(area.into());
        if self.session.seeded {
            self.event(now, "area", json!({"area": area}))?;
        }
        Ok(())
    }

    fn seed(&mut self, party: &[&Mon]) -> Result<()> {
        for (mon, soul_id) in party.iter().zip(party_identities(party)) {
            let id = identity(mon);
            let seen = self.journal()?.list("seen")?;
            if !seen.iter().any(|known| *known == id) {
                seen.push(id.clone().into());
            }
            self.session.hp.insert(soul_id.unwrap_or(id), mon.hp);
        }
        self.session.seeded = true;
        Ok(())
    }

    fn follow(&mut self, seen: &Seen, now: f64) -> Result<()> {
        self.battles(seen, now)?;
        if let Some((battle, record)) = &mut self.session.battle {
            if let Some(trainer) = seen.trainer.filter(|_| battle.kind == BattleKind::Trainer) {
                record.name(trainer);
            }
            let other = battle.kind == BattleKind::Trainer && seen.battle == Some(BattleKind::Wild);
            if !other && !seen.entries.is_empty() {
                record.log(seen, battle.area.as_deref(), self.game.as_deref(), now);
            }
        }
        if self.session.battle.is_none() {
            self.add_late_levels(&seen.party, now)?;
        }
        self.follow_party(seen, now)?;
        self.soul_handheld_capture(seen, now)?;
        self.soul_boxes(seen, now)?;
        self.expire_routes(now)?;
        self.soul_expires(now)
    }

    fn battles(&mut self, seen: &Seen, now: f64) -> Result<()> {
        let (Some(kind), Some(first)) = (seen.battle, seen.entries.first()) else {
            let over = |(battle, _): &(Battle, Record)| now - battle.seen > BATTLE_GAP;
            if self.session.battle.as_ref().is_some_and(over) {
                self.end_battle(now)?;
            }
            return Ok(());
        };
        let area = filled(seen.area);
        let keys: Vec<String> = seen.entries.iter().map(|mon| mon_key(mon)).collect();
        let replaced = self
            .session
            .battle
            .as_ref()
            .is_some_and(|(battle, record)| {
                let known = |key: &String| record.has_foe(key) || battle.stale.contains(key);
                match (battle.kind, kind) {
                    (BattleKind::Wild, BattleKind::Wild) => {
                        record.has_foes()
                            && !battle.is_transformed(seen, first)
                            && !keys.iter().any(|key| record.has_foe(key))
                    }
                    (BattleKind::Trainer, BattleKind::Wild) => !keys.iter().any(known),
                    _ => false,
                }
            });
        if replaced {
            self.end_battle(now)?;
        }
        match &mut self.session.battle {
            None => {
                let battle = Battle {
                    kind,
                    species: first.species,
                    area: seen.area.map(Into::into),
                    seen: now,
                    end: None,
                    known: vec![],
                    species_met: vec![],
                    route_checked: false,
                    new_route: None,
                    stale: vec![],
                    soul: SoulBattle::default(),
                    handheld: handheld::HandheldBattle::start(seen),
                };
                let record = Record::new(kind, seen.area, self.game.as_deref(), now);
                self.session.battle = Some((battle, record));
                if kind == BattleKind::Wild {
                    self.journal()?.count("encounters", 1)?;
                } else {
                    self.journal()?.count("trainers", 1)?;
                    self.event(now, "trainer", json!({"area": seen.area}))?;
                }
            }
            Some((battle, _)) if battle.kind == BattleKind::Wild && kind == BattleKind::Trainer => {
                self.becomes_trainer(seen, &keys, now)?;
            }
            Some((battle, _)) => {
                battle.seen = now;
                if filled(battle.area.as_deref()).is_none() && area.is_some() {
                    battle.area = area.map(Into::into);
                }
            }
        }
        if kind == BattleKind::Wild {
            self.meet(seen, &keys, now)?;
        }
        self.claim_route(now)?;
        self.soul_meets(seen.entries.first().copied(), now)
    }

    fn meet(&mut self, seen: &Seen, keys: &[String], now: f64) -> Result<()> {
        for (mon, key) in seen.entries.iter().zip(keys) {
            let Some((battle, _)) = &mut self.session.battle else {
                break;
            };
            let is_known = battle.known.contains(key) || battle.is_transformed(seen, mon);
            if battle.kind != BattleKind::Wild || is_known {
                continue;
            }
            battle.known.push(key.clone());
            battle.species_met.push(mon.species);
            battle.soul.meets(mon);
            if mon.shiny {
                self.journal()?.count("shiny", 1)?;
                let name = shown_name(mon.species);
                let fields = json!({"sp": mon.species, "name": name, "area": seen.area});
                self.event(now, "shiny", fields)?;
            }
        }
        Ok(())
    }

    fn claim_route(&mut self, now: f64) -> Result<()> {
        let (Some((battle, _)), Some(data)) = (&mut self.session.battle, &mut self.data) else {
            return Ok(());
        };
        if battle.kind != BattleKind::Wild || battle.route_checked || !data.nuzlocke() {
            return Ok(());
        }
        let Some(area) = filled(battle.area.as_deref()) else {
            return Ok(());
        };
        battle.route_checked = true;
        let routes = data.map("routes")?;
        if !routes.contains_key(area) {
            let name = shown_name(battle.species);
            let route =
                json!({"sp": battle.species, "name": name, "st": "pending", "t": now as i64});
            routes.insert(area.into(), route);
            battle.new_route = Some(area.into());
            self.dirty = true;
        }
        Ok(())
    }

    fn becomes_trainer(&mut self, seen: &Seen, keys: &[String], now: f64) -> Result<()> {
        let area = filled(seen.area);
        let Some((battle, record)) = &mut self.session.battle else {
            return Ok(());
        };
        let new_route = battle.new_route.take();
        battle.kind = BattleKind::Trainer;
        battle.seen = now;
        if let Some(first) = seen.entries.first() {
            battle.species = first.species;
        }
        let place = area.or(battle.area.as_deref()).map(String::from);
        if filled(battle.area.as_deref()).is_none() && area.is_some() {
            battle.area = area.map(Into::into);
        }
        battle.stale = record.becomes_trainer(keys);
        let soul = battle.soul.clone();
        self.soul_was_trainer(&soul)?;
        let data = self.journal()?;
        data.count("encounters", -1)?;
        if let Some(area) = new_route {
            let routes = data.map("routes")?;
            let pending = routes.get(&area).is_some_and(|route| {
                let caught = route.get("id").and_then(Value::as_str);
                route.get("st") == Some(&json!("pending")) && filled(caught).is_none()
            });
            if pending {
                routes.shift_remove(&area);
            }
        }
        data.count("trainers", 1)?;
        self.event(now, "trainer", json!({"area": place}))
    }

    fn end_battle(&mut self, now: f64) -> Result<()> {
        let Some((mut battle, record)) = self.session.battle.take() else {
            return Ok(());
        };
        self.soul_battle_ends(&battle.soul, now)?;
        let closed = record.close(battle.seen);
        battle.end = Some(now);
        self.session.last_battle = Some(battle);
        self.session.closed = Some(now);
        let battles = self.journal()?.list("battles")?;
        battles.push(closed);
        battles.drain(..battles.len().saturating_sub(MOST_BATTLES));
        Ok(())
    }

    fn add_late_levels(&mut self, party: &[&Mon], now: f64) -> Result<()> {
        let recent = |end: f64| now - end <= LATE_LEVELS;
        if !self.session.closed.is_some_and(recent) {
            return Ok(());
        }
        let Some(data) = &mut self.data else {
            return Ok(());
        };
        let Some(record) = data.list("battles")?.last_mut() else {
            return Ok(());
        };
        for mon in party {
            let (key, Some(level)) = (mon_key(mon), mon.level.filter(|level| *level > 0)) else {
                continue;
            };
            let before = record
                .get("me")
                .and_then(|me| me.get(&key)?.get("lv")?.as_u64())
                .unwrap_or_default();
            if before == 0 || u64::from(level) <= before {
                continue;
            }
            if self.late_levels.insert(key.clone(), level) != Some(level) {
                continue;
            }
            record::add_level(record, &key, mon, level, before, now);
            self.dirty = true;
        }
        Ok(())
    }

    fn follow_party(&mut self, seen: &Seen, now: f64) -> Result<()> {
        let party = &seen.party;
        for (mon, soul_id) in party.iter().zip(party_identities(party)) {
            let id = identity(mon);
            let known = self.journal_list("seen")?.iter().any(|seen| *seen == id);
            if !known {
                self.journal()?.list("seen")?.push(id.clone().into());
                let caught = soul_id
                    .as_deref()
                    .filter(|_| seen.handheld_capture.is_none());
                self.new_mon(mon, &id, caught, now)?;
            }
            let hp_id = soul_id.as_ref().unwrap_or(&id);
            let before = self.session.hp.get(hp_id).copied();
            if let Some(soul_id) = &soul_id {
                self.soul_follows(soul_id, before, mon.hp)?;
            }
            if before.unwrap_or_default() == 0 || mon.hp > 0 {
                self.session.fainting.remove(hp_id);
                self.session.hp.insert(hp_id.clone(), mon.hp);
                continue;
            }
            let times = self.session.fainting.entry(hp_id.clone()).or_default();
            *times += 1;
            if *times >= 2 {
                self.session.fainting.remove(hp_id);
                self.session.hp.insert(hp_id.clone(), 0);
                self.faints(mon, &id, now)?;
                if let Some(soul_id) = &soul_id {
                    self.soul_loses(soul_id)?;
                }
            }
        }
        Ok(())
    }

    fn journal_list(&mut self, key: &'static str) -> Result<&mut Vec<Value>> {
        let data = self.data.as_mut().ok_or(Error::Damaged(key))?;
        data.list(key)
    }

    fn faints(&mut self, mon: &Mon, id: &str, now: f64) -> Result<()> {
        self.journal()?.count("kos", 1)?;
        let name = shown_name(mon.species);
        self.event(now, "ko", json!({"sp": mon.species, "name": name}))?;
        let data = self.journal()?;
        if data.nuzlocke() {
            for route in data.map("routes")?.values_mut() {
                if route["id"] == id && route["st"] == "alive" {
                    store::set(route, "st", "dead".into());
                }
            }
        }
        Ok(())
    }

    fn new_mon(&mut self, mon: &Mon, id: &str, soul_id: Option<&str>, now: f64) -> Result<()> {
        if mon.egg {
            return Ok(());
        }
        let current = self.session.battle.as_ref().map(|(battle, _)| battle);
        let wild = current
            .filter(|battle| battle.kind == BattleKind::Wild)
            .or(self.session.last_battle.as_ref())
            .filter(|battle| {
                let met = if battle.species_met.is_empty() {
                    battle.species == mon.species
                } else {
                    battle.species_met.contains(&mon.species)
                };
                let since = now - battle.end.unwrap_or(now);
                battle.kind == BattleKind::Wild && met && since < CAPTURE_WINDOW
            });
        let name = shown_name(mon.species);
        let Some((area, soul)) = wild.map(|battle| (battle.area.clone(), battle.soul.clone()))
        else {
            self.event(now, "gift", json!({"sp": mon.species, "name": name}))?;
            return match soul_id {
                Some(id) => self.soul_catches(mon, id, None),
                None => Ok(()),
            };
        };
        let caught = Caught {
            species: mon.species,
            shiny: mon.shiny,
            level: mon.level,
            area: area.as_deref(),
        };
        self.record_capture(&caught, id, now)?;
        match soul_id {
            Some(id) => self.soul_catches(mon, id, Some(&soul)),
            None => Ok(()),
        }
    }

    fn record_capture(&mut self, caught: &Caught, id: &str, now: f64) -> Result<()> {
        let Caught { species, area, .. } = *caught;
        self.mark_capture(species)?;
        self.journal()?.count("captures", 1)?;
        let fields = json!({"sp": species, "name": shown_name(species), "area": area,
                            "shiny": caught.shiny, "level": caught.level});
        self.event(now, "capture", fields)?;
        let data = self.journal()?;
        if data.nuzlocke() {
            let routes = data.map("routes")?;
            let route = filled(area).and_then(|area| routes.get_mut(area));
            if let Some(route) = route {
                if route["st"] == "pending" && route["sp"] == species {
                    store::set(route, "st", "alive".into());
                    store::set(route, "id", id.into());
                }
            }
        }
        Ok(())
    }

    fn mark_capture(&mut self, species: u16) -> Result<()> {
        if let Some((battle, record)) = &mut self.session.battle {
            if battle.kind == BattleKind::Wild && record.capture(species) {
                self.dirty = true;
                return Ok(());
            }
        }
        let battles = self.journal_list("battles")?;
        let wild = battles.iter_mut().rev().find(|old| old["type"] == "wild");
        let Some(record) = wild else {
            return Ok(());
        };
        let mut foes = record["foe"].as_object().into_iter().flat_map(Map::values);
        if foes.any(|foe| foe["sp"] == species) && record["res"] != "cap" {
            store::set(record, "res", "cap".into());
            self.dirty = true;
        }
        Ok(())
    }

    fn expire_routes(&mut self, now: f64) -> Result<()> {
        let Some(data) = self.data.as_mut().filter(|data| data.nuzlocke()) else {
            return Ok(());
        };
        if self.session.battle.is_some() {
            return Ok(());
        }
        for route in data.map("routes")?.values_mut() {
            let since = now - route["t"].as_f64().unwrap_or(now);
            if route["st"] == "pending" && since > CAPTURE_WINDOW + 60.0 {
                store::set(route, "st", "miss".into());
                self.dirty = true;
            }
        }
        Ok(())
    }

    pub fn fight(&self, foe_pressure: bool, my_pressure: bool) -> (Option<u32>, Option<&str>) {
        self.session
            .battle
            .as_ref()
            .map_or((None, None), |(_, record)| {
                let turns = record.turns(foe_pressure, my_pressure);
                (Some(turns), record.active())
            })
    }

    pub fn seen_foes(&self) -> &[String] {
        let record = self.session.battle.as_ref().map(|(_, record)| record);
        record.map_or(&[], Record::seen_foes)
    }

    fn is_live(&self, rom: &str) -> bool {
        self.rom.as_deref() == Some(rom) && self.data.is_some()
    }

    fn read<T>(&self, rom: &str, view: impl FnOnce(&Journal) -> T) -> Result<T> {
        match &self.data {
            Some(data) if self.is_live(rom) => Ok(view(data)),
            _ => Ok(view(&store::load(&self.folder, rom)?)),
        }
    }

    pub fn get(&self, rom: &str) -> Result<Option<Value>> {
        if rom.is_empty() {
            return Ok(None);
        }
        let live = self.rom.as_deref() == Some(rom);
        let out = self.read(rom, |data| {
            let mut out = data.0.clone();
            out.shift_remove("seen");
            let battles = out.shift_remove("battles");
            let battles = battles
                .as_ref()
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            out.insert("nBattles".into(), battles.into());
            out.insert("live".into(), live.into());
            out
        })?;
        Ok(Some(out.into()))
    }

    pub fn battles_of(&self, rom: &str) -> Result<Option<Vec<Value>>> {
        if rom.is_empty() {
            return Ok(None);
        }
        let mut out = self.read(rom, |data| {
            let battles = data.0.get("battles").and_then(Value::as_array);
            battles.cloned().unwrap_or_default()
        })?;
        if let Some((_, record)) = &self.session.battle {
            if self.rom.as_deref() == Some(rom) {
                let mut current = record.to_json();
                store::set(&mut current, "live", true.into());
                out.push(current);
            }
        }
        Ok(Some(out.iter().rev().map(record::public).collect()))
    }

    fn change(
        &mut self,
        rom: &str,
        now: f64,
        change: impl FnOnce(&mut Journal) -> Result<()>,
    ) -> Result<bool> {
        if self.is_live(rom) {
            change(self.journal()?)?;
            self.save(true, now);
            return Ok(true);
        }
        let mut data = store::load(&self.folder, rom)?;
        change(&mut data)?;
        Ok(store::write(&self.folder, rom, &data).is_ok())
    }

    pub fn clear_battles(&mut self, rom: &str, now: f64) -> Result<bool> {
        let live = self.is_live(rom);
        if let (Some((battle, record)), true) = (&mut self.session.battle, live) {
            *record = Record::new(
                battle.kind,
                battle.area.as_deref(),
                self.game.as_deref(),
                now,
            );
        }
        let done = self.change(rom, now, |data| {
            data.0.insert("battles".into(), json!([]));
            Ok(())
        })?;
        Ok(done && !(live && self.dirty))
    }

    pub fn edit(
        &mut self,
        rom: &str,
        nuzlocke: Option<bool>,
        route: Option<(&str, &str)>,
        now: f64,
    ) -> Result<bool> {
        self.change(rom, now, |data| {
            if let Some(on) = nuzlocke {
                data.0.insert("nuzlocke".into(), on.into());
            }
            let known = ["alive", "dead", "miss", "pending"];
            if let Some((area, status)) = route.filter(|(_, status)| known.contains(status)) {
                if let Some(route) = data.map("routes")?.get_mut(area) {
                    store::set(route, "st", status.into());
                }
            }
            Ok(())
        })
    }
}

use super::store::{set, Error, Result};
use super::{filled, Battle, BattleKind, Seen, Tracker, CAPTURE_WINDOW};
use crate::mon::{identity, soul_identity, Mon};
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

const FIELD_WAIT: f64 = 6.0;
const BOX_EVERY: f64 = 0.4;
const LONGEST_LABEL: usize = 120;
const TEAM_SLOTS: std::ops::RangeInclusive<u8> = 1..=6;

type Matches<'a> = dyn Fn(&HashMap<u32, u16>) -> Option<BTreeSet<u32>> + 'a;

#[derive(Clone, Copy)]
pub struct Boxes<'a> {
    pub party: u32,
    pub matches: &'a Matches<'a>,
}

impl std::fmt::Debug for Boxes<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Boxes({:#x})", self.party)
    }
}

#[derive(Debug, Clone, Default)]
pub struct SoulPlace<'a> {
    pub zone: Option<i64>,
    pub label: Option<&'a str>,
    pub in_field: bool,
    pub boxes: Option<Boxes<'a>>,
}

#[derive(Default)]
pub(super) struct Soul {
    pub session: Option<String>,
    party: Vec<(String, u16)>,
    forms: Vec<u8>,
    no_duplicates: bool,
    zone: Option<i64>,
    label: Option<String>,
    field_since: Option<f64>,
    revived: HashSet<String>,
}

#[derive(Clone, Default)]
pub(super) struct SoulBattle {
    session: Option<String>,
    area: Option<String>,
    wild: Vec<Wild>,
    origin: Option<u32>,
    before: HashMap<u32, bool>,
    next: f64,
}

#[derive(Clone)]
struct Wild {
    pid: u32,
    species: u16,
    level: Option<u8>,
    shiny: bool,
}

pub(super) struct Caught<'a> {
    pub species: u16,
    pub shiny: bool,
    pub level: Option<u8>,
    pub area: Option<&'a str>,
}

#[derive(Debug)]
pub enum SoulError {
    Refused(&'static str),
    Journal(Error),
}

impl From<Error> for SoulError {
    fn from(error: Error) -> Self {
        SoulError::Journal(error)
    }
}

type Answer<T> = std::result::Result<T, SoulError>;

pub enum Team {
    Auto,
    Chosen(Vec<String>),
}

#[derive(Default)]
pub struct SoulAsk<'a> {
    pub active: bool,
    pub lost: Vec<&'a str>,
    pub kept: Vec<&'a str>,
    pub buried: Vec<&'a str>,
    pub starter: Option<&'a str>,
    pub team: Option<Team>,
}

#[derive(Default)]
pub struct SoulEdit<'a> {
    pub area: &'a str,
    pub kind: Option<&'a str>,
    pub identity: Option<&'a str>,
    pub label: Option<&'a str>,
}

type Run = Map<String, Value>;

fn is(entry: &Value, status: &str) -> bool {
    entry.get("st").and_then(Value::as_str) == Some(status)
}

fn text<'a>(entry: &'a Value, key: &str) -> Option<&'a str> {
    entry.get(key).and_then(Value::as_str)
}

fn species(entry: &Value) -> Result<&Value> {
    entry.get("sp").ok_or(Error::Damaged("soul_runs"))
}

fn label(entry: &Value) -> Result<String> {
    let label = text(entry, "label").ok_or(Error::Damaged("soul_runs"))?;
    Ok(label.chars().take(LONGEST_LABEL).collect())
}

fn shown(area: &str, entry: &Value) -> Result<Value> {
    let status = text(entry, "st").ok_or(Error::Damaged("soul_runs"))?;
    let status = if status == "retired" { "alive" } else { status };
    Ok(json!({"area": area, "label": label(entry)?, "species": species(entry)?, "status": status}))
}

fn occupied(run: &Run) -> HashSet<String> {
    let ids = run.values().filter_map(|entry| text(entry, "id"));
    ids.map(Into::into).collect()
}

fn nobody() -> Value {
    json!({"encounters": [], "starters": [], "starter": null})
}

pub(super) fn party_identities(party: &[&Mon]) -> Vec<Option<String>> {
    let ids: Vec<_> = party.iter().map(|mon| soul_identity(mon)).collect();
    ids.iter()
        .map(|id| {
            let id = id.as_ref()?;
            let unique = ids.iter().filter(|other| other.as_ref() == Some(id));
            (unique.count() == 1).then(|| id.clone())
        })
        .collect()
}

impl SoulBattle {
    pub fn meets(&mut self, mon: &Mon) {
        if let Some(pid) = mon.pid {
            self.wild.push(Wild {
                pid,
                species: mon.species,
                level: mon.level,
                shiny: mon.shiny,
            });
        }
    }

    fn area_in(&self, session: Option<&str>) -> Option<&str> {
        let same = session.is_some() && self.session.as_deref() == session;
        self.area.as_deref().filter(|_| same)
    }
}

impl Tracker {
    pub(crate) fn soul_is_active(&self) -> bool {
        self.soul.session.is_some()
    }

    pub fn set_soul_rules(&mut self, no_duplicates: bool) {
        self.soul.no_duplicates = no_duplicates;
    }

    pub fn soul_party(&self) -> Vec<(u16, u8)> {
        let party = self.soul.party.iter().zip(&self.soul.forms);
        party
            .map(|((_, species), form)| (*species, *form))
            .collect()
    }

    pub(super) fn soul_stands(&mut self, seen: &Seen, now: f64) {
        let place = &seen.soul;
        self.soul.zone = place.zone.filter(|zone| *zone != 0);
        self.soul.label = filled(place.label).map(Into::into);
        let rests = self.soul.session.is_some() && place.in_field && seen.battle.is_none();
        self.soul.field_since = rests.then(|| self.soul.field_since.unwrap_or(now));
    }

    pub(super) fn soul_sees(&mut self, party: &[&Mon]) {
        (self.soul.party, self.soul.forms) = party
            .iter()
            .zip(party_identities(party))
            .filter(|(mon, _)| mon.hp > 0)
            .filter_map(|(mon, id)| Some(((id?, mon.species), mon.form)))
            .unzip();
    }

    pub(super) fn soul_renames(&mut self, party: &[&Mon]) -> Result<()> {
        for (mon, id) in party.iter().zip(party_identities(party)) {
            let Some(id) = id.filter(|_| mon.pid.is_none()) else {
                continue;
            };
            let old = identity(mon);
            if party.iter().filter(|mon| identity(mon) == old).count() != 1 {
                continue;
            }
            let Some(run) = self.soul_run()? else {
                return Ok(());
            };
            if occupied(run).contains(&id) {
                continue;
            }
            let mut renamed = false;
            for entry in run.values_mut() {
                if text(entry, "id") == Some(&old) {
                    set(entry, "id", id.clone().into());
                    renamed = true;
                }
            }
            self.dirty |= renamed;
        }
        Ok(())
    }

    fn party_species(&self, id: &str) -> Option<u16> {
        let mut party = self.soul.party.iter();
        party.find(|(known, _)| known == id).map(|found| found.1)
    }

    fn run_of(&mut self, session: &str) -> Result<&mut Run> {
        let damaged = || Error::Damaged("soul_runs");
        let data = self.data.as_mut().ok_or_else(damaged)?;
        let runs = data.0.entry("soul_runs").or_insert_with(|| json!({}));
        let runs = runs.as_object_mut().ok_or_else(damaged)?;
        let run = runs.entry(session).or_insert_with(|| json!({}));
        run.as_object_mut().ok_or_else(damaged)
    }

    fn soul_run(&mut self) -> Result<Option<&mut Run>> {
        match self.soul.session.clone() {
            Some(session) => self.run_of(&session).map(Some),
            None => Ok(None),
        }
    }

    pub(super) fn soul_meets(&mut self, first: Option<&Mon>, now: f64) -> Result<()> {
        let Some(session) = self.soul.session.clone() else {
            return Ok(());
        };
        self.soul_claims(&session, first, now)?;
        let Some((battle, _)) = &mut self.session.battle else {
            return Ok(());
        };
        let Some(area) = battle.soul.area_in(Some(&session)).map(String::from) else {
            return Ok(());
        };
        let wild = battle.soul.wild.iter();
        let candidates: Run = wild
            .map(|mon| (format!("p{}", mon.pid), mon.species.into()))
            .collect();
        let Some(first) = candidates.keys().next().cloned() else {
            return Ok(());
        };
        let candidates = Value::from(candidates);
        let run = self.run_of(&session)?;
        let entry = run.get_mut(&area).filter(|entry| is(entry, "pending"));
        let entry = entry.filter(|entry| entry.get("wildIds") != Some(&candidates));
        let Some(entry) = entry else {
            return Ok(());
        };
        set(entry, "wildIds", candidates);
        set(entry, "wildId", first.into());
        self.dirty = true;
        if let Some((battle, _)) = &mut self.session.battle {
            battle.soul.next = 0.0;
        }
        Ok(())
    }

    fn soul_claims(&mut self, session: &str, first: Option<&Mon>, now: f64) -> Result<()> {
        let (Some(zone), Some((battle, _))) = (self.soul.zone, &mut self.session.battle) else {
            return Ok(());
        };
        let known = battle.soul.session.as_deref() == Some(session);
        if battle.kind != BattleKind::Wild || known {
            return Ok(());
        }
        battle.soul.session = Some(session.into());
        let met = battle.species;
        let area = format!("z{zone}");
        let no_duplicates = self.soul.no_duplicates;
        let label = self.soul.label.clone();
        let run = self.run_of(session)?;
        let caught = || {
            let mut settled = run.values().filter(|entry| !is(entry, "pending"));
            settled.any(|entry| entry.get("sp") == Some(&met.into()))
        };
        if run.contains_key(&area) || no_duplicates && caught() {
            return Ok(());
        }
        let label = label.unwrap_or_else(|| format!("Zone {zone}"));
        let wild = first.filter(|mon| mon.pid.is_some()).map(identity);
        let entry =
            json!({"sp": met, "label": label, "st": "pending", "t": now as i64, "wildId": wild});
        run.insert(area.clone(), entry);
        if let Some((battle, _)) = &mut self.session.battle {
            battle.soul.area = Some(area);
        }
        self.dirty = true;
        Ok(())
    }

    pub(super) fn soul_was_trainer(&mut self, battle: &SoulBattle) -> Result<()> {
        let (Some(session), Some(area)) = (&battle.session, &battle.area) else {
            return Ok(());
        };
        let run = self.run_of(session)?;
        if run.get(area).is_some_and(|entry| is(entry, "pending")) {
            run.shift_remove(area);
        }
        Ok(())
    }

    pub(super) fn soul_battle_ends(&mut self, battle: &SoulBattle, now: f64) -> Result<()> {
        let Some(area) = battle.area_in(self.soul.session.as_deref()) else {
            return Ok(());
        };
        let entry = self.soul_run()?.and_then(|run| run.get_mut(area));
        if let Some(entry) = entry.filter(|entry| is(entry, "pending")) {
            set(entry, "ended", now.into());
            self.dirty = true;
        }
        Ok(())
    }

    pub(super) fn soul_catches(
        &mut self,
        mon: &Mon,
        id: &str,
        wild: Option<&SoulBattle>,
    ) -> Result<()> {
        let session = self.soul.session.clone();
        let area = wild.and_then(|wild| wild.area_in(session.as_deref()));
        let Some(run) = self.soul_run()? else {
            return Ok(());
        };
        let wanted = Value::from(mon.species);
        let caught = |entry: &mut Value| {
            set(entry, "st", "alive".into());
            set(entry, "id", id.into());
        };
        let met = |entry: &&mut Value| {
            let many = entry.get("wildIds").and_then(Value::as_object);
            match many.filter(|many| !many.is_empty()) {
                Some(many) => many.get(id) == Some(&wanted),
                None => text(entry, "wildId") == Some(id) && entry.get("sp") == Some(&wanted),
            }
        };
        let mut waiting = run.values_mut().filter(|entry| is(entry, "pending"));
        if let Some(entry) = waiting.find(|entry| mon.pid.is_some() && met(entry)) {
            caught(entry);
            set(entry, "wildId", id.into());
            set(entry, "sp", wanted);
            return Ok(());
        }
        let entry = area.and_then(|area| run.get_mut(area));
        let entry = entry.filter(|entry| {
            let unnamed = filled(text(entry, "wildId")).is_none();
            is(entry, "pending") && unnamed && entry.get("sp") == Some(&wanted)
        });
        if let Some(entry) = entry {
            caught(entry);
        }
        Ok(())
    }

    pub(super) fn soul_handheld_capture(&mut self, seen: &Seen, now: f64) -> Result<()> {
        let Some((battle, _)) = self.session.battle.as_mut() else {
            return Ok(());
        };
        let area = battle
            .soul
            .area_in(self.soul.session.as_deref())
            .map(String::from);
        let Some((area, capture)) = area.zip(battle.handheld.as_mut()) else {
            return Ok(());
        };
        if battle.kind != BattleKind::Wild {
            return Ok(());
        }
        let Some((mon, id, boxed)) = capture.receipt(seen) else {
            return Ok(());
        };
        let place = battle.area.clone();
        let entry = self.soul_run()?.and_then(|run| run.get_mut(&area));
        if let Some(entry) = entry.filter(|entry| is(entry, "pending")) {
            set(entry, "st", "alive".into());
            set(entry, "id", id.into());
            set(entry, "sp", mon.species.into());
            self.dirty = true;
            if boxed {
                let known = self.journal()?.list("seen")?;
                let journal_id = identity(mon);
                if !known.iter().any(|known| *known == journal_id) {
                    known.push(journal_id.clone().into());
                }
                let caught = Caught {
                    species: mon.species,
                    shiny: mon.shiny,
                    level: mon.level,
                    area: place.as_deref(),
                };
                self.record_capture(&caught, &journal_id, now)?;
            }
        }
        Ok(())
    }

    pub(super) fn soul_follows(&mut self, id: &str, before: Option<u16>, hp: u16) -> Result<()> {
        if hp > 0 {
            self.soul.revived.remove(id);
        } else if before == Some(0) {
            self.soul_loses(id)?;
        }
        Ok(())
    }

    pub(super) fn soul_loses(&mut self, id: &str) -> Result<()> {
        if self.soul.revived.contains(id) {
            return Ok(());
        }
        let mut lost = false;
        for entry in self.soul_run()?.into_iter().flat_map(Map::values_mut) {
            if text(entry, "id") == Some(id) && is(entry, "alive") {
                set(entry, "st", "dead".into());
                lost = true;
            }
        }
        self.dirty |= lost;
        Ok(())
    }

    pub(super) fn soul_expires(&mut self, now: f64) -> Result<()> {
        let Some(since) = self.soul.field_since else {
            return Ok(());
        };
        if self.session.battle.is_some() {
            return Ok(());
        }
        let mut missed = false;
        for entry in self.soul_run()?.into_iter().flat_map(Map::values_mut) {
            let ended = entry.get("ended").or_else(|| entry.get("t"));
            let ended = ended.and_then(Value::as_f64).unwrap_or(since);
            if is(entry, "pending") && now - ended.max(since) > FIELD_WAIT {
                set(entry, "st", "miss".into());
                missed = true;
            }
        }
        self.dirty |= missed;
        Ok(())
    }

    pub(super) fn soul_boxes(&mut self, seen: &Seen, now: f64) -> Result<()> {
        if seen.handheld_capture.is_some() {
            return Ok(());
        }
        let (Some(boxes), Some(session)) = (seen.soul.boxes, self.soul.session.clone()) else {
            return Ok(());
        };
        let current = self.session.battle.as_mut().map(|(battle, _)| battle);
        let Some(battle) = current.or(self.session.last_battle.as_mut()) else {
            return Ok(());
        };
        let since = now - battle.end.unwrap_or(now);
        let Some(area) = battle.soul.area_in(Some(&session)).map(String::from) else {
            return Ok(());
        };
        if battle.kind != BattleKind::Wild || since >= CAPTURE_WINDOW {
            return Ok(());
        }
        let entry = self.soul_run()?.and_then(|run| run.get(&area));
        let named = |entry: &&Value| filled(text(entry, "wildId")).is_some();
        if entry
            .filter(|entry| is(entry, "pending"))
            .filter(named)
            .is_none()
        {
            return Ok(());
        }
        let current = self.session.battle.as_mut().map(|(battle, _)| battle);
        let Some(battle) = current.or(self.session.last_battle.as_mut()) else {
            return Ok(());
        };
        let Some(caught) = battle.newly_boxed(boxes, seen.battle, now) else {
            return Ok(());
        };
        let place = battle.area.clone();
        let id = format!("p{}", caught.pid);
        if let Some(entry) = self.soul_run()?.and_then(|run| run.get_mut(&area)) {
            set(entry, "st", "alive".into());
            set(entry, "id", id.clone().into());
            set(entry, "wildId", id.clone().into());
            set(entry, "sp", caught.species.into());
        }
        let known = self.journal()?.list("seen")?;
        if !known.iter().any(|known| *known == id) {
            known.push(id.clone().into());
        }
        let caught = Caught {
            species: caught.species,
            shiny: caught.shiny,
            level: caught.level,
            area: place.as_deref(),
        };
        self.record_capture(&caught, &id, now)
    }

    fn soul_team(&mut self, session: &str, team: Team, taken: &HashSet<String>) -> Answer<()> {
        let refused = SoulError::Refused("coop_soul_team");
        let party = self.soul.party.clone();
        let run = self.run_of(session)?;
        let slots = TEAM_SLOTS.map(|slot| (slot, format!("t{slot}")));
        let free: Vec<_> = slots.filter(|(_, area)| !run.contains_key(area)).collect();
        let ready = |id: &String| {
            let mon = party.iter().find(|(known, _)| known == id);
            mon.filter(|_| !taken.contains(id)).cloned()
        };
        let chosen: Option<Vec<_>> = match team {
            Team::Auto => {
                let mons = party.iter().filter(|(id, _)| !taken.contains(id));
                Some(mons.take(free.len()).cloned().collect())
            }
            Team::Chosen(ids) => {
                let distinct: BTreeSet<_> = ids.iter().collect();
                let fits = ids.len() <= free.len() && distinct.len() == ids.len();
                if fits {
                    ids.iter().map(ready).collect()
                } else {
                    None
                }
            }
        };
        let Some(chosen) = chosen.filter(|chosen| !chosen.is_empty()) else {
            return Err(refused);
        };
        for ((slot, area), (id, species)) in free.into_iter().zip(chosen) {
            let label = format!("Équipe {slot}");
            let entry = json!({"sp": species, "label": label, "st": "alive", "id": id});
            run.insert(area, entry);
        }
        Ok(())
    }

    fn soul_starter(&mut self, session: &str, starter: &str) -> Answer<()> {
        let species = self.party_species(starter);
        let run = self.run_of(session)?;
        let free = !run.contains_key("starter") && !occupied(run).contains(starter);
        let Some(species) = species.filter(|_| free) else {
            return Err(SoulError::Refused("coop_soul_starter"));
        };
        let entry = json!({"sp": species, "label": "Starter", "st": "alive", "id": starter});
        run.insert("starter".into(), entry);
        Ok(())
    }

    pub fn soul_status(
        &mut self,
        rom: &str,
        session: &str,
        ask: SoulAsk,
        now: f64,
    ) -> Answer<Value> {
        if !self.is_live(rom) {
            return match (&ask.team, ask.starter) {
                (Some(_), _) => Err(SoulError::Refused("coop_soul_team")),
                (None, Some(_)) => Err(SoulError::Refused("coop_soul_starter")),
                (None, None) => Ok(nobody()),
            };
        }
        if !ask.active {
            if self.soul.session.as_deref() == Some(session) {
                self.soul.session = None;
            }
            return Ok(nobody());
        }
        self.soul.session = Some(session.into());
        let mut changed = ask.starter.is_some() || ask.team.is_some();
        let taken = occupied(self.run_of(session)?);
        if let Some(starter) = ask.starter {
            self.soul_starter(session, starter)?;
        }
        if let Some(team) = ask.team {
            self.soul_team(session, team, &taken)?;
        }
        self.dirty |= changed;
        let party = self.soul.party.clone();
        let run = self.run_of(session)?;
        let mut evolved = false;
        for entry in run.values_mut().filter(|entry| is(entry, "alive")) {
            let mut mons = party.iter();
            let mon = mons.find(|(id, _)| text(entry, "id") == Some(id));
            if let Some((_, now)) = mon.filter(|(_, now)| entry.get("sp") != Some(&(*now).into())) {
                set(entry, "sp", (*now).into());
                evolved = true;
            }
        }
        for (areas, from, to) in [
            (&ask.kept, "retired", "alive"),
            (&ask.lost, "alive", "retired"),
        ] {
            for area in areas {
                if let Some(entry) = run.get_mut(*area).filter(|entry| is(entry, from)) {
                    set(entry, "st", to.into());
                    changed = true;
                }
            }
        }
        for area in &ask.buried {
            if let Some(entry) = run.get_mut(*area).filter(|entry| !is(entry, "buried")) {
                let label = entry.get("label").ok_or(Error::Damaged("soul_runs"))?;
                *entry = json!({"sp": species(entry)?, "label": label, "st": "buried"});
                changed = true;
            }
        }
        let run = run.clone();
        self.dirty |= changed || evolved;
        if changed {
            self.save(true, now);
        }
        Ok(report(&run, &party)?)
    }

    pub fn soul_edit(
        &mut self,
        rom: &str,
        session: &str,
        edit: &SoulEdit,
        now: f64,
    ) -> Answer<Option<Value>> {
        let refused = || SoulError::Refused("coop_soul_fix");
        if !self.is_live(rom) || self.soul.session.as_deref() != Some(session) {
            return Err(refused());
        }
        let SoulEdit { area, kind, .. } = *edit;
        let kind = kind.ok_or_else(refused)?;
        let mon = edit.identity;
        let mon = mon.and_then(|id| Some((id, self.party_species(id)?)));
        let run = self.run_of(session)?;
        let known = run.get_mut(area);
        let owner = known.as_ref().and_then(|entry| text(entry, "id"));
        let owner = filled(owner).map(String::from);
        match (kind, known) {
            ("clear", Some(_)) => {
                run.shift_remove(area);
            }
            ("mon", known) => {
                let known = known.map(|entry| text(entry, "label").map(String::from));
                let default = if area == "starter" {
                    Some("Starter")
                } else {
                    edit.label
                };
                let name = known.unwrap_or_else(|| default.map(Into::into));
                let name = name.filter(|name| !name.trim().is_empty());
                let (id, species) = mon.ok_or_else(refused)?;
                let taken = |(other, entry): (&String, &Value)| {
                    other != area && text(entry, "id") == Some(id)
                };
                if run.iter().any(taken) {
                    return Err(refused());
                }
                let name: String = name
                    .ok_or_else(refused)?
                    .chars()
                    .take(LONGEST_LABEL)
                    .collect();
                let entry = json!({"sp": species, "label": name, "st": "alive", "id": id});
                run.insert(area.into(), entry);
            }
            ("dead" | "alive", Some(entry)) => {
                let owner = owner.ok_or_else(refused)?;
                set(entry, "st", kind.into());
                if kind == "alive" {
                    self.soul.revived.insert(owner);
                } else {
                    self.soul.revived.remove(&owner);
                }
            }
            ("miss", Some(entry)) => set(entry, "st", "miss".into()),
            _ => return Err(refused()),
        }
        self.dirty = true;
        self.save(true, now);
        let row = self.run_of(session)?.get(area);
        Ok(row.map(|entry| shown(area, entry)).transpose()?)
    }
}

impl Battle {
    fn newly_boxed(
        &mut self,
        boxes: Boxes,
        fighting: Option<BattleKind>,
        now: f64,
    ) -> Option<Wild> {
        let soul = &mut self.soul;
        if soul.origin != Some(boxes.party) {
            soul.origin = Some(boxes.party);
            soul.before.clear();
            soul.next = 0.0;
        }
        if now < soul.next {
            return None;
        }
        let in_wild = fighting == Some(BattleKind::Wild);
        let wild = soul.wild.iter();
        let targets: HashMap<u32, u16> = wild
            .filter(|mon| in_wild || soul.before.contains_key(&mon.pid))
            .map(|mon| (mon.pid, mon.species))
            .collect();
        if targets.is_empty() {
            return None;
        }
        soul.next = now + BOX_EVERY;
        let found = (boxes.matches)(&targets)?;
        let added = |pid: &&u32| soul.before.get(pid) == Some(&false);
        let added: Vec<u32> = found.iter().filter(added).copied().collect();
        if in_wild {
            for pid in targets.keys() {
                let is_there = found.contains(pid);
                soul.before.entry(*pid).or_insert(is_there);
            }
        }
        let [pid] = added.as_slice() else {
            return None;
        };
        soul.wild.iter().find(|mon| mon.pid == *pid).cloned()
    }
}

fn report(run: &Run, party: &[(String, u16)]) -> Result<Value> {
    let taken = occupied(run);
    let hidden = |entry: &Value| is(entry, "pending") || is(entry, "buried");
    let met = run.iter().filter(|(_, entry)| !hidden(entry));
    let met: Result<Vec<Value>> = met.map(|(area, entry)| shown(area, entry)).collect();
    let starter = run.get("starter");
    let free = party.iter().filter(|(id, _)| !taken.contains(id));
    let starters: Vec<Value> = free
        .filter(|_| starter.is_none())
        .map(|(id, species)| json!({"id": id, "species": species}))
        .collect();
    let gone = run
        .values()
        .filter(|entry| is(entry, "retired") || is(entry, "dead"));
    let faint: Vec<&str> = gone.filter_map(|entry| filled(text(entry, "id"))).collect();
    let team_free = TEAM_SLOTS.filter(|slot| !run.contains_key(&format!("t{slot}")));
    let party: Vec<Value> = party
        .iter()
        .map(|(id, species)| json!({"id": id, "species": species, "used": taken.contains(id)}))
        .collect();
    Ok(json!({
        "encounters": met?, "starters": starters, "starter": starter.and_then(|it| it.get("sp")),
        "faint": faint, "teamFree": team_free.count(), "party": party,
    }))
}

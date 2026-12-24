use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{params, Connection};

use crate::db::{bind, exec, exists, row, rows};
use crate::error::{refuse, Error, Result};
use crate::value::{loads, Dict, Value};

pub const ACTIONS: [&str; 7] = [
    "coop_soul_state",
    "coop_soul_join",
    "coop_soul_leave",
    "coop_soul_sync",
    "coop_soul_plan",
    "coop_soul_fix",
    "coop_soul_rules",
];
const RULES: [&str; 3] = ["types", "dupes", "legend"];
pub const MAX_PLAYERS: usize = 4;

type Rosters = BTreeMap<String, Vec<String>>;

fn is_area(value: &str) -> bool {
    let digits = |rest: &str, most: usize| {
        (1..=most).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_digit())
    };
    if value == "starter" {
        return true;
    }
    match value.split_at_checked(1) {
        Some(("t", rest)) => rest.len() == 1 && ("1"..="6").contains(&rest),
        Some(("z", rest)) => digits(rest, 3),
        Some(("m", rest)) => digits(rest, 4),
        _ => false,
    }
}

pub fn install(db: &Connection) -> Result<()> {
    Ok(db.execute_batch(include_str!("sql/soul.sql"))?)
}

fn buried(db: &Connection, session: &str) -> Result<BTreeSet<String>> {
    rows(
        db,
        "SELECT area FROM coop_soul_buried WHERE session = ?",
        [session],
    )?
    .iter()
    .map(|row| Ok(row.str("area")?.to_string()))
    .collect()
}

pub fn readiness(db: &Connection, session: &str) -> Result<Vec<String>> {
    rows(
        db,
        "SELECT player FROM coop_soul_ready WHERE session = ? ORDER BY player",
        [session],
    )?
    .iter()
    .map(|row| Ok(row.str("player")?.to_string()))
    .collect()
}

pub fn flags(db: &Connection, session: &str) -> Result<(bool, bool)> {
    Ok(row(
        db,
        "SELECT planned, started FROM coop_soul_runs WHERE session = ?",
        [session],
    )?
    .map_or((false, false), |row| {
        (row.get("planned").truthy(), row.get("started").truthy())
    }))
}

pub fn plan(db: &Connection, session: &str) -> Result<()> {
    exec(
        db,
        "INSERT INTO coop_soul_runs(session, planned) VALUES (?, 1)
         ON CONFLICT(session) DO UPDATE SET planned = 1",
        [session],
    )?;
    Ok(())
}

pub fn rules(db: &Connection, session: &str) -> Result<Dict> {
    let saved = match row(
        db,
        "SELECT rules FROM coop_soul_rules WHERE session = ?",
        [session],
    )? {
        Some(row) => loads(row.str("rules")?)?,
        None => Value::Dict(Dict::new()),
    };
    let saved = saved.as_dict().ok_or(Error::Crash("stored document"))?;
    Ok(RULES.iter().fold(Dict::new(), |found, key| {
        found.with(key, saved.get(key).is_true())
    }))
}

pub fn set_rules(db: &Connection, session: &str, value: &Value) -> Result<()> {
    let Some(value) = value.as_dict().filter(|value| {
        value
            .iter()
            .all(|(key, flag)| RULES.contains(&key) && matches!(flag, Value::Bool(_)))
    }) else {
        return refuse("invalid");
    };
    let merged = rules(db, session)?.merge(value.clone());
    exec(
        db,
        "INSERT INTO coop_soul_rules(session, rules) VALUES (?, ?)
         ON CONFLICT(session) DO UPDATE SET rules = excluded.rules",
        [session, &Value::Dict(merged).dumps()],
    )?;
    Ok(())
}

fn started(db: &Connection, session: &str, players: &[String]) -> Result<bool> {
    if flags(db, session)?.1 {
        return Ok(true);
    }
    let ready = readiness(db, session)?;
    if ready
        .iter()
        .filter(|player| players.contains(player))
        .count()
        < 2
    {
        return Ok(false);
    }
    exec(
        db,
        "INSERT INTO coop_soul_runs(session, started) VALUES (?, 1)
         ON CONFLICT(session) DO UPDATE SET started = 1",
        [session],
    )?;
    Ok(true)
}

fn names(text: &str) -> Result<Vec<String>> {
    match loads(text)? {
        Value::List(items) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or(Error::Crash("stored document"))
            })
            .collect(),
        _ => Err(Error::Crash("stored document")),
    }
}

fn dump_names(names: &[String]) -> String {
    Value::from(names.to_vec()).dumps()
}

fn rosters(db: &Connection, session: &str) -> Result<Rosters> {
    rows(
        db,
        "SELECT area, players FROM coop_soul_zones WHERE session = ?",
        [session],
    )?
    .iter()
    .map(|row| Ok((row.str("area")?.to_string(), names(row.str("players")?)?)))
    .collect()
}

fn union(first: &[String], second: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut all: BTreeSet<String> = first.iter().cloned().collect();
    all.extend(second);
    all.into_iter().collect()
}

fn freeze(db: &Connection, session: &str) -> Result<()> {
    let rosters = rosters(db, session)?;
    let ready = readiness(db, session)?;
    let mut areas: Vec<(String, Vec<String>)> = Vec::new();
    for row in rows(
        db,
        "SELECT area, player FROM coop_soul_encounters WHERE session = ?",
        [session],
    )? {
        let (area, player) = (row.str("area")?, row.str("player")?.to_string());
        if rosters.contains_key(area) {
            continue;
        }
        match areas.iter_mut().find(|(known, _)| known == area) {
            Some((_, players)) => players.push(player),
            None => areas.push((area.to_string(), vec![player])),
        }
    }
    for (area, known) in areas {
        exec(
            db,
            "INSERT INTO coop_soul_zones(session, area, players) VALUES (?, ?, ?)",
            [session, &area, &dump_names(&union(&ready, known))],
        )?;
    }
    Ok(())
}

pub fn state(db: &Connection, session: &str, players: &[String]) -> Result<Dict> {
    let ready = readiness(db, session)?;
    let rosters = rosters(db, session)?;
    let gone = buried(db, session)?;
    let mut groups: Vec<(String, Value, Dict)> = Vec::new();
    for row in rows(
        db,
        "SELECT player, area, label, species, status FROM coop_soul_encounters
         WHERE session = ? ORDER BY area, player",
        [session],
    )? {
        let (player, area) = (row.str("player")?, row.str("area")?);
        if !players.iter().any(|known| known == player) || gone.contains(area) {
            continue;
        }
        let entry = Dict::new()
            .with("species", row.get("species").clone())
            .with("status", row.get("status").clone());
        match groups.iter_mut().find(|(known, _, _)| known == area) {
            Some((_, _, found)) => found.set(player, entry),
            None => groups.push((
                area.to_string(),
                row.get("label").clone(),
                Dict::new().with(player, entry),
            )),
        }
    }
    let mut pairs = Vec::new();
    for (area, label, found) in groups {
        let roster: Vec<String> = rosters
            .get(&area)
            .unwrap_or(&ready)
            .iter()
            .filter(|player| players.contains(player))
            .cloned()
            .collect();
        let mut kept = Dict::new();
        let mut statuses = Vec::new();
        for (player, value) in found.iter() {
            if roster.iter().any(|known| known == player) {
                kept.set(player, value.clone());
                statuses.push(
                    value
                        .as_dict()
                        .and_then(|value| value.get("status").as_str())
                        .unwrap_or("")
                        .to_string(),
                );
            }
        }
        let alive = |player: &String| {
            kept.get(player)
                .as_dict()
                .is_some_and(|value| value.get("status").equals_str("alive"))
        };
        let status = if statuses.iter().any(|s| s == "miss" || s == "dead") {
            "lost"
        } else if roster.len() >= 2 && roster.iter().all(alive) {
            "linked"
        } else {
            "waiting"
        };
        pairs.push(
            Dict::new()
                .with("area", area)
                .with("label", label)
                .with("players", kept)
                .with("roster", roster)
                .with("status", status),
        );
    }
    let (planned, running) = flags(db, session)?;
    Ok(Dict::new()
        .with("ready", ready)
        .with("planned", planned)
        .with("started", running)
        .with("rules", rules(db, session)?)
        .with("pairs", pairs)
        .with("buried", gone.into_iter().collect::<Vec<_>>()))
}

fn report(
    db: &Connection,
    session: &str,
    me: &str,
    players: &[String],
    encounters: &Value,
) -> Result<()> {
    let Some(encounters) = encounters.as_list().filter(|items| items.len() <= 180) else {
        return refuse("invalid");
    };
    let mut ready = readiness(db, session)?;
    ready.retain(|player| players.contains(player));
    let mut rosters = rosters(db, session)?;
    let gone = buried(db, session)?;
    for entry in encounters {
        let Some(entry) = entry.as_dict() else {
            return refuse("invalid");
        };
        let label = entry.get("label");
        let length = match label {
            Value::Str(text) => text.chars().count(),
            Value::Odd(points) => points.len(),
            _ => 0,
        };
        let (Some(key), Some(species), Some(status)) = (
            entry.get("area").as_str().filter(|area| is_area(area)),
            entry.get("species").int_in(1, 809),
            entry
                .get("status")
                .as_str()
                .filter(|status| matches!(*status, "alive" | "dead" | "miss")),
        ) else {
            return refuse("invalid");
        };
        if !(1..=120).contains(&length) {
            return refuse("invalid");
        }
        if gone.contains(key) {
            continue;
        }
        if !rosters.contains_key(key) {
            let known = rows(
                db,
                "SELECT DISTINCT player FROM coop_soul_encounters WHERE session = ? AND area = ?",
                [session, key],
            )?
            .iter()
            .map(|row| Ok(row.str("player")?.to_string()))
            .collect::<Result<Vec<_>>>()?;
            let roster = union(&ready, known);
            exec(
                db,
                "INSERT INTO coop_soul_zones(session, area, players) VALUES (?, ?, ?)",
                [session, key, &dump_names(&roster)],
            )?;
            rosters.insert(key.to_string(), roster);
        }
        if !rosters
            .get(key)
            .is_some_and(|roster| roster.iter().any(|player| player == me))
        {
            continue;
        }
        exec(
            db,
            "INSERT INTO coop_soul_encounters(session, player, area, label, species, status)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(session, player, area) DO UPDATE SET status = excluded.status, species = excluded.species
             WHERE coop_soul_encounters.status = 'alive'
               AND excluded.status IN ('alive', 'dead')",
            params![session, me, key, bind(label)?, species, status],
        )?;
    }
    Ok(())
}

fn fix(db: &Connection, session: &str, me: &str, players: &[String], data: &Dict) -> Result<()> {
    let Some(key) = data.get("area").as_str().filter(|area| is_area(area)) else {
        return refuse("invalid");
    };
    if buried(db, session)?.contains(key) {
        return refuse("coop_soul_area");
    }
    let lost = || {
        exists(
            db,
            "SELECT 1 FROM coop_soul_encounters WHERE session = ? AND area = ? AND status IN ('dead', 'miss')",
            [session, key],
        )
    };
    if data.get("bury").is_true() {
        if !lost()? {
            return refuse("coop_soul_area");
        }
        exec(
            db,
            "INSERT INTO coop_soul_buried(session, area) VALUES (?, ?)",
            [session, key],
        )?;
        exec(
            db,
            "DELETE FROM coop_soul_encounters WHERE session = ? AND area = ?",
            [session, key],
        )?;
        return Ok(());
    }
    let clear = data.get("clear").is_true();
    if let Some(roster) = rosters(db, session)?.get(key) {
        if !roster.iter().any(|player| player == me) {
            let present = roster
                .iter()
                .filter(|player| players.contains(player))
                .count();
            if lost()? || clear || present >= MAX_PLAYERS {
                return refuse("coop_soul_area");
            }
            exec(
                db,
                "UPDATE coop_soul_zones SET players = ? WHERE session = ? AND area = ?",
                [&dump_names(&union(roster, [me.to_string()])), session, key],
            )?;
        }
    }
    if clear {
        exec(
            db,
            "DELETE FROM coop_soul_encounters WHERE session = ? AND player = ? AND area = ?",
            [session, me, key],
        )?;
        return Ok(());
    }
    let entry = ["area", "label", "species", "status"]
        .iter()
        .fold(Dict::new(), |entry, field| {
            entry.with(field, data.get(field).clone())
        });
    let encounters = Value::from(vec![entry.clone()]);
    report(db, session, me, players, &encounters)?;
    exec(
        db,
        "UPDATE coop_soul_encounters SET label = ?, species = ?, status = ? WHERE session = ? AND player = ? AND area = ?",
        params![
            bind(entry.get("label"))?,
            bind(entry.get("species"))?,
            bind(entry.get("status"))?,
            session,
            me,
            key
        ],
    )?;
    Ok(())
}

pub fn request(
    db: &Connection,
    session: &str,
    me: &str,
    players: &[String],
    action: &str,
    data: &Dict,
) -> Result<Dict> {
    if !(2..=MAX_PLAYERS).contains(&players.len()) || !players.iter().any(|player| player == me) {
        return refuse("coop_soul_duo");
    }
    freeze(db, session)?;
    match action {
        "coop_soul_join" => {
            exec(
                db,
                "INSERT OR IGNORE INTO coop_soul_ready(session, player) VALUES (?, ?)",
                [session, me],
            )?;
        }
        "coop_soul_leave" => {
            if started(db, session, players)? {
                return refuse("coop_soul_started");
            }
            exec(
                db,
                "DELETE FROM coop_soul_ready WHERE session = ? AND player = ?",
                [session, me],
            )?;
        }
        "coop_soul_sync" | "coop_soul_fix" => {
            if !readiness(db, session)?.iter().any(|player| player == me)
                || !started(db, session, players)?
            {
                return refuse("coop_soul_waiting");
            }
            if action == "coop_soul_fix" {
                fix(db, session, me, players, data)?;
            } else {
                report(db, session, me, players, data.get("encounters"))?;
            }
        }
        _ => {}
    }
    started(db, session, players)?;
    Ok(Dict::new().with("soul", state(db, session, players)?))
}

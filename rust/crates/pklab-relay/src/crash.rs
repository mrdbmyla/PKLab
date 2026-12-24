use rusqlite::{params, Connection};

use crate::clock;
use crate::db::{exec, rows};
use crate::error::{refuse, Error, Result};
use crate::text::{is_lower_hex, strip};
use crate::value::{loads, Dict, Value};
use pklab_wire::crash::{is_control, needs_redaction, signature};

const DAY: f64 = 86400.0;
const FIELDS: [&str; 6] = [
    "kind",
    "message",
    "stack",
    "version",
    "platform",
    "signature",
];

pub fn install(db: &Connection) -> Result<()> {
    Ok(db.execute_batch(include_str!("sql/crash.sql"))?)
}

fn expire(db: &Connection, now: f64) -> Result<()> {
    exec(
        db,
        "DELETE FROM crash_seen WHERE last_at <= ?",
        [now - 30.0 * DAY],
    )?;
    exec(
        db,
        "DELETE FROM crashes WHERE last_at <= ?",
        [now - 30.0 * DAY],
    )?;
    exec(
        db,
        "DELETE FROM crash_seen WHERE signature IS NULL AND last_at <= ?",
        [now - DAY],
    )?;
    Ok(())
}

pub fn purge(db: &Connection, now: f64) -> Result<()> {
    expire(db, now)?;
    exec(
        db,
        "UPDATE crash_seen SET recent = '[]' WHERE last_at <= ? AND recent != '[]'",
        [now - DAY],
    )?;
    Ok(())
}

fn valid_version(version: &str) -> bool {
    version.chars().count() <= 32
        && version.contains('.')
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

pub fn request(db: &Connection, player: &str, data: &Dict) -> Result<Dict> {
    let names = data.iter().filter(|(key, _)| *key != "action").count();
    let mut fields = [""; 6];
    for (field, name) in fields.iter_mut().zip(FIELDS) {
        match data.get(name).as_str() {
            Some(text) if names == FIELDS.len() => *field = text,
            _ => return refuse("invalid"),
        }
    }
    let [kind, message, stack, version, platform, key] = fields;
    if !matches!(kind, "js" | "python")
        || !matches!(platform, "windows" | "linux")
        || strip(message).is_empty()
        || message.chars().count() > 300
        || stack.chars().count() > 4000
        || message.chars().chain(stack.chars()).any(is_control)
        || message.contains(['\n', '\t'])
        || !valid_version(version)
        || !is_lower_hex(key, 64)
        || key != signature(kind, message, stack)
        || needs_redaction(message)
        || needs_redaction(stack)
    {
        return refuse("invalid");
    }
    let now = clock::time();
    let mut recent = Vec::new();
    let mut total = 0;
    for row in rows(
        db,
        "SELECT signature, recent FROM crash_seen WHERE player=? AND last_at>?",
        params![player, now - DAY],
    )? {
        let hits: Vec<Value> = match loads(row.str("recent")?)? {
            Value::List(times) => times
                .into_iter()
                .filter(|time| match time {
                    Value::Float(time) => *time > now - DAY,
                    Value::Int(time) => *time as f64 > now - DAY,
                    _ => false,
                })
                .collect(),
            _ => return Err(Error::Crash("stored document")),
        };
        total += hits.len();
        if row.get("signature").equals_str(key) {
            recent = hits;
        }
    }
    if total >= 20 {
        return refuse("slow_down");
    }
    expire(db, now)?;
    exec(
        db,
        "INSERT INTO crashes(signature, kind, message, stack, version, platform, count, first_at, last_at)
         VALUES(?,?,?,?,?,?,1,?,?)
         ON CONFLICT(signature) DO UPDATE SET count=count+1, last_at=excluded.last_at,
             version=excluded.version, platform=excluded.platform, message=excluded.message, stack=excluded.stack",
        params![key, kind, message, stack, version, platform, now, now],
    )?;
    recent.push(now.into());
    exec(
        db,
        "INSERT INTO crash_seen(signature, player, last_at, recent) VALUES(?,?,?,?)
         ON CONFLICT(signature, player) DO UPDATE SET last_at=excluded.last_at, recent=excluded.recent",
        params![key, player, now, Value::List(recent).dumps()],
    )?;
    exec(
        db,
        "DELETE FROM crashes WHERE rowid IN
         (SELECT rowid FROM crashes ORDER BY last_at DESC, rowid DESC LIMIT -1 OFFSET 5000)",
        [],
    )?;
    Ok(Dict::new())
}

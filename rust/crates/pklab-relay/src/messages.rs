use rusqlite::{params, Connection};

use crate::clock;
use crate::db::{count, exec, exists, has_column, row, rows};
use crate::error::{Error, Result};
use crate::value::{Dict, Value};

pub const AVATARS: [i64; 20] = [
    1, 4, 7, 25, 39, 52, 54, 94, 133, 143, 147, 152, 155, 158, 196, 197, 252, 282, 448, 778,
];

pub fn sorted<'a>(me: &'a str, peer: &'a str) -> (&'a str, &'a str) {
    if peer < me {
        (peer, me)
    } else {
        (me, peer)
    }
}

pub fn install(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("sql/messages.sql"))?;
    if !has_column(db, "direct_forget", "last_id")? {
        db.execute_batch("ALTER TABLE direct_forget ADD COLUMN last_id INTEGER")?;
    }
    db.execute_batch(include_str!("sql/messages_1.sql"))?;
    exec(
        db,
        "INSERT OR IGNORE INTO direct_message_sequence
         SELECT 1, max(
             (SELECT coalesce(max(id), 0) FROM direct_messages),
             (SELECT coalesce(max(last_id), 0) FROM direct_forget),
             (SELECT coalesce(max(last_id), 0) FROM direct_reads)
         )",
        [],
    )?;
    db.execute_batch(include_str!("sql/messages_2.sql"))?;
    Ok(())
}

pub fn avatar(db: &Connection, profile: &str) -> Result<Value> {
    Ok(row(
        db,
        "SELECT species FROM profile_avatars WHERE profile = ?",
        [profile],
    )?
    .map_or(Value::Null, |row| row.get("species").clone()))
}

pub fn set_avatar(db: &Connection, profile: &str, species: Option<i64>) -> Result<()> {
    match species {
        None => exec(
            db,
            "DELETE FROM profile_avatars WHERE profile = ?",
            [profile],
        )?,
        Some(species) => exec(
            db,
            "INSERT INTO profile_avatars VALUES (?, ?)
             ON CONFLICT(profile) DO UPDATE SET species = excluded.species",
            params![profile, species],
        )?,
    };
    Ok(())
}

pub fn is_friend(db: &Connection, me: &str, other: &str) -> Result<bool> {
    if me == other || is_blocked(db, me, other)? {
        return Ok(false);
    }
    exists(
        db,
        "SELECT 1 FROM friends WHERE accepted = 1
         AND ((sender = ? AND recipient = ?) OR (sender = ? AND recipient = ?))",
        [me, other, other, me],
    )
}

pub fn is_blocked(db: &Connection, me: &str, other: &str) -> Result<bool> {
    exists(
        db,
        "SELECT 1 FROM blocks WHERE (blocker = ? AND blocked = ?)
         OR (blocker = ? AND blocked = ?)",
        [me, other, other, me],
    )
}

pub fn send(
    db: &Connection,
    me: &str,
    peer: &str,
    body: &str,
    nonce: &str,
    now: i64,
) -> Result<bool> {
    let (first, second) = sorted(me, peer);
    if exists(
        db,
        "SELECT 1 FROM direct_messages WHERE peer_a = ? AND peer_b = ? AND sender = ? AND nonce = ?",
        [first, second, me, nonce],
    )? {
        return Ok(true);
    }
    let sent = count(
        db,
        "SELECT count(*) FROM direct_messages WHERE sender = ? AND at >= ?",
        params![me, now - 10],
    )?;
    if sent >= 8 {
        return Ok(false);
    }
    exec(
        db,
        "INSERT INTO direct_messages(peer_a, peer_b, sender, at, body, nonce) VALUES (?, ?, ?, ?, ?, ?)",
        params![first, second, me, now, body, nonce],
    )?;
    exec(
        db,
        "DELETE FROM direct_messages WHERE id IN (
            SELECT id FROM direct_messages WHERE peer_a = ? AND peer_b = ?
            ORDER BY id DESC LIMIT -1 OFFSET 250)",
        [first, second],
    )?;
    Ok(true)
}

pub fn thread(db: &Connection, me: &str, peer: &str) -> Result<Vec<Dict>> {
    let (first, second) = sorted(me, peer);
    let mut messages = rows(
        db,
        "SELECT m.id, m.at, m.body, m.sender, p.nickname, a.species AS avatar
         FROM direct_messages m JOIN profiles p ON p.id = m.sender
         LEFT JOIN profile_avatars a ON a.profile = p.id
         WHERE m.peer_a = ? AND m.peer_b = ? ORDER BY m.id DESC LIMIT 100",
        [first, second],
    )?;
    if let Some(latest) = messages.first() {
        exec(
            db,
            "INSERT INTO direct_reads VALUES (?, ?, ?)
             ON CONFLICT(profile, peer) DO UPDATE SET last_id = max(last_id, excluded.last_id)",
            params![me, peer, latest.int("id")?],
        )?;
    }
    messages.reverse();
    Ok(messages)
}

pub fn unread(db: &Connection, me: &str) -> Result<Dict> {
    let mut found = Dict::new();
    for row in rows(
        db,
        "SELECT d.peer, count(*) AS unread FROM (
             SELECT peer_b AS peer, id FROM direct_messages WHERE peer_a = ? AND sender <> ?
             UNION ALL
             SELECT peer_a AS peer, id FROM direct_messages WHERE peer_b = ? AND sender <> ?
         ) d LEFT JOIN direct_reads r ON r.profile = ? AND r.peer = d.peer
         WHERE d.id > coalesce(r.last_id, 0) GROUP BY d.peer",
        [me, me, me, me, me],
    )? {
        found.set(row.str("peer")?, row.get("unread").clone());
    }
    Ok(found)
}

pub fn forget(db: &Connection, me: &str, other: &str) -> Result<()> {
    let (first, second) = sorted(me, other);
    let last = count(
        db,
        "SELECT coalesce(max(id), 0) FROM direct_messages WHERE peer_a = ? AND peer_b = ?",
        [first, second],
    )?;
    exec(
        db,
        "INSERT INTO direct_forget(peer_a, peer_b, after, last_id) VALUES (?, ?, ?, ?)
         ON CONFLICT(peer_a, peer_b) DO UPDATE SET after = excluded.after, last_id = excluded.last_id",
        params![first, second, clock::time() as i64 + 86400, last],
    )?;
    exec(
        db,
        "DELETE FROM direct_reads WHERE (profile = ? AND peer = ?) OR (profile = ? AND peer = ?)",
        [me, other, other, me],
    )?;
    Ok(())
}

pub fn purge_forgotten(db: &Connection, now: f64) -> Result<()> {
    for pair in rows(
        db,
        "SELECT peer_a, peer_b, after, last_id FROM direct_forget WHERE after <= ?",
        [now],
    )? {
        let (first, second) = (pair.str("peer_a")?, pair.str("peer_b")?);
        match pair.get("last_id").as_int() {
            None => exec(
                db,
                "DELETE FROM direct_messages WHERE peer_a = ? AND peer_b = ? AND at <= ?",
                params![first, second, pair.int("after")? - 86400],
            )?,
            Some(last) => exec(
                db,
                "DELETE FROM direct_messages WHERE peer_a = ? AND peer_b = ? AND id <= ?",
                params![first, second, last],
            )?,
        };
    }
    exec(db, "DELETE FROM direct_forget WHERE after <= ?", [now])?;
    Ok(())
}

pub fn has_thread(db: &Connection, me: &str, other: &str) -> Result<bool> {
    let (first, second) = sorted(me, other);
    exists(
        db,
        "SELECT 1 FROM direct_messages WHERE peer_a = ? AND peer_b = ? LIMIT 1",
        [first, second],
    )
}

pub fn recent_from(db: &Connection, me: &str, other: &str, limit: i64) -> Result<Vec<Value>> {
    let (first, second) = sorted(me, other);
    rows(
        db,
        "SELECT body FROM direct_messages WHERE peer_a = ? AND peer_b = ? AND sender = ?
         ORDER BY id DESC LIMIT ?",
        params![first, second, other, limit],
    )?
    .iter()
    .map(|row| Ok::<_, Error>(row.get("body").clone()))
    .collect()
}

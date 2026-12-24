use rusqlite::{params, params_from_iter, Connection};

use crate::clock;
use crate::db::{exec, row, rows};
use crate::error::{Error, Result};
use crate::text::{is_lower_hex, token_code};
use crate::value::{loads, Dict, Value};

const COUNTERS: [&str; 5] = ["captures", "shinies", "trainers", "areas", "play"];
const NUZLOCKE: [&str; 4] = ["alive", "dead", "miss", "pending"];
const METRICS: [&str; 3] = ["captures", "shinies", "trainers"];
pub const GAMES: [&str; 25] = [
    "CRYSTAL",
    "EMERALD",
    "FIRERED",
    "GOLD",
    "LEAFGREEN",
    "POKEMON AS",
    "POKEMON B",
    "POKEMON B2",
    "POKEMON D",
    "POKEMON HG",
    "POKEMON M",
    "POKEMON OR",
    "POKEMON P",
    "POKEMON PL",
    "POKEMON S",
    "POKEMON SS",
    "POKEMON UM",
    "POKEMON US",
    "POKEMON W",
    "POKEMON W2",
    "POKEMON X",
    "POKEMON Y",
    "RUBY",
    "SAPPHIRE",
    "SILVER",
];

pub fn install(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("sql/progress.sql"))?;
    let marks = vec!["?"; GAMES.len()].join(",");
    exec(
        db,
        &format!("DELETE FROM progress WHERE game NOT IN ({marks})"),
        params_from_iter(GAMES),
    )?;
    Ok(())
}

pub fn valid_game(game: &str) -> bool {
    GAMES.contains(&game)
}

fn counter(value: &Value) -> i64 {
    value.int_in(0, 100_000_000).unwrap_or(0)
}

fn snapshot(data: &Dict) -> Dict {
    let mut progress = Dict::new();
    for key in COUNTERS {
        progress.set(key, counter(data.get(key)));
    }
    progress.set("badges", data.get("badges").int_in(0, 16));
    progress.set(
        "nuzlocke",
        data.get("nuzlocke").as_dict().map(|nuz| {
            NUZLOCKE.iter().fold(Dict::new(), |found, key| {
                found.with(key, counter(nuz.get(key)))
            })
        }),
    );
    progress
}

pub fn record(db: &Connection, me: &str, game: Option<&str>, data: &Value, now: i64) -> Result<()> {
    let Some(data) = data.as_dict() else {
        return Ok(());
    };
    let friends = data.get("friends").is_true();
    let community = data.get("community").is_true();
    if !(friends || community) {
        exec(
            db,
            "DELETE FROM progress_preferences WHERE profile = ?",
            [me],
        )?;
        exec(db, "DELETE FROM progress WHERE profile = ?", [me])?;
        return Ok(());
    }
    exec(
        db,
        "INSERT INTO progress_preferences VALUES (?, ?, ?)
         ON CONFLICT(profile) DO UPDATE SET friends = excluded.friends, community = excluded.community",
        params![me, friends, community],
    )?;
    let (Some(game), Some(run), Some(raw)) = (
        game.filter(|game| valid_game(game)),
        data.get("run").as_str().filter(|run| is_lower_hex(run, 32)),
        data.get("snapshot").as_dict(),
    ) else {
        return Ok(());
    };
    let mut info = snapshot(raw);
    if !friends {
        info = METRICS.iter().fold(Dict::new(), |kept, metric| {
            kept.with(metric, info.get(metric).clone())
        });
    }
    exec(
        db,
        "INSERT INTO progress VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(profile, game) DO UPDATE SET run = excluded.run,
             snapshot = excluded.snapshot, stamp = excluded.stamp",
        params![
            me,
            game,
            run,
            Value::Dict(info.clone()).dumps_compact(),
            now
        ],
    )?;
    if !friends {
        return Ok(());
    }
    for row in rows(
        db,
        "SELECT c.id, c.metric, c.goal, e.baseline, e.score
         FROM challenges c JOIN challenge_entries e ON e.challenge = c.id
         JOIN members m ON m.room = c.room AND m.profile = e.profile
         WHERE e.profile = ? AND e.run = ? AND c.game = ? AND c.closed IS NULL AND e.finished IS NULL",
        [me, run, game],
    )? {
        let (goal, previous) = (row.int("goal")?, row.int("score")?);
        let gained = info.int(row.str("metric")?)? - row.int("baseline")?;
        let score = previous.max(goal.min(gained));
        if score == previous {
            continue;
        }
        let finished = (score >= goal).then_some(now);
        exec(
            db,
            "UPDATE challenge_entries SET score = ?, finished = ? WHERE challenge = ? AND profile = ?",
            params![score, finished, row.str("id")?, me],
        )?;
        if finished.is_some() {
            exec(
                db,
                "INSERT OR IGNORE INTO challenge_trophies VALUES (?, ?)",
                [me, "challenge"],
            )?;
        }
    }
    Ok(())
}

fn stored(row: &Dict, column: &str) -> Result<Dict> {
    match loads(row.str(column)?)? {
        Value::Dict(dict) => Ok(dict),
        _ => Err(Error::Crash("stored document")),
    }
}

pub fn shared(db: &Connection, friend: &str) -> Result<Value> {
    let found = row(
        db,
        "SELECT s.game, s.snapshot FROM progress s JOIN progress_preferences p ON p.profile = s.profile
         WHERE s.profile = ? AND p.friends = 1 ORDER BY s.stamp DESC, s.game LIMIT 1",
        [friend],
    )?;
    Ok(match found {
        Some(row) => Dict::new()
            .with("game", row.get("game").clone())
            .merge(stored(&row, "snapshot")?)
            .into(),
        None => Value::Null,
    })
}

pub fn ranking(db: &Connection, game: &Value, metric: &Value) -> Result<Vec<Dict>> {
    let (Some(game), Some(metric)) = (
        game.as_str().filter(|game| valid_game(game)),
        metric.as_str().filter(|metric| METRICS.contains(metric)),
    ) else {
        return Ok(Vec::new());
    };
    rows(
        db,
        "SELECT p.nickname, CAST(json_extract(s.snapshot, ?) AS INTEGER) AS score
         FROM progress s JOIN progress_preferences pref ON pref.profile = s.profile
         JOIN profiles p ON p.id = s.profile
         WHERE s.game = ? AND pref.community = 1 AND score > 0
         ORDER BY score DESC, p.nickname COLLATE NOCASE, p.id LIMIT 20",
        [&format!("$.{metric}"), game],
    )
}

pub fn active(db: &Connection, room: &str) -> Result<Value> {
    let Some(challenge) = row(
        db,
        "SELECT id, game, metric, goal, started, closed FROM challenges
         WHERE room = ? ORDER BY started DESC, rowid DESC LIMIT 1",
        [room],
    )?
    else {
        return Ok(Value::Null);
    };
    let entries = rows(
        db,
        "SELECT e.profile AS id, p.nickname, e.score, e.finished FROM challenge_entries e
         JOIN profiles p ON p.id = e.profile JOIN members m ON m.profile = e.profile AND m.room = ?
         WHERE e.challenge = ? ORDER BY e.finished IS NULL, e.finished, e.score DESC, p.nickname COLLATE NOCASE, p.id",
        [room, challenge.str("id")?],
    )?;
    Ok(challenge.with("entries", entries).into())
}

pub fn challenge_action(
    db: &Connection,
    me: &str,
    room: &Dict,
    action: &str,
    data: &Dict,
) -> Result<Option<&'static str>> {
    let now = clock::time() as i64;
    let room_id = room.str("id")?;
    let existing = row(
        db,
        "SELECT id, game, metric FROM challenges WHERE room = ? AND closed IS NULL",
        [room_id],
    )?;
    if matches!(action, "create_challenge" | "close_challenge") && !room.get("owner").equals_str(me)
    {
        return Ok(Some("forbidden"));
    }
    if action == "create_challenge" {
        if existing.is_some() {
            return Ok(Some("challenge_active"));
        }
        let (Some(game), Some(metric), Some(goal)) = (
            data.get("game").as_str().filter(|game| valid_game(game)),
            data.get("metric")
                .as_str()
                .filter(|metric| METRICS.contains(metric)),
            data.get("goal").int_in(1, 100),
        ) else {
            return Ok(Some("invalid"));
        };
        exec(
            db,
            "INSERT INTO challenges(id, room, game, metric, goal, started) VALUES (?, ?, ?, ?, ?, ?)",
            params![token_code()?, room_id, game, metric, goal, now],
        )?;
        exec(
            db,
            "DELETE FROM challenges WHERE room = ? AND closed IS NOT NULL AND id IN (
                SELECT id FROM challenges WHERE room = ? ORDER BY started DESC, rowid DESC LIMIT -1 OFFSET 20)",
            [room_id, room_id],
        )?;
        return Ok(None);
    }
    let Some(existing) = existing.filter(|found| found.get("id").same(data.get("challenge")))
    else {
        return Ok(Some("challenge_missing"));
    };
    let challenge = existing.str("id")?;
    if action == "close_challenge" {
        exec(
            db,
            "UPDATE challenges SET closed = ? WHERE id = ?",
            params![now, challenge],
        )?;
        return Ok(None);
    }
    let Some(player) = row(
        db,
        "SELECT s.run, s.snapshot FROM progress s JOIN progress_preferences p ON p.profile = s.profile
         JOIN profiles a ON a.id = s.profile AND a.game = s.game
         WHERE s.profile = ? AND s.game = ? AND p.friends = 1 AND s.stamp >= ?",
        params![me, existing.str("game")?, now - 20],
    )?
    else {
        return Ok(Some("challenge_progress_required"));
    };
    let baseline = stored(&player, "snapshot")?.int(existing.str("metric")?)?;
    exec(
        db,
        "INSERT OR IGNORE INTO challenge_entries(challenge, profile, run, baseline)
         VALUES (?, ?, ?, ?)",
        params![challenge, me, player.str("run")?, baseline],
    )?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_removes_fake_rows_but_keeps_real_progress() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("PRAGMA foreign_keys = OFF; CREATE TABLE profiles(id TEXT PRIMARY KEY); CREATE TABLE rooms(id TEXT PRIMARY KEY);")?;
        install(&db)?;
        for game in ["FAKE GAME", "POKEMON B2"] {
            exec(
                &db,
                "INSERT INTO progress VALUES(?,?,?,?,?)",
                params!["me", game, "a".repeat(32), "{\"captures\": 3}", 1],
            )?;
        }
        install(&db)?;
        let games = || -> Result<Vec<String>> {
            rows(&db, "SELECT game FROM progress", [])?
                .iter()
                .map(|row| row.str("game").map(str::to_string))
                .collect()
        };
        assert_eq!(games()?, ["POKEMON B2"]);
        let data = Dict::new()
            .with("friends", true)
            .with("run", "a".repeat(32))
            .with("snapshot", Dict::new());
        record(&db, "me", Some("FAKE GAME"), &data.into(), 2)?;
        assert_eq!(games()?, ["POKEMON B2"]);
        Ok(())
    }
}

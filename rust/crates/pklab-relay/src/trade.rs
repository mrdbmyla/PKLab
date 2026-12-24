use rusqlite::{params, Connection};

use crate::clock;
use crate::db::{count, exec, has_column, row};
use crate::error::{refuse, Error, Result};
use crate::messages::sorted;
use crate::text::{b64decode, is_lower_hex, token_link};
use crate::value::{loads, Dict, Value};

const MAX_MONEY: i64 = 9_999_999;
const MON_SIZES: [usize; 4] = [73, 80, 136, 232];
pub const ACTIONS: [&str; 6] = [
    "coop_trade_begin",
    "coop_trade_state",
    "coop_trade_offer",
    "coop_trade_prepare",
    "coop_trade_cancel",
    "coop_trade_done",
];

pub fn install(db: &Connection) -> Result<()> {
    db.execute_batch(include_str!("sql/trade.sql"))?;
    if !has_column(db, "coop_trades", "inviter")? {
        db.execute_batch("ALTER TABLE coop_trades ADD COLUMN inviter TEXT")?;
    }
    if !has_column(db, "coop_trades", "created")? {
        db.execute_batch("ALTER TABLE coop_trades ADD COLUMN created REAL NOT NULL DEFAULT 0")?;
    }
    Ok(db.execute_batch(include_str!("sql/trade_1.sql"))?)
}

fn offer(value: &Value) -> Result<Dict> {
    let Some(value) = value.as_dict() else {
        return refuse("invalid");
    };
    match value.get("kind").as_str() {
        Some("pokemon") => {
            let sized = |raw: &&str| {
                raw.chars().count() <= 312
                    && b64decode(raw.as_bytes()).is_ok_and(|mon| MON_SIZES.contains(&mon.len()))
            };
            if let Some(raw) = value.get("raw").as_str().filter(sized) {
                return Ok(Dict::new().with("kind", "pokemon").with("raw", raw));
            }
        }
        Some("money") => {
            if let Some(count) = value.get("count").int_in(1, MAX_MONEY) {
                return Ok(Dict::new().with("kind", "money").with("count", count));
            }
        }
        Some("item") => {
            if let (Some(item), Some(count)) = (
                value.get("item").int_in(1, 1000),
                value.get("count").int_in(1, 99),
            ) {
                return Ok(Dict::new()
                    .with("kind", "item")
                    .with("item", item)
                    .with("count", count));
            }
        }
        _ => {}
    }
    refuse("invalid")
}

fn list(row: &Dict, column: &str) -> Result<Vec<Value>> {
    match loads(row.str(column)?)? {
        Value::List(items) => Ok(items),
        _ => Err(Error::Crash("stored document")),
    }
}

pub fn request(
    db: &Connection,
    session: &str,
    me: &str,
    peer: &str,
    action: &str,
    data: &Dict,
    can_trade: bool,
) -> Result<Dict> {
    let (first, second) = sorted(me, peer);
    let trade = match data.get("trade") {
        _ if action == "coop_trade_begin" => None,
        Value::Null => None,
        value => match value.as_str().filter(|trade| is_lower_hex(trade, 32)) {
            Some(trade) => Some(trade),
            None => return refuse("invalid"),
        },
    };
    let found = row(
        db,
        "SELECT * FROM coop_trades WHERE session = ? AND first = ? AND second = ? AND (? IS NULL OR id = ?)
         ORDER BY ordinal DESC LIMIT 1",
        params![session, first, second, trade, trade],
    )?;
    if action == "coop_trade_begin" {
        if !can_trade {
            return refuse("coop_trade_unavailable");
        }
        let over = match &found {
            None => true,
            Some(row) => matches!(row.str("phase")?, "done" | "cancelled"),
        };
        if over {
            let now = clock::time();
            let recent = count(
                db,
                "SELECT COUNT(*) FROM coop_trades WHERE first = ? AND second = ? AND created >= ?",
                params![first, second, now - 3600.0],
            )?;
            if recent >= 30 {
                return refuse("slow_down");
            }
            exec(
                db,
                "INSERT INTO coop_trades(id, session, first, second, inviter, created) VALUES (?, ?, ?, ?, ?, ?)",
                params![token_link()?, session, first, second, me, now],
            )?;
        }
        return request(db, session, me, peer, "coop_trade_state", data, can_trade);
    }
    let Some(row) = found else {
        if action == "coop_trade_state" {
            return Ok(Dict::new().with("trade", Value::Null));
        }
        return refuse("coop_trade_unavailable");
    };
    let id = row.str("id")?;
    let mut phase = row.str("phase")?;
    let mut revision = row.int("revision")?;
    let Value::Dict(mut offers) = loads(row.str("offers")?)? else {
        return Err(Error::Crash("stored document"));
    };
    let mut ready = list(&row, "ready")?;
    let mut done = list(&row, "done")?;
    if action == "coop_trade_state" {
        if !can_trade && phase == "open" {
            phase = "cancelled";
            exec(
                db,
                "UPDATE coop_trades SET phase = ? WHERE id = ?",
                [phase, id],
            )?;
        }
        return Ok(Dict::new().with(
            "trade",
            Dict::new()
                .with("id", id)
                .with("phase", phase)
                .with("revision", revision)
                .with("me", me)
                .with("offers", offers)
                .with("ready", ready)
                .with("done", done)
                .with("inviter", row.get("inviter").clone()),
        ));
    }
    if !data.get("trade").equals_str(id) || data.get("revision").as_int() != Some(revision) {
        return refuse("coop_trade_changed");
    }
    let sign = |names: &mut Vec<Value>| {
        if !names.iter().any(|name| name.equals_str(me)) {
            names.push(me.into());
        }
    };
    if action == "coop_trade_done" && matches!(phase, "committed" | "done") {
        sign(&mut done);
        phase = if done.len() == 2 { "done" } else { "committed" };
    } else if action == "coop_trade_cancel" && matches!(phase, "open" | "cancelled") {
        phase = "cancelled";
    } else if !can_trade {
        return refuse("coop_trade_unavailable");
    } else if action == "coop_trade_offer" && phase == "open" && ready.is_empty() {
        let value = Value::Dict(offer(data.get("offer"))?);
        if !offers.get(me).same(&value) {
            offers.set(me, value);
            revision += 1;
        }
    } else if action == "coop_trade_prepare" && matches!(phase, "open" | "committed") {
        if offers.is_empty() {
            return refuse("coop_trade_empty");
        }
        sign(&mut ready);
        if ready.len() == 2 {
            phase = "committed";
        }
    } else {
        return refuse("coop_trade_changed");
    }
    exec(
        db,
        "UPDATE coop_trades SET phase=?, revision=?, offers=?, ready=?, done=? WHERE id=?",
        params![
            phase,
            revision,
            Value::Dict(offers).dumps(),
            Value::List(ready).dumps(),
            Value::List(done).dumps(),
            id
        ],
    )?;
    request(db, session, me, peer, "coop_trade_state", data, can_trade)
}

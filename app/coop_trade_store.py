import base64
import binascii
import json
import re
import secrets
import time


MAX_MONEY = 9_999_999


ACTIONS = frozenset({"coop_trade_begin", "coop_trade_state", "coop_trade_offer", "coop_trade_prepare",
                     "coop_trade_cancel", "coop_trade_done"})


def install(db):
    db.execute("""
        CREATE TABLE IF NOT EXISTS coop_trades (
            ordinal INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE,
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            first TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            second TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            inviter TEXT, phase TEXT NOT NULL DEFAULT 'open', revision INTEGER NOT NULL DEFAULT 0,
            offers TEXT NOT NULL DEFAULT '{}', ready TEXT NOT NULL DEFAULT '[]', done TEXT NOT NULL DEFAULT '[]',
            created REAL NOT NULL DEFAULT 0
        )
    """)
    if "inviter" not in {row[1] for row in db.execute("PRAGMA table_info(coop_trades)")}:
        db.execute("ALTER TABLE coop_trades ADD COLUMN inviter TEXT")
    if "created" not in {row[1] for row in db.execute("PRAGMA table_info(coop_trades)")}:
        db.execute("ALTER TABLE coop_trades ADD COLUMN created REAL NOT NULL DEFAULT 0")
    db.execute("CREATE INDEX IF NOT EXISTS coop_trades_pair ON coop_trades(session, first, second, ordinal)")


MON_SIZES = frozenset({73, 80, 136, 232})


def _offer(value, error):
    if not isinstance(value, dict):
        raise error("invalid")
    if value.get("kind") == "pokemon":
        raw = value.get("raw")
        if not isinstance(raw, str) or len(raw) > 312:
            raise error("invalid")
        try:
            if len(base64.b64decode(raw, validate=True)) not in MON_SIZES:
                raise error("invalid")
        except binascii.Error as exc:
            raise error("invalid") from exc
        return {"kind": "pokemon", "raw": raw}
    if value.get("kind") == "money":
        count = value.get("count")
        if type(count) is int and 1 <= count <= MAX_MONEY:
            return {"kind": "money", "count": count}
    if value.get("kind") == "item":
        item, count = value.get("item"), value.get("count")
        if type(item) is int and type(count) is int and 1 <= item <= 1000 and 1 <= count <= 99:
            return {"kind": "item", "item": item, "count": count}
    raise error("invalid")


def request(db, session, me, peer, action, data, error, *, can_trade):
    first, second = sorted((me, peer))
    params = session, first, second
    trade = data.get("trade") if action != "coop_trade_begin" else None
    if trade is not None and (not isinstance(trade, str) or re.fullmatch(r"[a-f0-9]{32}", trade) is None):
        raise error("invalid")
    row = db.execute("""
        SELECT * FROM coop_trades WHERE session = ? AND first = ? AND second = ? AND (? IS NULL OR id = ?)
        ORDER BY ordinal DESC LIMIT 1
    """, (*params, trade, trade)).fetchone()
    if action == "coop_trade_begin":
        if not can_trade:
            raise error("coop_trade_unavailable")
        if row is None or row["phase"] in ("done", "cancelled"):
            now = time.time()
            count = db.execute("SELECT COUNT(*) FROM coop_trades WHERE first = ? AND second = ? AND created >= ?",
                               (first, second, now - 3600)).fetchone()[0]
            if count >= 30:
                raise error("slow_down")
            db.execute("INSERT INTO coop_trades(id, session, first, second, inviter, created) VALUES (?, ?, ?, ?, ?, ?)",
                       (secrets.token_hex(16), *params, me, now))
        return request(db, session, me, peer, "coop_trade_state", data, error, can_trade=can_trade)
    if row is None:
        if action == "coop_trade_state":
            return {"trade": None}
        raise error("coop_trade_unavailable")

    trade_id, phase, revision = row["id"], row["phase"], row["revision"]
    offers, ready, done = (json.loads(row[name]) for name in ("offers", "ready", "done"))
    if action == "coop_trade_state":
        if not can_trade and phase == "open":
            phase = "cancelled"
            db.execute("UPDATE coop_trades SET phase = ? WHERE id = ?", (phase, trade_id))
        return {"trade": {"id": trade_id, "phase": phase, "revision": revision, "me": me, "offers": offers,
                          "ready": ready, "done": done, "inviter": row["inviter"]}}
    if data.get("trade") != trade_id or type(data.get("revision")) is not int or data["revision"] != revision:
        raise error("coop_trade_changed")

    if action == "coop_trade_done" and phase in ("committed", "done"):
        if me not in done:
            done.append(me)
        phase = "done" if len(done) == 2 else "committed"
    elif action == "coop_trade_cancel" and phase in ("open", "cancelled"):
        phase = "cancelled"
    elif not can_trade:
        raise error("coop_trade_unavailable")
    elif action == "coop_trade_offer" and phase == "open" and not ready:
        value = _offer(data.get("offer"), error)
        if offers.get(me) != value:
            offers[me] = value
            revision += 1
    elif action == "coop_trade_prepare" and phase in ("open", "committed"):
        if not offers:
            raise error("coop_trade_empty")
        if me not in ready:
            ready.append(me)
        if len(ready) == 2:
            phase = "committed"
    else:
        raise error("coop_trade_changed")
    db.execute("UPDATE coop_trades SET phase=?, revision=?, offers=?, ready=?, done=? WHERE id=?",
               (phase, revision, json.dumps(offers), json.dumps(ready), json.dumps(done), trade_id))
    return request(db, session, me, peer, "coop_trade_state", data, error, can_trade=can_trade)

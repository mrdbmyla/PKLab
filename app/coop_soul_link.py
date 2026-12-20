import json
import re


ACTIONS = frozenset({"coop_soul_state", "coop_soul_join", "coop_soul_leave", "coop_soul_sync", "coop_soul_plan", "coop_soul_fix", "coop_soul_rules"})
RULES = ("types", "dupes", "legend")
MAX_PLAYERS = 4
AREA = re.compile(r"starter|t[1-6]|z[0-9]{1,3}|m[0-9]{1,4}")


def install(db):
    db.executescript("""
        CREATE TABLE IF NOT EXISTS coop_soul_ready (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            PRIMARY KEY(session, player)
        );
        CREATE TABLE IF NOT EXISTS coop_soul_encounters (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            area TEXT NOT NULL, label TEXT NOT NULL, species INTEGER NOT NULL, status TEXT NOT NULL,
            PRIMARY KEY(session, player, area)
        );
        CREATE TABLE IF NOT EXISTS coop_soul_runs (
            session TEXT PRIMARY KEY REFERENCES coop_sessions(id) ON DELETE CASCADE,
            planned INTEGER NOT NULL DEFAULT 0, started INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS coop_soul_zones (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            area TEXT NOT NULL, players TEXT NOT NULL,
            PRIMARY KEY(session, area)
        );
        CREATE TABLE IF NOT EXISTS coop_soul_rules (
            session TEXT PRIMARY KEY REFERENCES coop_sessions(id) ON DELETE CASCADE,
            rules TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS coop_soul_party (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            species TEXT NOT NULL,
            PRIMARY KEY(session, player)
        );
    """)
    if "edit" not in {row[1] for row in db.execute("PRAGMA table_info(coop_soul_encounters)")}:
        db.execute("ALTER TABLE coop_soul_encounters ADD COLUMN edit INTEGER NOT NULL DEFAULT 0")


def readiness(db, session):
    return [row["player"] for row in db.execute(
        "SELECT player FROM coop_soul_ready WHERE session = ? ORDER BY player", (session,))]


def flags(db, session):
    row = db.execute("SELECT planned, started FROM coop_soul_runs WHERE session = ?", (session,)).fetchone()
    return (bool(row["planned"]), bool(row["started"])) if row else (False, False)


def plan(db, session):
    db.execute("""
        INSERT INTO coop_soul_runs(session, planned) VALUES (?, 1)
        ON CONFLICT(session) DO UPDATE SET planned = 1
    """, (session,))


def rules(db, session):
    row = db.execute("SELECT rules FROM coop_soul_rules WHERE session = ?", (session,)).fetchone()
    saved = json.loads(row["rules"]) if row else {}
    return {key: saved.get(key) is True for key in RULES}


def set_rules(db, session, value, error):
    if not isinstance(value, dict) or not set(value) <= set(RULES) or not all(type(flag) is bool for flag in value.values()):
        raise error("invalid")
    merged = {**rules(db, session), **value}
    db.execute("""
        INSERT INTO coop_soul_rules(session, rules) VALUES (?, ?)
        ON CONFLICT(session) DO UPDATE SET rules = excluded.rules
    """, (session, json.dumps(merged)))


def started(db, session, players):
    if flags(db, session)[1]:
        return True
    ready = set(readiness(db, session))
    if len(ready & set(players)) >= 2:
        db.execute("""
            INSERT INTO coop_soul_runs(session, started) VALUES (?, 1)
            ON CONFLICT(session) DO UPDATE SET started = 1
        """, (session,))
        return True
    return False


def _rosters(db, session):
    return {row["area"]: json.loads(row["players"]) for row in db.execute(
        "SELECT area, players FROM coop_soul_zones WHERE session = ?", (session,))}


def _freeze(db, session):
    rosters = _rosters(db, session)
    ready = readiness(db, session)
    areas = {}
    for row in db.execute("SELECT area, player FROM coop_soul_encounters WHERE session = ?", (session,)):
        if row["area"] not in rosters:
            areas.setdefault(row["area"], set()).add(row["player"])
    for area, known in areas.items():
        db.execute("INSERT INTO coop_soul_zones(session, area, players) VALUES (?, ?, ?)",
                   (session, area, json.dumps(sorted(known | set(ready)))))


def state(db, session, players):
    ready = readiness(db, session)
    rosters = _rosters(db, session)
    pairs = {}
    for row in db.execute("""
        SELECT player, area, label, species, status, edit FROM coop_soul_encounters
        WHERE session = ? ORDER BY area, player
    """, (session,)):
        if row["player"] not in players:
            continue
        pair = pairs.setdefault(row["area"], {"area": row["area"], "label": row["label"], "players": {}})
        pair["players"][row["player"]] = {"species": row["species"], "status": row["status"],
                                          **({"edit": row["edit"]} if row["edit"] else {})}
    for pair in pairs.values():
        roster = [player for player in rosters.get(pair["area"], ready) if player in players]
        pair["roster"] = roster
        pair["players"] = {player: value for player, value in pair["players"].items() if player in roster}
        statuses = [value["status"] for value in pair["players"].values()]
        pair["status"] = ("lost" if any(status in ("miss", "dead") for status in statuses)
                          else "linked" if len(roster) >= 2 and all(
                              pair["players"].get(player, {}).get("status") == "alive" for player in roster)
                          else "waiting")
    planned, running = flags(db, session)
    parties = {row["player"]: json.loads(row["species"]) for row in db.execute(
        "SELECT player, species FROM coop_soul_party WHERE session = ? ORDER BY player", (session,))
        if row["player"] in players and row["player"] in ready}
    return {"ready": ready, "planned": planned, "started": running, "rules": rules(db, session),
            "pairs": list(pairs.values()), "parties": parties}


def report(db, session, me, players, encounters, error):
    if not isinstance(encounters, list) or len(encounters) > 180:
        raise error("invalid")
    ready = [player for player in readiness(db, session) if player in players]
    rosters = _rosters(db, session)
    for entry in encounters:
        if not isinstance(entry, dict):
            raise error("invalid")
        key, label, species, status = (entry.get(field) for field in ("area", "label", "species", "status"))
        if (not isinstance(key, str) or AREA.fullmatch(key) is None
                or not isinstance(label, str) or not 1 <= len(label) <= 120
                or type(species) is not int or not 1 <= species <= 809
                or status not in ("alive", "dead", "miss")):
            raise error("invalid")
        if key not in rosters:
            known = db.execute("SELECT DISTINCT player FROM coop_soul_encounters WHERE session = ? AND area = ?",
                               (session, key)).fetchall()
            roster = sorted(set(ready) | {row["player"] for row in known}) if known else sorted(ready)
            db.execute("INSERT INTO coop_soul_zones(session, area, players) VALUES (?, ?, ?)",
                       (session, key, json.dumps(roster)))
            rosters[key] = roster
        if me not in rosters[key]:
            continue
        seen = entry.get("edit", 0)
        if type(seen) is not int or seen < 0:
            raise error("invalid")
        db.execute("""
            INSERT INTO coop_soul_encounters(session, player, area, label, species, status)
            VALUES (?, ?, ?, ?, ?, ?)
            ON CONFLICT(session, player, area) DO UPDATE SET status = excluded.status, species = excluded.species
            WHERE coop_soul_encounters.status = 'alive'
              AND (excluded.status = 'dead' OR (excluded.status = 'alive' AND coop_soul_encounters.edit <= ?))
        """, (session, me, key, label, species, status, seen))


def fix(db, session, me, players, data, error):
    key = data.get("area")
    if not isinstance(key, str) or AREA.fullmatch(key) is None:
        raise error("invalid")
    target = data.get("player", me)
    if not isinstance(target, str) or target not in players or target not in readiness(db, session):
        raise error("invalid")
    if target != me and data.get("clear") is True:
        raise error("coop_soul_area")
    roster = _rosters(db, session).get(key)
    if roster is not None and target not in roster:
        lost = db.execute("SELECT 1 FROM coop_soul_encounters WHERE session = ? AND area = ? AND status IN ('dead', 'miss')",
                          (session, key)).fetchone()
        if data.get("clear") is True or lost or len([p for p in roster if p in players]) >= MAX_PLAYERS:
            raise error("coop_soul_area")
        db.execute("UPDATE coop_soul_zones SET players = ? WHERE session = ? AND area = ?",
                   (json.dumps(sorted(set(roster) | {target})), session, key))
    if data.get("clear") is True:
        db.execute("DELETE FROM coop_soul_encounters WHERE session = ? AND player = ? AND area = ?", (session, me, key))
        return
    entry = {field: data.get(field) for field in ("area", "label", "species", "status")}
    report(db, session, target, players, [entry], error)
    db.execute("UPDATE coop_soul_encounters SET label = ?, species = ?, status = ?, edit = edit + ? "
               "WHERE session = ? AND player = ? AND area = ?",
               (entry["label"], entry["species"], entry["status"], int(target != me), session, target, key))


def set_party(db, session, me, party, error):
    if (not isinstance(party, list) or len(party) > 6
            or not all(type(species) is int and 1 <= species <= 809 for species in party)):
        raise error("invalid")
    db.execute("""
        INSERT INTO coop_soul_party(session, player, species) VALUES (?, ?, ?)
        ON CONFLICT(session, player) DO UPDATE SET species = excluded.species
    """, (session, me, json.dumps(party)))


def request(db, session, me, players, action, data, error):
    if not 2 <= len(players) <= MAX_PLAYERS or me not in players:
        raise error("coop_soul_duo")
    _freeze(db, session)
    if "party" in data:
        set_party(db, session, me, data["party"], error)
    if action == "coop_soul_join":
        db.execute("INSERT OR IGNORE INTO coop_soul_ready(session, player) VALUES (?, ?)", (session, me))
    elif action == "coop_soul_leave":
        if started(db, session, players):
            raise error("coop_soul_started")
        db.execute("DELETE FROM coop_soul_ready WHERE session = ? AND player = ?", (session, me))
    elif action in ("coop_soul_sync", "coop_soul_fix"):
        if me not in readiness(db, session) or not started(db, session, players):
            raise error("coop_soul_waiting")
        if action == "coop_soul_fix":
            fix(db, session, me, players, data, error)
        else:
            report(db, session, me, players, data.get("encounters"), error)
    started(db, session, players)
    return {"soul": state(db, session, players)}

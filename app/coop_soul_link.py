import re


ACTIONS = frozenset({"coop_soul_state", "coop_soul_join", "coop_soul_leave", "coop_soul_sync"})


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
    """)


def readiness(db, session):
    return [row["player"] for row in db.execute(
        "SELECT player FROM coop_soul_ready WHERE session = ? ORDER BY player", (session,))]


def state(db, session, players):
    pairs = {}
    for row in db.execute("""
        SELECT player, area, label, species, status FROM coop_soul_encounters
        WHERE session = ? ORDER BY area, player
    """, (session,)):
        if row["player"] not in players:
            continue
        pair = pairs.setdefault(row["area"], {"area": row["area"], "label": row["label"], "players": {}})
        pair["players"][row["player"]] = {"species": row["species"], "status": row["status"]}
    for pair in pairs.values():
        statuses = [value["status"] for value in pair["players"].values()]
        pair["status"] = ("lost" if any(status in ("miss", "dead") for status in statuses)
                          else "linked" if statuses == ["alive", "alive"] else "waiting")
    return {"ready": readiness(db, session), "pairs": list(pairs.values())}


def report(db, session, me, encounters, error):
    if not isinstance(encounters, list) or len(encounters) > 180:
        raise error("invalid")
    for entry in encounters:
        if not isinstance(entry, dict):
            raise error("invalid")
        key, label, species, status = (entry.get(field) for field in ("area", "label", "species", "status"))
        if (not isinstance(key, str) or re.fullmatch(r"starter|z[0-9]{1,3}", key) is None
                or not isinstance(label, str) or not 1 <= len(label) <= 120
                or type(species) is not int or not 1 <= species <= 649
                or status not in ("alive", "dead", "miss")):
            raise error("invalid")
        db.execute("""
            INSERT INTO coop_soul_encounters(session, player, area, label, species, status)
            VALUES (?, ?, ?, ?, ?, ?)
            ON CONFLICT(session, player, area) DO UPDATE SET status = excluded.status
            WHERE coop_soul_encounters.status = 'alive'
              AND coop_soul_encounters.species = excluded.species
              AND excluded.status = 'dead'
        """, (session, me, key, label, species, status))


def request(db, session, me, players, action, data, error):
    if len(players) != 2 or me not in players:
        raise error("coop_soul_duo")
    if action == "coop_soul_join":
        db.execute("INSERT OR IGNORE INTO coop_soul_ready(session, player) VALUES (?, ?)", (session, me))
    elif action == "coop_soul_leave":
        if len(readiness(db, session)) == 2:
            raise error("coop_soul_started")
        db.execute("DELETE FROM coop_soul_ready WHERE session = ? AND player = ?", (session, me))
    elif action == "coop_soul_sync":
        if set(readiness(db, session)) != set(players):
            raise error("coop_soul_waiting")
        report(db, session, me, data.get("encounters"), error)
    return {"soul": state(db, session, players)}

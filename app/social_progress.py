import json
import re
import secrets
import time


COUNTERS = ("captures", "shinies", "trainers", "areas", "play")
NUZLOCKE = ("alive", "dead", "miss", "pending")
METRICS = ("captures", "shinies", "trainers")
GAMES = frozenset({
    "POKEMON D", "POKEMON P", "POKEMON PL", "POKEMON HG", "POKEMON SS",
    "POKEMON B", "POKEMON W", "POKEMON B2", "POKEMON W2",
    "EMERALD", "FIRERED", "LEAFGREEN", "RUBY", "SAPPHIRE", "CRYSTAL", "GOLD", "SILVER",
    "POKEMON X", "POKEMON Y", "POKEMON OR", "POKEMON AS", "POKEMON S", "POKEMON M", "POKEMON US", "POKEMON UM",
})


def install(db):
    db.executescript("""
        CREATE TABLE IF NOT EXISTS progress_preferences (
            profile TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
            friends INTEGER NOT NULL, community INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS progress (
            profile TEXT REFERENCES profiles(id) ON DELETE CASCADE,
            game TEXT NOT NULL, run TEXT NOT NULL, snapshot TEXT NOT NULL, stamp INTEGER NOT NULL,
            PRIMARY KEY(profile, game)
        );
        CREATE INDEX IF NOT EXISTS progress_game ON progress(game, profile);
        CREATE TABLE IF NOT EXISTS challenges (
            id TEXT PRIMARY KEY, room TEXT REFERENCES rooms(id) ON DELETE CASCADE,
            game TEXT NOT NULL, metric TEXT NOT NULL, goal INTEGER NOT NULL,
            started INTEGER NOT NULL, closed INTEGER
        );
        CREATE UNIQUE INDEX IF NOT EXISTS challenge_open ON challenges(room) WHERE closed IS NULL;
        CREATE TABLE IF NOT EXISTS challenge_entries (
            challenge TEXT REFERENCES challenges(id) ON DELETE CASCADE,
            profile TEXT REFERENCES profiles(id) ON DELETE CASCADE,
            run TEXT NOT NULL, baseline INTEGER NOT NULL, score INTEGER NOT NULL DEFAULT 0,
            finished INTEGER, PRIMARY KEY(challenge, profile)
        );
        CREATE TABLE IF NOT EXISTS challenge_trophies (
            profile TEXT REFERENCES profiles(id) ON DELETE CASCADE, trophy TEXT NOT NULL,
            PRIMARY KEY(profile, trophy)
        );
    """)
    marks = ",".join("?" * len(GAMES))
    db.execute(f"DELETE FROM progress WHERE game NOT IN ({marks})", sorted(GAMES))


def valid_game(game):
    return game in GAMES if isinstance(game, str) else False


def counter(value):
    return value if type(value) is int and 0 <= value <= 100_000_000 else 0


def snapshot(data):
    progress = {key: counter(data.get(key)) for key in COUNTERS}
    badges = data.get("badges")
    nuz = data.get("nuzlocke")
    progress["badges"] = badges if type(badges) is int and 0 <= badges <= 16 else None
    progress["nuzlocke"] = {key: counter(nuz.get(key)) for key in NUZLOCKE} if isinstance(nuz, dict) else None
    return progress


def record(db, me, game, data, now):
    if not isinstance(data, dict):
        return
    friends = data.get("friends") is True
    community = data.get("community") is True
    if not (friends or community):
        db.execute("DELETE FROM progress_preferences WHERE profile = ?", (me,))
        db.execute("DELETE FROM progress WHERE profile = ?", (me,))
        return
    db.execute("""INSERT INTO progress_preferences VALUES (?, ?, ?)
                ON CONFLICT(profile) DO UPDATE SET friends = excluded.friends, community = excluded.community""",
               (me, friends, community))
    run = data.get("run")
    raw = data.get("snapshot")
    if not valid_game(game) or not isinstance(run, str) or not re.fullmatch(r"[a-f0-9]{32}", run) or not isinstance(raw, dict):
        return
    info = snapshot(raw)
    if not friends:
        info = {metric: info[metric] for metric in METRICS}
    db.execute("""INSERT INTO progress VALUES (?, ?, ?, ?, ?)
                ON CONFLICT(profile, game) DO UPDATE SET run = excluded.run,
                    snapshot = excluded.snapshot, stamp = excluded.stamp""",
               (me, game, run, json.dumps(info, separators=(",", ":")), now))
    if not friends:
        return
    for row in db.execute("""
        SELECT c.id, c.metric, c.goal, e.baseline, e.score
        FROM challenges c JOIN challenge_entries e ON e.challenge = c.id
        JOIN members m ON m.room = c.room AND m.profile = e.profile
        WHERE e.profile = ? AND e.run = ? AND c.game = ? AND c.closed IS NULL AND e.finished IS NULL
    """, (me, run, game)):
        score = max(row["score"], min(row["goal"], info[row["metric"]] - row["baseline"]))
        if score == row["score"]:
            continue
        finished = now if score >= row["goal"] else None
        db.execute("UPDATE challenge_entries SET score = ?, finished = ? WHERE challenge = ? AND profile = ?",
                   (score, finished, row["id"], me))
        if finished:
            db.execute("INSERT OR IGNORE INTO challenge_trophies VALUES (?, ?)", (me, "challenge"))


def shared(db, friend):
    row = db.execute("""
        SELECT s.game, s.snapshot FROM progress s JOIN progress_preferences p ON p.profile = s.profile
        WHERE s.profile = ? AND p.friends = 1 ORDER BY s.stamp DESC, s.game LIMIT 1
    """, (friend,)).fetchone()
    return {"game": row["game"], **json.loads(row["snapshot"])} if row else None


def ranking(db, game, metric):
    if not valid_game(game) or metric not in METRICS:
        return []
    rows = db.execute("""
        SELECT p.nickname, CAST(json_extract(s.snapshot, ?) AS INTEGER) AS score
        FROM progress s JOIN progress_preferences pref ON pref.profile = s.profile
        JOIN profiles p ON p.id = s.profile
        WHERE s.game = ? AND pref.community = 1 AND score > 0
        ORDER BY score DESC, p.nickname COLLATE NOCASE, p.id LIMIT 20
    """, ("$." + metric, game))
    return [dict(row) for row in rows]


def active(db, room):
    challenge = db.execute("""
        SELECT id, game, metric, goal, started, closed FROM challenges
        WHERE room = ? ORDER BY started DESC, rowid DESC LIMIT 1
    """, (room,)).fetchone()
    if not challenge:
        return None
    entries = db.execute("""
        SELECT e.profile AS id, p.nickname, e.score, e.finished FROM challenge_entries e
        JOIN profiles p ON p.id = e.profile JOIN members m ON m.profile = e.profile AND m.room = ?
        WHERE e.challenge = ? ORDER BY e.finished IS NULL, e.finished, e.score DESC, p.nickname COLLATE NOCASE, p.id
    """, (room, challenge["id"]))
    return {**dict(challenge), "entries": [dict(row) for row in entries]}


def challenge_action(db, me, room, action, data):
    now = int(time.time())
    room_id = room["id"]
    existing = db.execute("SELECT id, game, metric FROM challenges WHERE room = ? AND closed IS NULL",
                          (room_id,)).fetchone()
    if action in ("create_challenge", "close_challenge") and room["owner"] != me:
        return "forbidden"
    if action == "create_challenge":
        game, metric, goal = data.get("game"), data.get("metric"), data.get("goal")
        if existing:
            return "challenge_active"
        if not valid_game(game) or metric not in METRICS or type(goal) is not int or not 1 <= goal <= 100:
            return "invalid"
        db.execute("INSERT INTO challenges(id, room, game, metric, goal, started) VALUES (?, ?, ?, ?, ?, ?)",
                   (secrets.token_hex(8).upper(), room_id, game, metric, goal, now))
        db.execute("""DELETE FROM challenges WHERE room = ? AND closed IS NOT NULL AND id IN (
                    SELECT id FROM challenges WHERE room = ? ORDER BY started DESC, rowid DESC LIMIT -1 OFFSET 20)""",
                   (room_id, room_id))
        return None
    if not existing or existing["id"] != data.get("challenge"):
        return "challenge_missing"
    if action == "close_challenge":
        db.execute("UPDATE challenges SET closed = ? WHERE id = ?", (now, existing["id"]))
        return None
    player = db.execute("""
        SELECT s.run, s.snapshot FROM progress s JOIN progress_preferences p ON p.profile = s.profile
        JOIN profiles a ON a.id = s.profile AND a.game = s.game
        WHERE s.profile = ? AND s.game = ? AND p.friends = 1 AND s.stamp >= ?
    """, (me, existing["game"], now - 20)).fetchone()
    if not player:
        return "challenge_progress_required"
    db.execute("""INSERT OR IGNORE INTO challenge_entries(challenge, profile, run, baseline)
                  VALUES (?, ?, ?, ?)""",
               (existing["id"], me, player["run"], json.loads(player["snapshot"])[existing["metric"]]))
    return None

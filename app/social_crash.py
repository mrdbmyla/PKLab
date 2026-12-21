import hashlib
import json
import re
import time


DAY = 86400
FIELDS = {"kind", "message", "stack", "version", "platform", "signature"}
CONTROL = re.compile(r"[\x00-\x08\x0b-\x1f\x7f-\x9f\ud800-\udfff\u202a-\u202e\u2066-\u2069]")


def redact(text):
    text = text.replace("\\", "/")
    text = re.sub(r"""(?:[A-Za-z]:|file:|<home>|<path>)?/[^\n"'<>]*""",
                  lambda m: "<home>" if m[0].startswith("<home>") else "<path>", text, flags=re.I)
    if "@" in text:
        text = re.sub(r"""[^\s<>@"']{1,254}@[^\s<>@"']+""", "<email>", text)
    text = re.sub(r"(?<!\d)(?:\d{1,3}\.){3}\d{1,3}(?!\d)", "<ip>", text)
    text = re.sub(r"(?i)(?:[a-f0-9]{0,4}:){2,}[a-f0-9:]*", "<ip>", text)
    return re.sub(r"(?i)\bbearer\s+\S+|(?<![\w-])[A-Za-z0-9_-]{43}(?![\w-])", "<redacted>", text)


def signature(kind, message, stack):
    lines = [kind, message, *stack.splitlines()[-3:]]
    normalized = "\n".join(" ".join(re.sub(r"\d+", "", line).split()) for line in lines)
    return hashlib.sha256(normalized.encode("utf-8")).hexdigest()


def install(db):
    db.executescript("""
        CREATE TABLE IF NOT EXISTS crashes (
            signature TEXT PRIMARY KEY, kind TEXT NOT NULL, message TEXT NOT NULL, stack TEXT NOT NULL,
            version TEXT NOT NULL, platform TEXT NOT NULL, count INTEGER NOT NULL,
            first_at REAL NOT NULL, last_at REAL NOT NULL
        );
        CREATE INDEX IF NOT EXISTS crash_last ON crashes(last_at);
        CREATE TABLE IF NOT EXISTS crash_seen (
            signature TEXT REFERENCES crashes(signature) ON DELETE SET NULL,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            last_at REAL NOT NULL, recent TEXT NOT NULL, UNIQUE(signature, player)
        );
        CREATE INDEX IF NOT EXISTS crash_player ON crash_seen(player, last_at);
        CREATE INDEX IF NOT EXISTS crash_seen_last ON crash_seen(last_at);
    """)


def expire(db, now):
    db.execute("DELETE FROM crash_seen WHERE last_at <= ?", (now - 30 * DAY,))
    db.execute("DELETE FROM crashes WHERE last_at <= ?", (now - 30 * DAY,))
    db.execute("DELETE FROM crash_seen WHERE signature IS NULL AND last_at <= ?", (now - DAY,))


def purge(db, now):
    expire(db, now)
    db.execute("UPDATE crash_seen SET recent = '[]' WHERE last_at <= ? AND recent != '[]'", (now - DAY,))


def request(db, player, data, error):
    if (not isinstance(data, dict) or set(data) - {"action"} != FIELDS
            or data.get("action", "crash_report") != "crash_report"
            or any(not isinstance(data[k], str) for k in FIELDS)):
        raise error("invalid")
    kind, message, stack = data["kind"], data["message"], data["stack"]
    version, platform, key = data["version"], data["platform"], data["signature"]
    if (kind not in ("js", "python") or platform not in ("windows", "linux")
            or not message.strip() or len(message) > 300 or len(stack) > 4000
            or CONTROL.search(message + stack) or "\n" in message or "\t" in message
            or len(version) > 32 or not re.fullmatch(r"[0-9]+(?:\.[0-9]+)+", version)
            or not re.fullmatch(r"[a-f0-9]{64}", key) or key != signature(kind, message, stack)
            or redact(message) != message or redact(stack) != stack):
        raise error("invalid")
    now = time.time()
    recent = {}
    total = 0
    for sig, times in db.execute("SELECT signature, recent FROM crash_seen WHERE player=? AND last_at>?",
                                 (player, now - DAY)):
        hits = [t for t in json.loads(times) if t > now - DAY]
        total += len(hits)
        recent[sig] = hits
    if total >= 20:
        raise error("slow_down")
    expire(db, now)
    db.execute("""
        INSERT INTO crashes(signature, kind, message, stack, version, platform, count, first_at, last_at)
        VALUES(?,?,?,?,?,?,1,?,?)
        ON CONFLICT(signature) DO UPDATE SET count=count+1, last_at=excluded.last_at,
            version=excluded.version, platform=excluded.platform, message=excluded.message, stack=excluded.stack
    """, (key, kind, message, stack, version, platform, now, now))
    db.execute("""
        INSERT INTO crash_seen(signature, player, last_at, recent) VALUES(?,?,?,?)
        ON CONFLICT(signature, player) DO UPDATE SET last_at=excluded.last_at, recent=excluded.recent
    """, (key, player, now, json.dumps(recent.get(key, []) + [now])))
    db.execute("""DELETE FROM crashes WHERE rowid IN
                  (SELECT rowid FROM crashes ORDER BY last_at DESC, rowid DESC LIMIT -1 OFFSET 5000)""")
    return {}

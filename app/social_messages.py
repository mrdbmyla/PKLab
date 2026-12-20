import time


AVATARS = (1, 4, 7, 25, 39, 52, 54, 94, 133, 143, 147, 152, 155, 158, 196, 197, 252, 282, 448, 778)


def install(db):
    db.executescript("""
        CREATE TABLE IF NOT EXISTS profile_avatars (
            profile TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
            species INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS direct_messages (
            id INTEGER PRIMARY KEY,
            peer_a TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            peer_b TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            sender TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            at INTEGER NOT NULL, body TEXT NOT NULL, nonce TEXT NOT NULL,
            CHECK(peer_a < peer_b), CHECK(sender IN (peer_a, peer_b)),
            UNIQUE(peer_a, peer_b, sender, nonce)
        );
        CREATE INDEX IF NOT EXISTS direct_pair ON direct_messages(peer_a, peer_b, id DESC);
        CREATE INDEX IF NOT EXISTS direct_recipient_b ON direct_messages(peer_b, id);
        CREATE INDEX IF NOT EXISTS direct_sender ON direct_messages(sender, at);
        CREATE TABLE IF NOT EXISTS direct_reads (
            profile TEXT REFERENCES profiles(id) ON DELETE CASCADE,
            peer TEXT REFERENCES profiles(id) ON DELETE CASCADE,
            last_id INTEGER NOT NULL, PRIMARY KEY(profile, peer)
        );
        CREATE TABLE IF NOT EXISTS direct_forget (
            peer_a TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            peer_b TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            after INTEGER NOT NULL, PRIMARY KEY(peer_a, peer_b), CHECK(peer_a < peer_b)
        );
    """)
    if "last_id" not in {row[1] for row in db.execute("PRAGMA table_info(direct_forget)")}:
        db.execute("ALTER TABLE direct_forget ADD COLUMN last_id INTEGER")
    db.execute("""CREATE TABLE IF NOT EXISTS direct_message_sequence (
                      singleton INTEGER PRIMARY KEY CHECK(singleton = 1), last_id INTEGER NOT NULL
                  )""")
    db.execute("""INSERT OR IGNORE INTO direct_message_sequence
                  SELECT 1, max(
                      (SELECT coalesce(max(id), 0) FROM direct_messages),
                      (SELECT coalesce(max(last_id), 0) FROM direct_forget),
                      (SELECT coalesce(max(last_id), 0) FROM direct_reads)
                  )""")
    db.execute("""CREATE TRIGGER IF NOT EXISTS direct_messages_monotone
                  AFTER INSERT ON direct_messages BEGIN
                      UPDATE direct_message_sequence SET last_id = max(last_id + 1, NEW.id)
                      WHERE singleton = 1;
                      UPDATE direct_messages
                      SET id = (SELECT last_id FROM direct_message_sequence WHERE singleton = 1)
                      WHERE id = NEW.id
                      AND id < (SELECT last_id FROM direct_message_sequence WHERE singleton = 1);
                  END""")


def avatar(db, profile):
    row = db.execute("SELECT species FROM profile_avatars WHERE profile = ?", (profile,)).fetchone()
    return row["species"] if row else None


def set_avatar(db, profile, species):
    if species is None:
        db.execute("DELETE FROM profile_avatars WHERE profile = ?", (profile,))
    else:
        db.execute("""INSERT INTO profile_avatars VALUES (?, ?)
                      ON CONFLICT(profile) DO UPDATE SET species = excluded.species""", (profile, species))


def is_friend(db, me, other):
    if me == other or is_blocked(db, me, other):
        return False
    return db.execute("""
        SELECT 1 FROM friends WHERE accepted = 1
        AND ((sender = ? AND recipient = ?) OR (sender = ? AND recipient = ?))
    """, (me, other, other, me)).fetchone() is not None


def is_blocked(db, me, other):
    return db.execute("""SELECT 1 FROM blocks WHERE (blocker = ? AND blocked = ?)
                         OR (blocker = ? AND blocked = ?)""", (me, other, other, me)).fetchone() is not None


def send(db, me, peer, body, nonce, now):
    first, second = sorted((me, peer))
    if db.execute("""SELECT 1 FROM direct_messages WHERE peer_a = ? AND peer_b = ? AND sender = ? AND nonce = ?""",
                  (first, second, me, nonce)).fetchone():
        return True
    sent = db.execute("SELECT count(*) FROM direct_messages WHERE sender = ? AND at >= ?",
                      (me, now - 10)).fetchone()[0]
    if sent >= 8:
        return False
    db.execute("INSERT INTO direct_messages(peer_a, peer_b, sender, at, body, nonce) VALUES (?, ?, ?, ?, ?, ?)",
               (first, second, me, now, body, nonce))
    db.execute("""DELETE FROM direct_messages WHERE id IN (
                    SELECT id FROM direct_messages WHERE peer_a = ? AND peer_b = ?
                    ORDER BY id DESC LIMIT -1 OFFSET 250)""", (first, second))
    return True


def thread(db, me, peer):
    first, second = sorted((me, peer))
    messages = [dict(row) for row in db.execute("""
        SELECT m.id, m.at, m.body, m.sender, p.nickname, a.species AS avatar
        FROM direct_messages m JOIN profiles p ON p.id = m.sender
        LEFT JOIN profile_avatars a ON a.profile = p.id
        WHERE m.peer_a = ? AND m.peer_b = ? ORDER BY m.id DESC LIMIT 100
    """, (first, second))]
    if messages:
        db.execute("""INSERT INTO direct_reads VALUES (?, ?, ?)
                      ON CONFLICT(profile, peer) DO UPDATE SET last_id = max(last_id, excluded.last_id)""",
                   (me, peer, messages[0]["id"]))
    return messages[::-1]


def unread(db, me):
    rows = db.execute("""
        SELECT d.peer, count(*) AS unread FROM (
            SELECT peer_b AS peer, id FROM direct_messages WHERE peer_a = ? AND sender <> ?
            UNION ALL
            SELECT peer_a AS peer, id FROM direct_messages WHERE peer_b = ? AND sender <> ?
        ) d LEFT JOIN direct_reads r ON r.profile = ? AND r.peer = d.peer
        WHERE d.id > coalesce(r.last_id, 0) GROUP BY d.peer
    """, (me, me, me, me, me))
    return {row["peer"]: row["unread"] for row in rows}


def forget(db, me, other):
    first, second = sorted((me, other))
    last_id = db.execute("SELECT coalesce(max(id), 0) FROM direct_messages WHERE peer_a = ? AND peer_b = ?",
                         (first, second)).fetchone()[0]
    db.execute("""
        INSERT INTO direct_forget(peer_a, peer_b, after, last_id) VALUES (?, ?, ?, ?)
        ON CONFLICT(peer_a, peer_b) DO UPDATE SET after = excluded.after, last_id = excluded.last_id
    """, (first, second, int(time.time()) + 86400, last_id))
    db.execute("DELETE FROM direct_reads WHERE (profile = ? AND peer = ?) OR (profile = ? AND peer = ?)",
               (me, other, other, me))


def purge_forgotten(db, now):
    pairs = db.execute("SELECT peer_a, peer_b, after, last_id FROM direct_forget WHERE after <= ?", (now,)).fetchall()
    for first, second, after, last_id in pairs:
        if last_id is None:
            db.execute("DELETE FROM direct_messages WHERE peer_a = ? AND peer_b = ? AND at <= ?",
                       (first, second, after - 86400))
        else:
            db.execute("DELETE FROM direct_messages WHERE peer_a = ? AND peer_b = ? AND id <= ?",
                       (first, second, last_id))
    db.execute("DELETE FROM direct_forget WHERE after <= ?", (now,))


def has_thread(db, me, other):
    first, second = sorted((me, other))
    return db.execute("SELECT 1 FROM direct_messages WHERE peer_a = ? AND peer_b = ? LIMIT 1",
                      (first, second)).fetchone() is not None


def recent_from(db, me, other, limit):
    first, second = sorted((me, other))
    return [row["body"] for row in db.execute("""
        SELECT body FROM direct_messages WHERE peer_a = ? AND peer_b = ? AND sender = ?
        ORDER BY id DESC LIMIT ?
    """, (first, second, other, limit))]

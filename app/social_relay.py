import argparse
from contextlib import closing
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import re
import secrets
import sqlite3
import threading
import time

import social_coop
import social_crash
import social_messages
import social_progress
from coop_spectate_store import BattleStreams, MAX_SPECTATE_BODY


class SocialError(ValueError):
    pass


SIGNUP_LIMIT = 5
SIGNUP_WINDOW = 3600
LOOKUP_LIMIT = 30
LOOKUP_WINDOW = 3600
RETENTION = 180 * 86400
REPORT_REASONS = ("spam", "harassment", "inappropriate", "other")


def text(value, limit):
    value = value.strip() if isinstance(value, str) else ""
    if not value or len(value) > limit or any(ord(char) < 32 or ord(char) == 127 or 0xD800 <= ord(char) <= 0xDFFF for char in value):
        raise SocialError("invalid")
    return value


def watch_link(first, second):
    first, second = sorted((first, second))
    return hashlib.sha256(f"pklab-watch:{first}:{second}".encode()).hexdigest()[:32]


def code(value):
    value = text(value, 16).upper().replace("-", "")
    if not re.fullmatch(r"[0-9A-F]{16}", value):
        raise SocialError("invalid_code")
    return value


def short_code(value):
    value = re.sub(r"[\s.-]", "", value) if isinstance(value, str) else ""
    return value if re.fullmatch(r"[0-9]{6}", value) else None


def pokemon(value):
    if not isinstance(value, dict):
        raise SocialError("invalid")
    species, level = value.get("id"), value.get("level")
    if type(species) is not int or not 1 <= species <= 1025 or type(level) is not int or not 1 <= level <= 100:
        raise SocialError("invalid")
    return {"id": species, "level": level, "shiny": value.get("shiny") is True}


class SocialStore:
    def __init__(self, path):
        self.path = path
        self.coop_packets = social_coop.TransportPackets()
        self.battle_streams = BattleStreams()
        self.watch_requests = {}
        self.watch_lock = threading.Lock()
        self.signups = {}
        self.signup_lock = threading.Lock()
        self.lookups = {}
        self.purged = 0.0
        self.block_listener = None
        with closing(self.connect()) as db, db:
            db.executescript("""
                CREATE TABLE IF NOT EXISTS profiles (
                    id TEXT PRIMARY KEY, credential TEXT UNIQUE NOT NULL, nickname TEXT NOT NULL,
                    seen INTEGER NOT NULL DEFAULT 0, game TEXT, team TEXT
                );
                CREATE TABLE IF NOT EXISTS friends (
                    sender TEXT REFERENCES profiles(id), recipient TEXT REFERENCES profiles(id),
                    accepted INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(sender, recipient)
                );
                CREATE INDEX IF NOT EXISTS friends_recipient ON friends(recipient);
                CREATE TABLE IF NOT EXISTS rooms (
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, owner TEXT REFERENCES profiles(id),
                    invite TEXT UNIQUE NOT NULL
                );
                CREATE TABLE IF NOT EXISTS members (
                    room TEXT REFERENCES rooms(id) ON DELETE CASCADE,
                    profile TEXT REFERENCES profiles(id), PRIMARY KEY(room, profile)
                );
                CREATE INDEX IF NOT EXISTS members_profile ON members(profile);
                CREATE TABLE IF NOT EXISTS messages (
                    id INTEGER PRIMARY KEY, room TEXT REFERENCES rooms(id) ON DELETE CASCADE,
                    sender TEXT REFERENCES profiles(id), at INTEGER NOT NULL, body TEXT, shiny TEXT,
                    nonce TEXT NOT NULL, UNIQUE(room, sender, nonce)
                );
                CREATE INDEX IF NOT EXISTS messages_room ON messages(room, id DESC);
                CREATE TABLE IF NOT EXISTS blocks (
                    blocker TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                    blocked TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                    PRIMARY KEY(blocker, blocked)
                );
                CREATE INDEX IF NOT EXISTS blocks_blocked ON blocks(blocked, blocker);
                CREATE TABLE IF NOT EXISTS reports (
                    id INTEGER PRIMARY KEY, reporter TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                    target TEXT NOT NULL, nickname TEXT, at INTEGER NOT NULL, reason TEXT NOT NULL,
                    room TEXT, excerpt TEXT
                );
                CREATE INDEX IF NOT EXISTS reports_reporter ON reports(reporter, at);
                CREATE TABLE IF NOT EXISTS short_codes (
                    profile TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE, code TEXT UNIQUE NOT NULL
                );
            """)
            db.execute("PRAGMA journal_mode = WAL")
            social_progress.install(db)
            social_messages.install(db)
            social_coop.install(db)
            social_crash.install(db)

    def connect(self):
        db = sqlite3.connect(self.path, timeout=5)
        db.row_factory = sqlite3.Row
        db.execute("PRAGMA foreign_keys = ON")
        db.execute("PRAGMA synchronous = NORMAL")
        return db

    @staticmethod
    def _credential(token):
        if not isinstance(token, str) or not re.fullmatch(r"[A-Za-z0-9_-]{43}", token):
            raise SocialError("identity")
        return hashlib.sha256(token.encode("ascii")).hexdigest()

    def coop_pair(self, token, session):
        credential = self._credential(token)
        with closing(self.connect()) as db:
            profile = db.execute("SELECT id FROM profiles WHERE credential = ?", (credential,)).fetchone()
            if profile is None:
                raise SocialError("identity")
            me = profile["id"]
            return me, self.link_peer(db, me, session)

    def link_peer(self, db, me, link):
        try:
            return self.coop_packets.pair(db, me, link)
        except social_coop.CoopError:
            if isinstance(link, str) and re.fullmatch(r"[a-f0-9]{32}", link):
                for row in db.execute("""SELECT CASE WHEN sender = ? THEN recipient ELSE sender END AS peer
                                         FROM friends WHERE accepted = 1 AND (sender = ? OR recipient = ?)""",
                                      (me, me, me)):
                    if watch_link(me, row["peer"]) == link and not social_messages.is_blocked(db, me, row["peer"]):
                        return row["peer"]
            raise

    def watchers(self, db, me):
        now = time.monotonic()
        with self.watch_lock:
            for key in [key for key, until in self.watch_requests.items() if until < now]:
                del self.watch_requests[key]
            viewers = [viewer for viewer, target in self.watch_requests if target == me]
        return [viewer for viewer in viewers if social_messages.is_friend(db, me, viewer)]

    def announce_block(self, me, other, blocked):
        listener = self.block_listener
        if listener is not None:
            try:
                listener(me, other, blocked)
            except RuntimeError:
                pass

    def battle_chat_author(self, player):
        with closing(self.connect()) as db:
            row = db.execute("""
                SELECT p.nickname, a.species AS avatar
                FROM profiles p LEFT JOIN profile_avatars a ON a.profile = p.id WHERE p.id = ?
            """, (player,)).fetchone()
        if row is None:
            raise SocialError("identity")
        return dict(row)

    def battle_notice(self, me, peer, identifier):
        first, second = sorted((me, peer))
        with closing(self.connect()) as db:
            row = db.execute("""
                SELECT m.id, m.body, p.nickname
                FROM direct_messages m JOIN profiles p ON p.id = m.sender
                WHERE m.id = ? AND m.peer_a = ? AND m.peer_b = ? AND m.sender = ? AND m.at >= ?
                AND NOT EXISTS (SELECT 1 FROM blocks WHERE (blocker = ? AND blocked = ?) OR (blocker = ? AND blocked = ?))
            """, (identifier, first, second, me, int(time.time()) - 25, me, peer, peer, me)).fetchone()
        return dict(row) if row else None

    def subscribe_coop(self, token, session, stream):
        me, peer = self.coop_pair(token, session)
        with self.coop_packets.lock:
            self.coop_packets.subscribe(session, me, peer, stream)
        try:
            if self.coop_pair(token, session) != (me, peer):
                raise social_coop.CoopError("coop_session_inactive")
        except BaseException:
            self.coop_packets.unsubscribe(session, me, stream)
            raise
        return me, peer

    def signup_allowed(self, address):
        now = time.monotonic()
        with self.signup_lock:
            for key in [key for key, stamps in self.signups.items() if stamps[-1] < now - SIGNUP_WINDOW]:
                del self.signups[key]
            stamps = [stamp for stamp in self.signups.get(address, ()) if stamp >= now - SIGNUP_WINDOW]
            if len(stamps) >= SIGNUP_LIMIT:
                return False
            self.signups[address] = stamps + [now]
            return True

    def lookup_allowed(self, me):
        now = time.monotonic()
        with self.signup_lock:
            for key in [key for key, stamps in self.lookups.items() if stamps[-1] < now - LOOKUP_WINDOW]:
                del self.lookups[key]
            stamps = [stamp for stamp in self.lookups.get(me, ()) if stamp >= now - LOOKUP_WINDOW]
            if len(stamps) >= LOOKUP_LIMIT:
                return False
            self.lookups[me] = stamps + [now]
            return True

    @staticmethod
    def short_of(db, me):
        row = db.execute("SELECT code FROM short_codes WHERE profile = ?", (me,)).fetchone()
        if row:
            return row["code"]
        while True:
            value = f"{secrets.randbelow(1000000):06d}"
            if db.execute("INSERT OR IGNORE INTO short_codes(profile, code) VALUES (?, ?)", (me, value)).rowcount:
                return value

    def resolve(self, db, me, value):
        short = short_code(value)
        if short is None:
            return code(value)
        if not self.lookup_allowed(me):
            raise SocialError("code_attempts")
        row = db.execute("SELECT profile FROM short_codes WHERE code = ?", (short,)).fetchone()
        if row is None:
            raise SocialError("unknown_friend")
        return row["profile"]

    def purge(self, db, now):
        if now - self.purged < 3600:
            return
        self.purged = now
        social_crash.purge(db, now)
        db.execute("DELETE FROM messages WHERE at < ?", (now - RETENTION,))
        db.execute("DELETE FROM direct_messages WHERE at < ?", (now - RETENTION,))
        social_messages.purge_forgotten(db, now)
        db.execute("DELETE FROM reports WHERE at < ?", (now - RETENTION,))
        db.execute("DELETE FROM coop_sessions WHERE closed = 1 AND closed_at < ?", (now - 30 * 86400,))
        db.execute("DELETE FROM coop_positions WHERE received < ?", (now - 86400,))
        db.execute("UPDATE profiles SET game = NULL, team = NULL WHERE seen < ? AND (game IS NOT NULL OR team IS NOT NULL)",
                   (now - 86400,))

    def request(self, token, action, data, address=None):
        credential = self._credential(token)
        if action in ("coop_transport", "coop_spectate"):
            with closing(self.connect()) as db:
                db.execute("BEGIN")
                profile = db.execute("SELECT id FROM profiles WHERE credential = ?", (credential,)).fetchone()
                if profile is None:
                    raise SocialError("identity")
                try:
                    if action == "coop_spectate":
                        return self.battle_streams.request(db, profile["id"], data)
                    return self.coop_packets.exchange(db, profile["id"], data)
                except social_coop.CoopError as error:
                    raise SocialError(str(error)) from error
        with closing(self.connect()) as db, db:
            db.execute("BEGIN IMMEDIATE")
            profile = db.execute("SELECT id FROM profiles WHERE credential = ?", (credential,)).fetchone()
            if action == "register":
                if profile is None:
                    if address is not None and not self.signup_allowed(address):
                        raise SocialError("slow_down")
                    db.execute("INSERT INTO profiles(id, credential, nickname) VALUES (?, ?, ?)",
                               (secrets.token_hex(8).upper(), credential, text(data.get("nickname"), 24)))
                return {}
            if profile is None:
                raise SocialError("identity")
            me = profile["id"]
            if action == "crash_report":
                return social_crash.request(db, me, data, SocialError)
            if action == "sync":
                self.purge(db, time.time())
                return {**self.sync(db, me, data), "watchers": self.watchers(db, me)}
            if action == "watch":
                peer = code(data.get("peer"))
                if not social_messages.is_friend(db, me, peer):
                    raise SocialError("spectate_unavailable")
                with self.watch_lock:
                    if len(self.watch_requests) >= 4096 and (me, peer) not in self.watch_requests:
                        raise SocialError("slow_down")
                    self.watch_requests[(me, peer)] = time.monotonic() + 12
                return {"link": watch_link(me, peer)}
            if action == "delete_account":
                self.delete_account(db, me)
                db.commit()
                self.coop_packets.disconnect(player=me)
                with self.watch_lock:
                    for pair in list(self.watch_requests):
                        if me in pair:
                            del self.watch_requests[pair]
                return {}
            if action in ("block", "unblock"):
                other = code(data.get("code"))
                if other == me or db.execute("SELECT 1 FROM profiles WHERE id = ?", (other,)).fetchone() is None:
                    raise SocialError("unknown_friend")
                if action == "unblock":
                    db.execute("DELETE FROM blocks WHERE blocker = ? AND blocked = ?", (me, other))
                    db.commit()
                    self.announce_block(me, other, False)
                    return {}
                db.execute("INSERT OR IGNORE INTO blocks VALUES (?, ?)", (me, other))
                self.friend(db, me, "remove_friend", other)
                db.commit()
                self.coop_packets.disconnect(friends={me, other})
                self.announce_block(me, other, True)
                return {}
            if action == "report":
                return self.report(db, me, data)
            if isinstance(action, str) and action in social_coop.ACTIONS:
                try:
                    kicked = social_coop.kicked_links(db, data.get("session"), me, data) if action == "coop_kick" else ()
                    result = social_coop.request(db, me, action, data)
                    if kicked:
                        db.commit()
                        for session in kicked:
                            self.coop_packets.disconnect(session=session)
                    if action == "coop_close":
                        links = tuple(row["id"] for row in db.execute(
                            "SELECT id FROM coop_links WHERE session = ?", (data["session"],)))
                        db.commit()
                        for session in (data["session"], *links):
                            self.coop_packets.disconnect(session=session)
                    return result
                except social_coop.CoopError as error:
                    raise SocialError(str(error)) from error
            if action in ("add_friend", "accept_friend", "remove_friend"):
                other = self.resolve(db, me, data.get("code")) if action == "add_friend" else code(data.get("code"))
                self.friend(db, me, action, other)
                if action == "remove_friend":
                    links = tuple(row["id"] for row in db.execute("""
                        SELECT l.id FROM coop_links l JOIN coop_sessions s ON s.id = l.session
                        WHERE (s.host = ? AND ? IN (l.left_player, l.right_player))
                           OR (s.host = ? AND ? IN (l.left_player, l.right_player))
                    """, (me, other, other, me)))
                    db.commit()
                    self.coop_packets.disconnect(friends={me, other})
                    for session in links:
                        self.coop_packets.disconnect(session=session)
            elif action in ("create_room", "join_room"):
                return self.join(db, me, action, data)
            elif action == "coop_name_color":
                color = data.get("color")
                if not isinstance(color, str) or re.fullmatch(r"#[a-fA-F0-9]{6}", color) is None:
                    raise SocialError("invalid")
                db.execute("""
                    INSERT INTO coop_name_colors(player, color) VALUES (?, ?)
                    ON CONFLICT(player) DO UPDATE SET color = excluded.color
                """, (me, color.lower()))
            elif action == "set_avatar":
                species = data.get("species")
                if species is not None and (type(species) is not int or species not in social_messages.AVATARS):
                    raise SocialError("invalid_avatar")
                social_messages.set_avatar(db, me, species)
            elif action == "battle_chat":
                try:
                    peer = self.link_peer(db, me, data.get("session"))
                except social_coop.CoopError as error:
                    raise SocialError(str(error)) from error
                nonce = text(data.get("nonce"), 40) if "body" in data else None
                if "body" in data and not social_messages.send(db, me, peer, text(data["body"], 500),
                                                               nonce, int(time.time())):
                    raise SocialError("slow_down")
                result = {"messages": social_messages.thread(db, me, peer)}
                if "body" in data:
                    first, second = sorted((me, peer))
                    sent = db.execute("""
                        SELECT id FROM direct_messages
                        WHERE peer_a = ? AND peer_b = ? AND sender = ? AND nonce = ?
                    """, (first, second, me, nonce)).fetchone()
                    if sent:
                        result["sent"] = sent["id"]
                return result
            elif action == "send_dm":
                peer = code(data.get("peer"))
                if not social_messages.is_friend(db, me, peer):
                    raise SocialError("private_friend_required")
                if not social_messages.send(db, me, peer, text(data.get("body"), 500),
                                            text(data.get("nonce"), 40), int(time.time())):
                    raise SocialError("slow_down")
            elif action in ("create_challenge", "join_challenge", "close_challenge"):
                room = self.member_room(db, me, code(data.get("room")))
                error = social_progress.challenge_action(db, me, room, action, data)
                if error:
                    raise SocialError(error)
            elif action in ("leave_room", "rotate_invite", "send", "share_shiny"):
                self.room_action(db, me, action, data)
            else:
                raise SocialError("invalid")
            return {}

    def friend(self, db, me, action, other):
        if other == me or db.execute("SELECT 1 FROM profiles WHERE id = ?", (other,)).fetchone() is None:
            raise SocialError("unknown_friend")
        if action == "remove_friend":
            db.execute("DELETE FROM friends WHERE (sender = ? AND recipient = ?) OR (sender = ? AND recipient = ?)",
                       (me, other, other, me))
            social_messages.forget(db, me, other)
        elif db.execute("SELECT 1 FROM blocks WHERE (blocker = ? AND blocked = ?) OR (blocker = ? AND blocked = ?)",
                        (me, other, other, me)).fetchone():
            raise SocialError("unknown_friend")
        elif action == "accept_friend":
            db.execute("UPDATE friends SET accepted = 1 WHERE sender = ? AND recipient = ?", (other, me))
        else:
            incoming = db.execute("SELECT 1 FROM friends WHERE sender = ? AND recipient = ?", (other, me)).fetchone()
            if incoming:
                db.execute("UPDATE friends SET accepted = 1 WHERE sender = ? AND recipient = ?", (other, me))
                return
            count = db.execute("SELECT count(*) FROM friends WHERE sender = ? OR recipient = ?", (me, me)).fetchone()[0]
            if count >= 100:
                raise SocialError("limit")
            db.execute("INSERT OR IGNORE INTO friends VALUES (?, ?, 0)", (me, other))

    def delete_account(self, db, me):
        db.execute("DELETE FROM friends WHERE sender = ? OR recipient = ?", (me, me))
        db.execute("DELETE FROM messages WHERE sender = ?", (me,))
        for room in db.execute("SELECT id FROM rooms WHERE owner = ?", (me,)).fetchall():
            successor = db.execute("SELECT profile FROM members WHERE room = ? AND profile <> ? ORDER BY rowid LIMIT 1",
                                   (room["id"], me)).fetchone()
            if successor:
                db.execute("UPDATE rooms SET owner = ?, invite = ? WHERE id = ?",
                           (successor["profile"], secrets.token_hex(8).upper(), room["id"]))
            else:
                db.execute("DELETE FROM rooms WHERE id = ?", (room["id"],))
        db.execute("DELETE FROM members WHERE profile = ?", (me,))
        db.execute("DELETE FROM reports WHERE target = ?", (me,))
        db.execute("DELETE FROM profiles WHERE id = ?", (me,))

    def report(self, db, me, data):
        target = code(data.get("code"))
        reason = data.get("reason")
        if reason not in REPORT_REASONS or target == me:
            raise SocialError("invalid")
        found = db.execute("SELECT nickname FROM profiles WHERE id = ?", (target,)).fetchone()
        if found is None:
            raise SocialError("unknown_friend")
        now = int(time.time())
        if db.execute("SELECT count(*) FROM reports WHERE reporter = ? AND at >= ?",
                      (me, now - 86400)).fetchone()[0] >= 20:
            raise SocialError("slow_down")
        room, excerpt = None, []
        if data.get("room"):
            room = self.member_room(db, me, code(data.get("room")))["id"]
            excerpt = [row["body"] for row in db.execute(
                "SELECT body FROM messages WHERE room = ? AND sender = ? AND body IS NOT NULL ORDER BY id DESC LIMIT 10",
                (room, target))]
        elif social_messages.is_friend(db, me, target) or social_messages.has_thread(db, me, target):
            excerpt = social_messages.recent_from(db, me, target, 10)
        db.execute("INSERT INTO reports(reporter, target, nickname, at, reason, room, excerpt) VALUES (?, ?, ?, ?, ?, ?, ?)",
                   (me, target, found["nickname"], now, reason, room, json.dumps(excerpt[::-1], ensure_ascii=False)))
        return {}

    def join(self, db, me, action, data):
        count = db.execute("SELECT count(*) FROM members WHERE profile = ?", (me,)).fetchone()[0]
        if count >= 20:
            raise SocialError("limit")
        if action == "join_room":
            room = db.execute("SELECT id FROM rooms WHERE invite = ?", (code(data.get("code")),)).fetchone()
            if not room:
                raise SocialError("unknown_room")
            room_id = room["id"]
            count = db.execute("SELECT count(*) FROM members WHERE room = ?", (room_id,)).fetchone()[0]
            if count >= 50:
                raise SocialError("limit")
        else:
            room_id = secrets.token_hex(8).upper()
            db.execute("INSERT INTO rooms VALUES (?, ?, ?, ?)",
                       (room_id, text(data.get("name"), 40), me, secrets.token_hex(8).upper()))
        db.execute("INSERT OR IGNORE INTO members VALUES (?, ?)", (room_id, me))
        return {"room": room_id}

    def member_room(self, db, me, room):
        found = db.execute("""
            SELECT r.* FROM rooms r JOIN members m ON r.id = m.room
            WHERE r.id = ? AND m.profile = ?
        """, (room, me)).fetchone()
        if found is None:
            raise SocialError("unknown_room")
        return found

    def room_action(self, db, me, action, data):
        room = self.member_room(db, me, code(data.get("room")))
        room_id = room["id"]
        if action == "leave_room":
            db.execute("DELETE FROM members WHERE room = ? AND profile = ?", (room_id, me))
            if room["owner"] == me:
                successor = db.execute("SELECT profile FROM members WHERE room = ? ORDER BY rowid LIMIT 1",
                                       (room_id,)).fetchone()
                if successor:
                    db.execute("UPDATE rooms SET owner = ?, invite = ? WHERE id = ?",
                               (successor["profile"], secrets.token_hex(8).upper(), room_id))
                else:
                    db.execute("DELETE FROM rooms WHERE id = ?", (room_id,))
        elif action == "rotate_invite":
            if me != room["owner"]:
                raise SocialError("forbidden")
            db.execute("UPDATE rooms SET invite = ? WHERE id = ?", (secrets.token_hex(8).upper(), room_id))
        else:
            nonce = text(data.get("nonce"), 40)
            if db.execute("SELECT 1 FROM messages WHERE room = ? AND sender = ? AND nonce = ?",
                          (room_id, me, nonce)).fetchone():
                return
            now = int(time.time())
            sent = db.execute("SELECT count(*) FROM messages WHERE room = ? AND sender = ? AND at >= ?",
                              (room_id, me, now - 10)).fetchone()[0]
            if sent >= 8:
                raise SocialError("slow_down")
            body, shiny = None, None
            if action == "send":
                body = text(data.get("body"), 500)
            else:
                mon = pokemon(data.get("pokemon"))
                if not mon["shiny"]:
                    raise SocialError("invalid")
                shiny = json.dumps(mon)
            db.execute("INSERT INTO messages(room, sender, at, body, shiny, nonce) VALUES (?, ?, ?, ?, ?, ?)",
                       (room_id, me, now, body, shiny, nonce))
            db.execute("""DELETE FROM messages WHERE room = ? AND id IN (
                          SELECT id FROM messages WHERE room = ? ORDER BY id DESC LIMIT -1 OFFSET 250)""",
                       (room_id, room_id))

    def sync(self, db, me, data):
        game = text(data["game"], 40) if data.get("game") else None
        raw_team = data.get("team")
        team = ([pokemon(mon) for mon in raw_team] if game and isinstance(raw_team, list)
                and len(raw_team) <= 6 else None)
        now = int(time.time())
        db.execute("UPDATE profiles SET seen = ?, game = ?, team = ? WHERE id = ?",
                   (now, game, json.dumps(team) if team is not None else None, me))
        social_progress.record(db, me, game, data.get("progress"), now)
        peer = data.get("peer")
        if not isinstance(peer, str) or not social_messages.is_friend(db, me, peer):
            peer = None
        messages = social_messages.thread(db, me, peer) if peer else []
        unread = social_messages.unread(db, me) if data.get("inbox") is True else {}
        friends = []
        for row in db.execute("""
            SELECT p.id, p.nickname, p.seen, p.game, p.team, f.accepted, f.recipient, a.species AS avatar
            FROM friends f JOIN profiles p ON p.id = CASE WHEN f.sender = ? THEN f.recipient ELSE f.sender END
            LEFT JOIN profile_avatars a ON a.profile = p.id
            WHERE f.sender = ? OR f.recipient = ? ORDER BY p.nickname COLLATE NOCASE
        """, (me, me, me)):
            online = bool(row["accepted"] and row["seen"] >= now - 20)
            friends.append({"id": row["id"], "nickname": row["nickname"], "online": online,
                            "state": "friend" if row["accepted"] else "incoming" if row["recipient"] == me else "outgoing",
                            "game": row["game"] if online else None,
                            "team": json.loads(row["team"]) if online and row["team"] else None,
                            "avatar": row["avatar"], "unread": unread.get(row["id"], 0) if row["accepted"] else 0,
                            "progress": social_progress.shared(db, row["id"])
                            if row["accepted"] and data.get("compare") is True else None})
        rooms = [dict(row) for row in db.execute("""
            SELECT r.id, r.name, r.owner = m.profile AS owner,
                CASE WHEN r.owner = m.profile THEN r.invite END AS invite
            FROM rooms r JOIN members m ON r.id = m.room WHERE m.profile = ? ORDER BY r.name COLLATE NOCASE
        """, (me,))]
        selected = data.get("room")
        challenge = None
        if peer is None and any(room["id"] == selected for room in rooms):
            challenge = social_progress.active(db, selected)
            messages = [dict(row) for row in db.execute("""
                SELECT m.id, m.at, m.body, m.shiny, m.sender, p.nickname, a.species AS avatar FROM messages m
                JOIN profiles p ON p.id = m.sender LEFT JOIN profile_avatars a ON a.profile = p.id
                WHERE m.room = ? AND m.sender NOT IN (SELECT blocked FROM blocks WHERE blocker = ?)
                AND m.sender NOT IN (SELECT blocker FROM blocks WHERE blocked = ?)
                ORDER BY m.id DESC LIMIT 100
            """, (selected, me, me))][::-1]
            for message in messages:
                if message["shiny"]:
                    message["shiny"] = json.loads(message["shiny"])
        trophies = [row["trophy"] for row in db.execute(
            "SELECT trophy FROM challenge_trophies WHERE profile = ?", (me,))]
        leaders = social_progress.ranking(db, data.get("rankGame"), data.get("rankMetric"))
        blocked = [dict(row) for row in db.execute("""
            SELECT p.id, p.nickname FROM blocks b JOIN profiles p ON p.id = b.blocked
            WHERE b.blocker = ? ORDER BY p.nickname COLLATE NOCASE
        """, (me,))]
        appearance = db.execute("SELECT color FROM coop_name_colors WHERE player = ?", (me,)).fetchone()
        return {"me": me, "short": self.short_of(db, me), "nameColor": appearance["color"] if appearance else None, "friends": friends, "rooms": rooms, "messages": messages, "peer": peer, "unread": unread,
                "avatar": social_messages.avatar(db, me), "avatarChoices": social_messages.AVATARS,
                "challenge": challenge, "trophies": trophies, "ranking": leaders, "blocked": blocked}


BODY_SECONDS = 10.0


def read_body(stream, length, deadline, clock=time.monotonic):
    chunks, size = [], 0
    while size < length:
        if clock() > deadline:
            raise TimeoutError("body")
        chunk = stream.read1(min(65536, length - size))
        if not chunk:
            raise ValueError("body")
        chunks.append(chunk)
        size += len(chunk)
    if clock() > deadline:
        raise TimeoutError("body")
    return b"".join(chunks)


MAX_CRASH_BODY = 53248


class RelayHandler(BaseHTTPRequestHandler):
    def setup(self):
        self.request.settimeout(8)
        super().setup()

    def log_message(self, *_):
        pass

    def do_POST(self):
        status, out = 200, {"ok": False}
        try:
            if self.path != "/v1/social":
                self.send_error(404)
                return
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length <= max(MAX_SPECTATE_BODY, MAX_CRASH_BODY) or self.headers.get_content_type() != "application/json":
                raise SocialError("invalid")
            data = json.loads(read_body(self.rfile, length, time.monotonic() + BODY_SECONDS))
            if not isinstance(data, dict) or (length > 8192
                    and not (data.get("action") == "crash_report" and length <= MAX_CRASH_BODY)
                    and not (data.get("action") == "coop_spectate" and data.get("op") == "frame"
                             and length <= MAX_SPECTATE_BODY)):
                raise SocialError("invalid")
            scheme, _, token = self.headers.get("Authorization", "").partition(" ")
            if scheme != "Bearer":
                raise SocialError("identity")
            forwarded = self.headers.get("X-Forwarded-For", "").split(",")[0].strip()
            address = forwarded or self.client_address[0]
            result = self.server.store.request(token, data.get("action"), data, address)
            out = {"ok": True, **result}
        except SocialError as error:
            status = 401 if str(error) == "identity" else 400
            out["error"] = str(error)
        except (ValueError, UnicodeError, TimeoutError):
            status, out["error"] = 400, "invalid"
        except sqlite3.Error:
            status, out["error"] = 503, "unavailable"
        payload = json.dumps(out).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


class RelayServer(ThreadingHTTPServer):
    def __init__(self, address, store):
        super().__init__(address, RelayHandler)
        self.store = store
        self.slots = threading.BoundedSemaphore(32)

    def process_request(self, request, client_address):
        if not self.slots.acquire(blocking=False):
            self.shutdown_request(request)
            return
        try:
            super().process_request(request, client_address)
        except Exception:
            self.slots.release()
            raise

    def process_request_thread(self, request, client_address):
        try:
            super().process_request_thread(request, client_address)
        finally:
            self.slots.release()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--db", required=True)
    parser.add_argument("--port", type=int, default=8790)
    parser.add_argument("--stream-port", type=int)
    args = parser.parse_args()
    store = SocialStore(args.db)
    with RelayServer(("127.0.0.1", args.port), store) as server:
        if args.stream_port is None:
            server.serve_forever()
        else:
            import asyncio
            from coop_stream import stream_server

            async def run():
                async with stream_server(store, args.stream_port):
                    worker = threading.Thread(target=server.serve_forever, daemon=True)
                    worker.start()
                    try:
                        await asyncio.Future()
                    finally:
                        server.shutdown()
                        worker.join()

            asyncio.run(run())


if __name__ == "__main__":
    main()

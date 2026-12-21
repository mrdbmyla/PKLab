from collections import OrderedDict
import ipaddress
import re
import secrets
from threading import Lock
import time

import coop_soul_link
import coop_trade_store
from social_messages import is_friend, is_blocked
from social_progress import valid_game


ACTIONS = frozenset({
    "coop_create", "coop_list", "coop_join", "coop_state",
    "coop_checkpoint", "coop_saved", "coop_close", "coop_move", "coop_live_win", "coop_invite", "coop_kick",
}) | coop_trade_store.ACTIONS | coop_soul_link.ACTIONS

LIVE_GAMES = frozenset({"POKEMON B2", "POKEMON W2"})
LIVE_WINS = ("aspertia.gym.pedro", "aspertia.gym.serena", "aspertia.gym.cheren")


def install(db):
    db.executescript("""
        CREATE TABLE IF NOT EXISTS coop_name_colors (
            player TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
            color TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS coop_sessions (
            id TEXT PRIMARY KEY, host TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            guest TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            game TEXT NOT NULL, rom TEXT NOT NULL, nonce TEXT NOT NULL,
            joined INTEGER NOT NULL DEFAULT 0, closed INTEGER NOT NULL DEFAULT 0,
            revision INTEGER NOT NULL DEFAULT 0, closed_at REAL NOT NULL DEFAULT 0,
            host_saved INTEGER NOT NULL DEFAULT 0, guest_saved INTEGER NOT NULL DEFAULT 0,
            UNIQUE(host, nonce), CHECK(host <> guest)
        );
        CREATE INDEX IF NOT EXISTS coop_sessions_guest ON coop_sessions(guest);
        CREATE TABLE IF NOT EXISTS coop_members (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            seat INTEGER NOT NULL CHECK(seat IN (2, 3)),
            joined INTEGER NOT NULL DEFAULT 0, saved INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(session, player), UNIQUE(session, seat)
        );
        CREATE INDEX IF NOT EXISTS coop_members_player ON coop_members(player, session);
        CREATE TABLE IF NOT EXISTS coop_links (
            id TEXT PRIMARY KEY, session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            left_player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            right_player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            UNIQUE(session, left_player, right_player)
        );
        CREATE TABLE IF NOT EXISTS coop_checkpoints (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL, event TEXT NOT NULL,
            PRIMARY KEY(session, revision), UNIQUE(session, event)
        );
        CREATE TABLE IF NOT EXISTS coop_positions (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            sequence INTEGER NOT NULL, received REAL NOT NULL,
            zone INTEGER, x INTEGER, height INTEGER, z INTEGER, facing INTEGER,
            PRIMARY KEY(session, player)
        );
    """)
    if "closed_at" not in {row[1] for row in db.execute("PRAGMA table_info(coop_sessions)")}:
        db.execute("ALTER TABLE coop_sessions ADD COLUMN closed_at REAL NOT NULL DEFAULT 0")
    for session, host, guest in db.execute("""
        SELECT id, host, guest FROM coop_sessions s WHERE joined = 1 AND closed = 0
        AND NOT EXISTS (SELECT 1 FROM coop_links WHERE session = s.id AND left_player = s.host AND right_player = s.guest)
    """):
        db.execute("INSERT INTO coop_links VALUES (?, ?, ?, ?)", (secrets.token_hex(16), session, host, guest))
    coop_trade_store.install(db)
    coop_soul_link.install(db)


class CoopError(ValueError):
    pass


def _match(value, pattern, error="invalid"):
    if not isinstance(value, str) or re.fullmatch(pattern, value) is None:
        raise CoopError(error)
    return value


def _revision(value):
    if type(value) is not int or not 1 <= value <= 1_000_000:
        raise CoopError("invalid")
    return value


def _members(db, row):
    guests = db.execute("""
        SELECT player, seat, joined, saved FROM coop_members WHERE session = ?
        UNION ALL SELECT ?, 1, ?, ?
        ORDER BY seat
    """, (row["id"], row["guest"], row["joined"], row["guest_saved"]))
    members = [(row["host"], 0, True, row["host_saved"])]
    members.extend((guest["player"], guest["seat"], bool(guest["joined"]), guest["saved"])
                   for guest in guests if guest["joined"] >= 0 and is_friend(db, row["host"], guest["player"]))
    return members


def _saved_revisions(members):
    return {player: saved for player, _, joined, saved in members if joined}


def _joined(members):
    return any(seat and joined for _, seat, joined, _ in members)


def _host_away(db, row):
    seen = db.execute("SELECT seen FROM profiles WHERE id = ?", (row["host"],)).fetchone()
    return seen is None or seen["seen"] < int(time.time()) - 20


def _steers(db, row, members, me):
    if me == row["host"]:
        return True
    return any(player == me and joined for player, _, joined, _ in members) and _host_away(db, row)


def _links(db, row, members, me):
    active = {player: seat for player, seat, joined, _ in members if joined}
    if me not in active:
        return []
    links = []
    for link in db.execute("SELECT * FROM coop_links WHERE session = ? AND (left_player = ? OR right_player = ?)",
                           (row["id"], me, me)):
        other = link["right_player"] if me == link["left_player"] else link["left_player"]
        if (other in active and active[link["left_player"]] < active[link["right_player"]]
                and not is_blocked(db, me, other)):
            links.append({"id": link["id"], "peer": other, "offer": me == link["left_player"]})
    return links


def _connect_member(db, row, me):
    members = _members(db, row)
    seat = next(seat for player, seat, _, _ in members if player == me)
    for player, other_seat, joined, _ in members:
        if player == me or not joined or is_blocked(db, me, player):
            continue
        left, right = (me, player) if seat < other_seat else (player, me)
        db.execute("""INSERT INTO coop_links VALUES (?, ?, ?, ?)
                      ON CONFLICT(session, left_player, right_player) DO NOTHING""",
                   (secrets.token_hex(16), row["id"], left, right))


def _invite(db, row, me, data):
    if me != row["host"]:
        raise CoopError("forbidden")
    peer = _match(data.get("peer"), r"[0-9A-F]{16}", "invalid_code")
    if not valid_game(row["game"]) or not is_friend(db, me, peer):
        raise CoopError("private_friend_required")
    if peer == row["guest"] and row["joined"] >= 0:
        return
    occupied = {member["seat"]: member["player"] for member in
                db.execute("SELECT seat, player FROM coop_members WHERE session = ?", (row["id"],))}
    if peer in occupied.values():
        return
    if row["joined"] < 0 or not is_friend(db, me, row["guest"]):
        db.execute("UPDATE coop_sessions SET guest = ?, joined = 0, guest_saved = 0 WHERE id = ?", (peer, row["id"]))
        return
    seat = next((seat for seat in (2, 3) if seat not in occupied), None)
    if seat is None:
        raise CoopError("coop_party_full")
    db.execute("INSERT INTO coop_members(session, player, seat) VALUES (?, ?, ?)", (row["id"], peer, seat))


def kicked_links(db, session, me, data):
    peer = data.get("peer")
    return tuple(link["id"] for link in db.execute(
        "SELECT id FROM coop_links WHERE session = ? AND ? IN (left_player, right_player)", (session, peer)))


def _kick(db, row, me, data):
    peer = _match(data.get("peer"), r"[0-9A-F]{16}", "invalid_code")
    if me != row["host"] or peer == me:
        raise CoopError("forbidden")
    if peer == row["guest"] and row["joined"] >= 0:
        db.execute("UPDATE coop_sessions SET joined = -1, guest_saved = 0 WHERE id = ?", (row["id"],))
    elif not db.execute("DELETE FROM coop_members WHERE session = ? AND player = ?", (row["id"], peer)).rowcount:
        raise CoopError("invalid")
    db.execute("DELETE FROM coop_soul_ready WHERE session = ? AND player = ?", (row["id"], peer))


def _view(db, row, me):
    latest = db.execute(
        "SELECT event FROM coop_checkpoints WHERE session = ? AND revision = ?",
        (row["id"], row["revision"]),
    ).fetchone()
    members = _members(db, row)
    saved = _saved_revisions(members)
    party = {}
    for player, seat, joined, _ in members:
        profile = db.execute("""
            SELECT p.nickname, appearance.color
            FROM profiles p LEFT JOIN coop_name_colors appearance ON appearance.player = p.id
            WHERE p.id = ?
        """, (player,)).fetchone()
        party[player] = {"seat": seat, "joined": joined, "nickname": profile["nickname"], "nameColor": profile["color"]}
    return {
        "id": row["id"], "host": row["host"], "guest": row["guest"],
        "members": party, "links": _links(db, row, members, me),
        "game": row["game"], "rom": row["rom"], "joined": _joined(members),
        "closed": bool(row["closed"]), "revision": row["revision"], "automatic_transport": True, "transport_version": 2,
        "checkpoint": latest["event"] if latest else None,
        "live_wins": _live_wins(db, row),
        "saved": saved, "confirmed": min(saved.values()),
        "soulReady": coop_soul_link.readiness(db, row["id"]) if valid_game(row["game"]) and 2 <= len(party) <= coop_soul_link.MAX_PLAYERS else [],
        "soulPlanned": coop_soul_link.flags(db, row["id"])[0],
        "soulStarted": coop_soul_link.flags(db, row["id"])[1],
        "soulRules": coop_soul_link.rules(db, row["id"]),
        "hostAway": _host_away(db, row),
    }


def _live_wins(db, row):
    return [entry["event"][5:] for entry in db.execute(
        "SELECT event FROM coop_checkpoints WHERE session = ? AND event GLOB 'live.*' ORDER BY revision",
        (row["id"],),
    )]


def _find(db, session, me):
    row = db.execute("SELECT * FROM coop_sessions WHERE id = ?", (session,)).fetchone()
    if row is None or all(player != me for player, *_ in _members(db, row)):
        raise CoopError("unknown_coop_session")
    return row


def _create(db, me, data):
    guest = _match(data.get("peer"), r"[0-9A-F]{16}", "invalid_code")
    nonce = _match(data.get("nonce"), r"[a-f0-9]{32}")
    rom = _match(data.get("rom"), r"[a-f0-9]{64}", "coop_rom_required")
    game = data.get("game")
    if not valid_game(game):
        raise CoopError("coop_rom_required")
    if not is_friend(db, me, guest):
        raise CoopError("private_friend_required")
    existing = db.execute("SELECT * FROM coop_sessions WHERE host = ? AND nonce = ?", (me, nonce)).fetchone()
    if existing is not None:
        if (existing["guest"], existing["game"], existing["rom"]) != (guest, game, rom):
            raise CoopError("coop_request_conflict")
        return _view(db, existing, me)
    if db.execute("SELECT COUNT(*) FROM coop_sessions WHERE host = ? AND closed = 0", (me,)).fetchone()[0] >= 20:
        raise CoopError("coop_limit")
    session = secrets.token_hex(16)
    db.execute("INSERT INTO coop_sessions(id, host, guest, game, rom, nonce) VALUES (?, ?, ?, ?, ?, ?)",
               (session, me, guest, game, rom, nonce))
    return _view(db, _find(db, session, me), me)


def _checkpoint(db, row, data):
    revision = _revision(data.get("revision"))
    event = _match(data.get("event"), r"[a-z0-9][a-z0-9_.-]{0,79}")
    if event.startswith("live.") or _live_wins(db, row):
        raise CoopError("invalid")
    existing = db.execute("SELECT revision FROM coop_checkpoints WHERE session = ? AND event = ?",
                          (row["id"], event)).fetchone()
    if existing is not None:
        if existing["revision"] != revision:
            raise CoopError("coop_revision_conflict")
        return
    if revision != row["revision"] + 1:
        raise CoopError("coop_revision_conflict")
    if min(_saved_revisions(_members(db, row)).values()) != row["revision"]:
        raise CoopError("coop_save_pending")
    _record_checkpoint(db, row, revision, event)


def _live_win(db, row, data):
    event = data.get("event")
    if row["game"] not in LIVE_GAMES or event not in LIVE_WINS:
        raise CoopError("coop_story_unsupported")
    wins = _live_wins(db, row)
    if event in wins:
        return
    if not wins and min(_saved_revisions(_members(db, row)).values()) != row["revision"]:
        raise CoopError("coop_save_pending")
    if event == LIVE_WINS[-1] and any(trainer not in wins for trainer in LIVE_WINS[:-1]):
        raise CoopError("coop_story_prerequisite")
    _record_checkpoint(db, row, row["revision"] + 1, "live." + event)


def _record_checkpoint(db, row, revision, event):
    db.execute("INSERT INTO coop_checkpoints(session, revision, event) VALUES (?, ?, ?)",
               (row["id"], revision, event))
    db.execute("UPDATE coop_sessions SET revision = ? WHERE id = ?", (revision, row["id"]))


def _saved(db, row, me, data):
    revision = _revision(data.get("revision"))
    previous = _saved_revisions(_members(db, row))[me]
    if revision <= previous:
        return
    if revision != row["revision"]:
        raise CoopError("coop_revision_conflict")
    if me == row["host"]:
        db.execute("UPDATE coop_sessions SET host_saved = ? WHERE id = ?", (revision, row["id"]))
    elif me == row["guest"]:
        db.execute("UPDATE coop_sessions SET guest_saved = ? WHERE id = ?", (revision, row["id"]))
    else:
        db.execute("UPDATE coop_members SET saved = ? WHERE session = ? AND player = ?", (revision, row["id"], me))


def _movement(db, row, me, data):
    if row["game"] not in LIVE_GAMES or me not in (row["host"], row["guest"]) or row["joined"] != 1:
        raise CoopError("coop_movement_unsupported")
    peer_id = row["guest"] if me == row["host"] else row["host"]
    sequence = data.get("sequence")
    if type(sequence) is not int or not 1 <= sequence <= 2**53 - 1:
        raise CoopError("invalid")
    pose = data.get("pose")
    if pose is None:
        values = (None,) * 5
    else:
        if not isinstance(pose, dict):
            raise CoopError("invalid")
        limits = {
            "zone": (2, 614), "x": (0, (0x2000 << 16) - 1),
            "height": (-(0x2000 << 16), (0x2000 << 16) - 1),
            "z": (0, (0x2000 << 16) - 1), "facing": (0, 3),
        }
        values = tuple(pose.get(key) for key in limits)
        if any(type(value) is not int or not low <= value <= high
               for value, (low, high) in zip(values, limits.values())):
            raise CoopError("invalid")
    now = time.time()
    db.execute("""
        INSERT INTO coop_positions(session, player, sequence, received, zone, x, height, z, facing)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(session, player) DO UPDATE SET sequence = excluded.sequence, received = excluded.received,
            zone = excluded.zone, x = excluded.x, height = excluded.height, z = excluded.z, facing = excluded.facing
        WHERE excluded.sequence > coop_positions.sequence
    """, (row["id"], me, sequence, now, *values))
    local = db.execute("SELECT zone, sequence, received FROM coop_positions WHERE session = ? AND player = ?",
                       (row["id"], me)).fetchone()
    peer = db.execute("""
        SELECT zone, x, height, z, facing, sequence FROM coop_positions
        WHERE session = ? AND player = ? AND zone = ? AND received BETWEEN ? AND ?
    """, (row["id"], peer_id, local["zone"], now - 3, now)).fetchone() if 0 <= now - local["received"] <= 3 else None
    return {"sequence": local["sequence"], "peer": dict(peer) if peer else None}


class TransportPackets:
    def __init__(self):
        self.slots = OrderedDict()
        self.streams = {}
        self.pairs = {}
        self.lock = Lock()

    def pair_cached(self, db, me, session):
        _match(session, r"[a-f0-9]{32}", "unknown_coop_session")
        key = session, me
        now = time.monotonic()
        with self.lock:
            cached = self.pairs.get(key)
            if cached and cached[0] > now:
                return cached[1]
            self.pairs.pop(key, None)
        peer = self.pair(db, me, session)
        with self.lock:
            self.pairs[key] = (time.monotonic() + 1, peer)
        return peer

    @staticmethod
    def _candidates(data):
        if not isinstance(data, list) or len(data) > 3:
            raise CoopError("invalid")
        candidates = []
        for value in data:
            if not isinstance(value, list) or len(value) != 2 or not isinstance(value[0], str):
                raise CoopError("invalid")
            address, port = value
            try:
                address = ipaddress.IPv4Address(address)
            except ValueError as error:
                raise CoopError("invalid") from error
            if address.is_unspecified or address.is_multicast or address.is_link_local or address.is_reserved:
                raise CoopError("invalid")
            if type(port) is not int or not 1024 <= port <= 65535:
                raise CoopError("invalid")
            candidates.append((str(address), port))
        return candidates

    @staticmethod
    def pair(db, me, session):
        session = _match(session, r"[a-f0-9]{32}", "unknown_coop_session")
        link = db.execute("SELECT * FROM coop_links WHERE id = ?", (session,)).fetchone()
        row = _find(db, link["session"] if link else session, me)
        if row["closed"] or not valid_game(row["game"]):
            raise CoopError("coop_session_inactive")
        for entry in _links(db, row, _members(db, row), me):
            if entry["id"] == session:
                return entry["peer"]
        raise CoopError("coop_session_inactive")

    @classmethod
    def status(cls, data):
        if not isinstance(data, dict) or type(data.get("direct")) is not bool:
            raise CoopError("invalid")
        return cls._candidates(data.get("candidates")), data["direct"]

    def _expire(self, now):
        while self.slots and next(iter(self.slots.values()))[0] < now - 1.5:
            self.slots.popitem(last=False)

    def subscribe(self, session, me, peer, stream):
        key = session, me
        previous = self.streams.get(key)
        if previous is None and len(self.streams) >= 2048:
            raise CoopError("limit")
        if previous is not None:
            previous[1].disconnect()
        self.streams[key] = peer, stream
        self._expire(time.monotonic())
        _, _, candidates, direct = self.slots.get((session, peer), (0, None, [], False))
        stream.offer(None, candidates, direct)

    def unsubscribe(self, session, me, stream):
        with self.lock:
            key = session, me
            current = self.streams.get(key)
            if current is not None and current[1] is stream:
                del self.streams[key]
                self.slots.pop(key, None)

    def disconnect(self, *, session=None, friends=None, player=None):
        with self.lock:
            for key, (_, peer) in list(self.pairs.items()):
                active, me = key
                if active == session or (friends is not None and {me, peer} == friends) or player in (me, peer):
                    del self.pairs[key]
            sessions = set()
            for key, (peer, stream) in list(self.streams.items()):
                active, me = key
                if active == session or (friends is not None and {me, peer} == friends) or player in (me, peer):
                    sessions.add(active)
                    del self.streams[key]
                    self.slots.pop(key, None)
                    stream.disconnect()
            for key in list(self.slots):
                if key[0] == session or key[0] in sessions or key[1] == player or (friends and key[1] in friends):
                    del self.slots[key]

    def publish(self, session, me, peer, frame, candidates, direct, *, source=None):
        key = session, me
        other = session, peer
        with self.lock:
            if source is not None and self.streams.get(key) != (peer, source):
                raise CoopError("coop_session_inactive")
            now = time.monotonic()
            self._expire(now)
            if len(self.slots) >= 2048 and key not in self.slots:
                self.slots.popitem(last=False)
            self.slots[key] = (now, frame, candidates, direct)
            self.slots.move_to_end(key)
            if listener := self.streams.get(other):
                listener[1].offer(frame, candidates, direct)
            if source is None:
                _, packet, endpoints, connected = self.slots.get(other, (0, None, [], False))
                return {"packet": packet.hex() if packet else None, "candidates": endpoints, "direct": connected}

    def exchange(self, db, me, data):
        session = data.get("session")
        peer = self.pair_cached(db, me, session)
        packet = data.get("packet")
        if packet is not None:
            packet = bytes.fromhex(_match(packet, r"[a-f0-9]{106}"))
        candidates, direct = self.status(data)
        return self.publish(session, me, peer, packet, candidates, direct)

def request(db, me, action, data):
    if action == "coop_list":
        rows = db.execute(
            """SELECT * FROM coop_sessions WHERE closed = 0 AND
               (host = ? OR guest = ? OR id IN (SELECT session FROM coop_members WHERE player = ?))
               ORDER BY rowid DESC LIMIT 100""",
            (me, me, me),
        )
        return {"sessions": [_view(db, row, me) for row in rows
                             if any(player == me for player, *_ in _members(db, row))]}
    if action == "coop_create":
        return {"session": _create(db, me, data)}

    session = _match(data.get("session"), r"[a-f0-9]{32}", "unknown_coop_session")
    if action in coop_trade_store.ACTIONS:
        peer = _match(data.get("peer"), r"[0-9A-F]{16}", "invalid_code")
        row = db.execute("SELECT * FROM coop_sessions WHERE id = ?", (session,)).fetchone()
        if peer == me:
            raise CoopError("coop_trade_unavailable")
        active = _saved_revisions(_members(db, row)) if row is not None else {}
        allowed = (row is not None and not row["closed"] and valid_game(row["game"])
                   and me in active and peer in active and not is_blocked(db, me, peer))
        return coop_trade_store.request(db, session, me, peer, action, data, CoopError, can_trade=allowed)
    row = _find(db, session, me)
    if action == "coop_state":
        return {"session": _view(db, row, me)}
    if row["closed"]:
        raise CoopError("coop_session_closed")
    members = _members(db, row)
    saved = _saved_revisions(members)
    if action == "coop_soul_rules":
        if not _steers(db, row, members, me) or not valid_game(row["game"]):
            raise CoopError("forbidden")
        coop_soul_link.set_rules(db, session, data.get("rules"), CoopError)
        return {"session": _view(db, row, me)}
    if action == "coop_soul_plan":
        if me != row["host"] or not valid_game(row["game"]):
            raise CoopError("forbidden")
        coop_soul_link.plan(db, session)
        return {"session": _view(db, row, me)}
    if action in coop_soul_link.ACTIONS:
        if not valid_game(row["game"]) or not 2 <= len(members) <= coop_soul_link.MAX_PLAYERS:
            raise CoopError("coop_soul_duo")
        return coop_soul_link.request(db, session, me, saved, action, data, CoopError)
    if action == "coop_close":
        has_extra = db.execute("SELECT 1 FROM coop_members WHERE session = ?", (session,)).fetchone()
        if me != row["host"] and (has_extra or me != row["guest"]):
            if me in saved and saved[me] != row["revision"]:
                raise CoopError("coop_save_pending")
            if me == row["guest"]:
                db.execute("UPDATE coop_sessions SET joined = -1, guest_saved = 0 WHERE id = ?", (session,))
            else:
                db.execute("DELETE FROM coop_members WHERE session = ? AND player = ?", (session, me))
            return {"session": None}
        if _joined(members) and min(saved.values()) != row["revision"]:
            raise CoopError("coop_save_pending")
        db.execute("UPDATE coop_sessions SET closed = 1, closed_at = ? WHERE id = ?", (time.time(), session))
    elif action == "coop_invite":
        _invite(db, row, me, data)
    elif action == "coop_kick":
        _kick(db, row, me, data)
    elif action == "coop_join":
        if me == row["host"]:
            raise CoopError("unknown_coop_session")
        if data.get("game") != row["game"] or data.get("rom") != row["rom"]:
            raise CoopError("coop_incompatible_rom")
        if me == row["guest"]:
            db.execute("UPDATE coop_sessions SET joined = 1 WHERE id = ?", (session,))
        else:
            db.execute("UPDATE coop_members SET joined = 1 WHERE session = ? AND player = ?", (session, me))
        _connect_member(db, _find(db, session, me), me)
    else:
        if me not in saved or not _joined(members):
            raise CoopError("coop_guest_pending")
        elif action == "coop_checkpoint":
            _checkpoint(db, row, data)
        elif action == "coop_live_win":
            _live_win(db, row, data)
        elif action == "coop_saved":
            _saved(db, row, me, data)
        elif action == "coop_move":
            return _movement(db, row, me, data)
    return {"session": _view(db, _find(db, session, me), me)}

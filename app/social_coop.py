from collections import OrderedDict
import ipaddress
import re
import secrets
from threading import Lock
import time

from social_messages import is_friend
from social_progress import valid_game


ACTIONS = frozenset({
    "coop_create", "coop_list", "coop_join", "coop_state",
    "coop_checkpoint", "coop_saved", "coop_close", "coop_move", "coop_live_win",
})

LIVE_GAMES = frozenset({"POKEMON B2", "POKEMON W2"})
LIVE_WINS = ("aspertia.gym.pedro", "aspertia.gym.serena", "aspertia.gym.cheren")


def install(db):
    db.executescript("""
        CREATE TABLE IF NOT EXISTS coop_sessions (
            id TEXT PRIMARY KEY, host TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            guest TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            game TEXT NOT NULL, rom TEXT NOT NULL, nonce TEXT NOT NULL,
            joined INTEGER NOT NULL DEFAULT 0, closed INTEGER NOT NULL DEFAULT 0,
            revision INTEGER NOT NULL DEFAULT 0,
            host_saved INTEGER NOT NULL DEFAULT 0, guest_saved INTEGER NOT NULL DEFAULT 0,
            UNIQUE(host, nonce), CHECK(host <> guest)
        );
        CREATE INDEX IF NOT EXISTS coop_sessions_guest ON coop_sessions(guest);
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


def _view(db, row):
    latest = db.execute(
        "SELECT event FROM coop_checkpoints WHERE session = ? AND revision = ?",
        (row["id"], row["revision"]),
    ).fetchone()
    return {
        "id": row["id"], "host": row["host"], "guest": row["guest"],
        "game": row["game"], "rom": row["rom"], "joined": bool(row["joined"]),
        "closed": bool(row["closed"]), "revision": row["revision"], "automatic_transport": True,
        "checkpoint": latest["event"] if latest else None,
        "live_wins": _live_wins(db, row),
        "saved": {row["host"]: row["host_saved"], row["guest"]: row["guest_saved"]},
        "confirmed": min(row["host_saved"], row["guest_saved"]),
    }


def _live_wins(db, row):
    return [entry["event"][5:] for entry in db.execute(
        "SELECT event FROM coop_checkpoints WHERE session = ? AND event GLOB 'live.*' ORDER BY revision",
        (row["id"],),
    )]


def _find(db, session, me):
    row = db.execute("SELECT * FROM coop_sessions WHERE id = ?", (session,)).fetchone()
    if row is None or me not in (row["host"], row["guest"]) or not is_friend(db, row["host"], row["guest"]):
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
        return _view(db, existing)
    session = secrets.token_hex(16)
    db.execute("INSERT INTO coop_sessions(id, host, guest, game, rom, nonce) VALUES (?, ?, ?, ?, ?, ?)",
               (session, me, guest, game, rom, nonce))
    return _view(db, _find(db, session, me))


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
    if min(row["host_saved"], row["guest_saved"]) != row["revision"]:
        raise CoopError("coop_save_pending")
    _record_checkpoint(db, row, revision, event)


def _live_win(db, row, data):
    event = data.get("event")
    if row["game"] not in LIVE_GAMES or event not in LIVE_WINS:
        raise CoopError("coop_story_unsupported")
    wins = _live_wins(db, row)
    if event in wins:
        return
    if not wins and min(row["host_saved"], row["guest_saved"]) != row["revision"]:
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
    previous = row["host_saved"] if me == row["host"] else row["guest_saved"]
    if revision <= previous:
        return
    if revision != row["revision"]:
        raise CoopError("coop_revision_conflict")
    if me == row["host"]:
        db.execute("UPDATE coop_sessions SET host_saved = ? WHERE id = ?", (revision, row["id"]))
    else:
        db.execute("UPDATE coop_sessions SET guest_saved = ? WHERE id = ?", (revision, row["id"]))


def _movement(db, row, me, data):
    if row["game"] not in LIVE_GAMES:
        raise CoopError("coop_movement_unsupported")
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
        WHERE session = ? AND player <> ? AND zone = ? AND received BETWEEN ? AND ?
    """, (row["id"], me, local["zone"], now - 3, now)).fetchone() if 0 <= now - local["received"] <= 3 else None
    return {"sequence": local["sequence"], "peer": dict(peer) if peer else None}


class TransportPackets:
    def __init__(self):
        self.slots = OrderedDict()
        self.streams = {}
        self.lock = Lock()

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
        row = _find(db, session, me)
        if row["closed"] or not row["joined"] or row["game"] not in LIVE_GAMES:
            raise CoopError("coop_session_inactive")
        return row["guest"] if me == row["host"] else row["host"]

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

    def disconnect(self, *, session=None, friends=None):
        with self.lock:
            for key, (peer, stream) in list(self.streams.items()):
                active, me = key
                if active == session or (friends is not None and {me, peer} == friends):
                    del self.streams[key]
                    self.slots.pop(key, None)
                    stream.disconnect()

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
        peer = self.pair(db, me, session)
        packet = data.get("packet")
        if packet is not None:
            packet = bytes.fromhex(_match(packet, r"[a-f0-9]{106}"))
        candidates, direct = self.status(data)
        return self.publish(session, me, peer, packet, candidates, direct)

def request(db, me, action, data):
    if action == "coop_list":
        rows = db.execute(
            "SELECT * FROM coop_sessions WHERE (host = ? OR guest = ?) AND closed = 0 ORDER BY rowid DESC LIMIT 100",
            (me, me),
        )
        return {"sessions": [_view(db, row) for row in rows
                             if is_friend(db, row["host"], row["guest"])]}
    if action == "coop_create":
        return {"session": _create(db, me, data)}

    session = _match(data.get("session"), r"[a-f0-9]{32}", "unknown_coop_session")
    row = _find(db, session, me)
    if action == "coop_state":
        return {"session": _view(db, row)}
    if action == "coop_close":
        if row["joined"] and min(row["host_saved"], row["guest_saved"]) != row["revision"]:
            raise CoopError("coop_save_pending")
        db.execute("UPDATE coop_sessions SET closed = 1 WHERE id = ?", (session,))
    else:
        if row["closed"]:
            raise CoopError("coop_session_closed")
        if action == "coop_join":
            if me != row["guest"]:
                raise CoopError("unknown_coop_session")
            if data.get("game") != row["game"] or data.get("rom") != row["rom"]:
                raise CoopError("coop_incompatible_rom")
            db.execute("UPDATE coop_sessions SET joined = 1 WHERE id = ?", (session,))
        elif not row["joined"]:
            raise CoopError("coop_guest_pending")
        elif action == "coop_checkpoint":
            _checkpoint(db, row, data)
        elif action == "coop_live_win":
            _live_win(db, row, data)
        elif action == "coop_saved":
            _saved(db, row, me, data)
        elif action == "coop_move":
            return _movement(db, row, me, data)
    return {"session": _view(db, _find(db, session, me))}

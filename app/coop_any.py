import threading
import time
import zlib

from coop_direct import POSITION_LIMIT


GENS = {
    "GOLD": 2, "SILVER": 2, "CRYSTAL": 2,
    "RUBY": 3, "SAPPHIRE": 3, "EMERALD": 3, "FIRERED": 3, "LEAFGREEN": 3,
    "POKEMON D": 4, "POKEMON P": 4, "POKEMON PL": 4, "POKEMON HG": 4, "POKEMON SS": 4,
    "POKEMON B": 5, "POKEMON W": 5, "POKEMON B2": 5, "POKEMON W2": 5,
    "POKEMON X": 6, "POKEMON Y": 6, "POKEMON OR": 6, "POKEMON AS": 6,
    "POKEMON S": 7, "POKEMON M": 7, "POKEMON US": 7, "POKEMON UM": 7,
}
TILE_LIMIT = POSITION_LIMIT >> 16


def gen_of(game):
    return GENS.get(game)


def map_code(game, map_key):
    if map_key is None:
        return None
    return zlib.crc32(f"{game}:{map_key!r}".encode())


def encode_pose(code, x, y, look=0, face=0, gait=0):
    if code is None or not (isinstance(x, int) and isinstance(y, int)) or not (0 <= x < TILE_LIMIT and 0 <= y < TILE_LIMIT):
        return None
    look = int(look or 0) & 0xFFFF
    extra = (int(face or 0) & 7) | (int(gait or 0) & 7) << 3
    return {"zone": 2 + code % 600, "x": x << 16 | look, "height": (code >> 10) % POSITION_LIMIT, "z": y << 16 | extra,
            "facing": 0}


def code_key(code):
    return None if code is None else (2 + code % 600, (code >> 10) % POSITION_LIMIT)


def decode_pose(pose):
    if not isinstance(pose, dict):
        return None
    return (pose["zone"], pose["height"]), pose["x"] >> 16, pose["z"] >> 16


def decode_look(pose):
    if not isinstance(pose, dict):
        return 0, 0, 0
    return pose["x"] & 0xFFFF, pose["z"] & 7, (pose["z"] >> 3) & 7


def same_map(code, pose):
    decoded = decode_pose(pose)
    return decoded is not None and code is not None and decoded[0] == code_key(code)


class GenericCoop:
    def __init__(self, client, session, state, direct, read_place, battling, spectator=None, soul=None, links=None):
        self.client, self.session = client, session
        self.links = links
        self.direct, self.read_place, self.battling = direct, read_place, battling
        self.spectator, self.soul = spectator, soul
        self.members = state.get("members") or {}
        self.partners = []
        self.lock = threading.Lock()
        self.closed = False
        self.sequence = time.time_ns() // 1000
        self.next_state = 0.0
        self.code = None
        self.place = None

    def _state(self, now):
        if now < self.next_state:
            return
        self.next_state = now + 1.5
        state = self.client.coop_request("coop_state", session=self.session)["session"]
        if state.get("closed"):
            raise RuntimeError("coop_session_closed")
        self.members = state.get("members") or {}
        if "links" in state:
            self.direct.configure(state)
        if self.soul is not None:
            self.soul.pulse(state)

    def step(self, now):
        self._state(now)
        place = self.read_place()
        code, pose = None, None
        if place is not None:
            code = place[0]
            pose = encode_pose(code, place[1], place[2], *(place[3] if len(place) > 3 and place[3] else ()))
        self.code = code
        self.place = place
        self.sequence += 1
        watching = self.spectator.watched_peer() if self.spectator is not None else None
        peers = self.direct.exchange(self.sequence, pose, battle=bool(self.battling()), watching=watching)
        raw = getattr(self.direct, "raw_peers", None)
        raw = raw() if raw is not None and pose is not None else {}
        offsets = {}
        if raw and self.links is not None and place is not None:
            try:
                offsets = self.links(place) or {}
            except Exception:
                offsets = {}
        partners = []
        for row in self.direct.live_players():
            remote = peers.get(row["peer"])
            here = same_map(code, remote)
            x = y = None
            look = face = gait = 0
            if here:
                _, x, y = decode_pose(remote)
                look, face, gait = decode_look(remote)
            else:
                other = raw.get(row["peer"])
                decoded = decode_pose(other)
                if decoded is not None and decoded[0] in offsets:
                    dx, dy = offsets[decoded[0]]
                    here, x, y = True, decoded[1] + dx, decoded[2] + dy
                    look, face, gait = decode_look(other)
            member = self.members.get(row["peer"]) or {}
            partners.append({"peer": row["peer"], "nickname": row["nickname"], "here": here, "x": x, "y": y,
                             "battle": row["battle"], "color": member.get("nameColor"),
                             "look": look, "face": face, "gait": gait})
        with self.lock:
            self.partners = partners
        if self.spectator is not None:
            self.spectator.sync(now, self.spectator.battle())
            self.spectator.live_players = self.direct.live_players()
            self.spectator.live_battles = self.direct.live_battles()

    def snapshot(self):
        with self.lock:
            return list(self.partners)

    def close(self):
        self.closed = True
        for part in (self.spectator, self.soul, self.direct):
            if part is not None:
                try:
                    part.close()
                except Exception:
                    pass

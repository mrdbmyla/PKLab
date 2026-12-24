import copy
import glob
import gzip
import json
import os
import random
import shutil
import struct
import sys
import tempfile
import time as real_time
import types
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
OUT = os.path.join(ROOT, "rust", "crates", "pklab-live", "tests", "data", "live_ctr.json.gz")

import app
import azahar_reader as az
import capture
import ctr_maps
import engine
import tracker

CLOCK = [0.0]
LOCAL = types.SimpleNamespace(tm_mon=7, tm_hour=13)
fake_time = types.SimpleNamespace(time=lambda: CLOCK[0], monotonic=lambda: CLOCK[0], localtime=lambda *_a: LOCAL,
                                  strftime=app.time.strftime, sleep=lambda _s: None)
TITLES = {game["key"]: title for title, game in az.GAMES.items()}
CODE = (0x300000, 0x80000)
LOST = [0]


def covered(start, end, spans):
    return any(a < end and start < b for a, b in spans)


class Memory:
    def __init__(self, segments):
        self.segments = [(at, bytearray(data)) for at, data in segments]
        self.title = None
        self.free()

    def free(self):
        self.denied, self.locked, self.mute = [], [], []

    def close(self):
        pass

    def title_ids(self):
        return [] if self.title is None else [self.title]

    def find(self, at, size):
        for start, data in self.segments:
            if start <= at and at + size <= start + len(data):
                return data, at - start
        return None

    def read(self, at, size):
        found = self.find(at, size)
        if found is None or covered(at, at + size, self.denied):
            return None
        data, start = found
        return bytes(data[start:start + size])

    def write(self, at, raw):
        found = self.find(at, len(raw))
        if found is None or covered(at, at + len(raw), self.locked):
            return False
        if not covered(at, at + len(raw), self.mute):
            data, start = found
            data[start:start + len(raw)] = raw
        return True

    def put(self, at, raw):
        data, start = self.find(at, len(raw))
        data[start:start + len(raw)] = raw

    def crc(self):
        out = 0
        for _, data in self.segments:
            out = zlib.crc32(data, out)
        return out


def load_image(path):
    raw = open(path, "rb").read()
    mark, title, count = struct.unpack_from("<4sQI", raw)
    assert mark == b"PKCT"
    at, out = 16 + 8 * count, []
    for i in range(count):
        address, size = struct.unpack_from("<II", raw, 16 + 8 * i)
        out.append((address, raw[at:at + size]))
        at += size
    return title, out


def blank(key):
    game = az.GAMES[TITLES[key]]
    low = game["battle"][0]
    save = min(game["money"], game["me"], game["pos"][0] if low < 0x30000000 else game["me"], *(p[0] for p in game["pockets"].values())) & ~0xFFF
    end = max(game["dex"][0] + 0x200, game["repel"][0], game["money"], game.get("clock", 0)) + 0x2000 & ~0xFFF
    party = game["party"] & ~0xFFF
    out = [(CODE[0], CODE[1]), (low, 0x80000), (save, end - save), (party, 0x2000)]
    if low >= 0x30000000 and game["pos"][0] > low + 0x80000:
        out.append((game["pos"][0] & ~0xFFF, 0x1000))
    return sorted(out)


def fake_map(key, zone, shift):
    if zone % 11 == 0:
        raise ValueError("carte")
    if zone % 7 == 0:
        return None
    return {"name": f"{key}:{zone}:{shift}", "displayName": "" if zone % 5 == 0 else f"Zone {zone % 6}",
            "width": 25.5 if zone % 2 else None, "height": 15.0, "soulArea": zone, "cave": zone % 4 == 0}


def echo(gen, _rom, key, species, level, hp, hpmax, status, balls, owned, env):
    if species % 17 == 0:
        raise ValueError("x")
    if species % 13 == 0:
        return None
    lead = env["lead"] and [env["lead"]["species"], env["lead"]["level"], env["lead"]["gender"]]
    return {"balls": [b for b in balls or [] if b[1] % 2],
            "args": [gen, key, species, level, hp, hpmax, status, None if owned is None else sorted(owned), env["turns"], env["form"],
                     env["gender"], lead, env.get("cave"), env["night"]]}


def position(reader):
    try:
        return POSITION(reader)
    except (ValueError, OverflowError):
        LOST[0] += 1
        return {"zone": struct.unpack("<H", reader.rpc.read(reader.game["pos"][0], 2))[0]}


POSITION = az.AzaharReader.position


def install(folder, memory):
    app.time = tracker.time = az.time = ctr_maps.time = fake_time
    az.AzaharReader.position = position
    az.Rpc = lambda *_a: memory
    app._azahar_port = lambda: 0
    app.TRACKER = tracker.Tracker(folder, app.TRACKER.name_of)
    app.GEN3_RAW_PATH = os.path.join(folder, "raw.json")
    app.EXP_ALL_PATH, app._EXP_ALL_CACHE = os.path.join(folder, "expall.json"), None
    app._bridge_file = lambda path: path
    app.CURRENT_ENGINE_KEY, app.CURRENT_EMULATOR_PROC, app.ROM_SIDE_PATH = "azahar", None, None
    app.CURRENT_ROM_PATH = "C:\\jeux\\un.3ds"
    ctr_maps.clock_shift.clear()
    ctr_maps.get_zone_bundle = lambda key, zone: fake_map(key, zone, ctr_maps.clock_shift.get(key))
    capture.where_met = lambda *_a: None
    capture.is_night = lambda _gen, hour, month: [hour, month]
    capture.modern_odds = echo


def plain(mon):
    return {**mon, "ot": list(mon["ot"]), "moves": mon.get("moves"), "pp": mon.get("pp"), "stages": mon.get("stages"), "active": mon.get("active")}


def keep_exp(reader):
    if reader.exp_synced:
        reader.patch_exp_code(True)
    else:
        reader.exp_synced = reader.set_exp_all(True)[0]
    return reader.exp_synced


def act(state, name):
    reader = state.ctr
    if name in ("exp?", "keep"):
        if reader is None or name == "keep" and state.ctr_game_key is None:
            return None
        return reader.exp_all() if name == "exp?" else keep_exp(reader)
    return list(app.give_cheat_item(name))


def play(case, folder, images):
    if case["image"]:
        _, segments = images[case["image"]]
    else:
        segments = [(at, bytes(size)) for at, size in case["segments"]]
    memory = Memory(segments)
    install(folder, memory)
    state = app.State()
    app.STATE = state
    logs, shots = [], []
    state.log = logs.append
    engine.SHINY_THRESHOLD = 8
    engine.TYPE_OVERRIDE = {int(k): tuple(v) for k, v in case["types"].items()}
    party, opponents = az.AzaharReader.party, az.AzaharReader.opponents

    def seen_party(reader):
        found = party(reader)
        shots[:] = [found, None]
        return found

    def seen_opponents(reader, mine, now):
        shots[1] = opponents(reader, mine, now)
        return shots[1]
    az.AzaharReader.party, az.AzaharReader.opponents = seen_party, seen_opponents
    wanted = []
    try:
        for step in case["steps"]:
            kind = step[0]
            if kind == "w":
                for at, data in step[1]:
                    memory.put(at, bytes.fromhex(data))
            elif kind == "image":
                memory.segments = [(at, bytearray(data)) for at, data in images[step[1]][1]]
            elif kind == "title":
                memory.title = step[1]
            elif kind in ("denied", "locked", "mute"):
                setattr(memory, kind, step[1])
            elif kind == "forget":
                state.request_redetect()
            elif kind == "act":
                wanted.append([act(state, step[1]), memory.crc()])
            else:
                CLOCK[0] = step[1]
                state.last_output_json, logs[:], shots[:] = None, [], []
                state.tick_once_azahar()
                out, pos, reader = state.last_output_json, state.minimap_pos, state.ctr
                seen = None
                if shots and shots[0] is not None:
                    owned, place = reader.owned(), reader.position()
                    seen = [[plain(m) for m in shots[0]], [plain(m) for m in shots[1]], reader.is_wild(shots[1]) if shots[1] else None,
                            place and place["zone"], reader.balls(), None if owned is None else sorted(owned), reader.clock_shift()]
                wanted.append([out and out.decode("utf-8"), list(logs), pos and [pos["x"], pos["y"], pos["mapGroup"], pos["mapNum"]],
                               copy.deepcopy(seen), state.ctr_game_key])
        wanted.append([app.TRACKER.battles(app.CURRENT_ROM_PATH), app.TRACKER.get(app.CURRENT_ROM_PATH)])
        return json.loads(json.dumps(wanted))
    finally:
        az.AzaharReader.party, az.AzaharReader.opponents = party, opponents


def run(case, images):
    folder = tempfile.mkdtemp(prefix="pklab_ctr_")
    try:
        return dict(case, wanted=play(case, folder, images))
    finally:
        shutil.rmtree(folder, ignore_errors=True)


class Mon:
    def __init__(self, rng, gen, owner):
        self.owner = owner if rng.random() < 0.9 else (rng.getrandbits(16), rng.getrandbits(16))
        self.ec, self.pid = rng.getrandbits(32), rng.getrandbits(32)
        if rng.random() < 0.1:
            self.pid = (self.pid & 0xFFFF0000) | ((self.pid >> 16) ^ self.owner[0] ^ self.owner[1] ^ rng.randrange(20)) & 0xFFFF
        self.species = rng.choice([rng.randrange(1, 722 if gen == 6 else 808), 25, 81, 133, 479, 493])
        self.form, self.sex = rng.choice([0, 0, 0, 1, 2, 5]), rng.randrange(4)
        self.level, self.most = rng.randrange(1, 101), rng.choice([1, 12, 40, 200, 700, 999])
        self.hp = rng.randrange(1, self.most + 1)
        self.status = rng.choice([0, 0, 0, 1, 2, 3, 4, 5, 6])
        self.ability, self.nature = rng.choice([1, 2, 4, 4, 0, 7]), rng.choice([rng.randrange(25), rng.randrange(25), 30])
        self.evs, self.ivs = bytes(rng.randrange(256) for _ in range(6)), rng.getrandbits(32)
        self.stages, self.turns = [0] * 7, [0] * 5
        self.teach(rng)

    def teach(self, rng):
        count = rng.randrange(1, 5)
        self.moves = [rng.randrange(1, 729) for _ in range(count)] + [0] * (4 - count)
        self.limits = [rng.randrange(1, 65) if m else 0 for m in self.moves]
        self.pp = [rng.randrange(0, x + 1) for x in self.limits]
        self.ups = [rng.randrange(4) for _ in self.moves]

    def raw(self):
        pk = bytearray(232)
        struct.pack_into("<I", pk, 0, self.ec)
        struct.pack_into("<H", pk, 8, self.species)
        struct.pack_into("<HH", pk, 0x0C, *self.owner)
        pk[0x15] = self.ability
        struct.pack_into("<I", pk, 0x18, self.pid)
        pk[0x1C], pk[0x1D], pk[0x1E:0x24] = self.nature, self.form << 3 | self.sex << 1, self.evs
        struct.pack_into("<4H", pk, 0x5A, *self.moves)
        pk[0x62:0x66], pk[0x66:0x6A] = bytes(self.pp), bytes(self.ups)
        struct.pack_into("<I", pk, 0x74, self.ivs)
        stats = bytearray(28)
        stats[0], stats[4] = self.status, self.level & 0xFF
        struct.pack_into("<HH", stats, 8, self.hp, self.most)
        return az.encrypt_pk6(pk).ljust(0x158, b"\0") + az._xor(bytes(stats), az._keys(self.ec, 14))

    def head(self, holder, new):
        size = 0x240 if new else 0x150
        out = bytearray(size)
        struct.pack_into("<IIIHHH", out, 0, holder, 0, 7, self.species, self.most, self.hp)
        for i, turns in enumerate(self.turns):
            struct.pack_into("<I", out, 0x28 + 8 * i if new else 0x20 + 4 * i, turns)
        at = 0x1FC if new else 0x116
        for i, (move, pp, most) in enumerate(zip(self.moves, self.pp, self.limits)):
            struct.pack_into("<HBBHH", out, at + 14 * i, move, pp, most, 0, move)
        a, b, c, d, e, f, g = (v + 6 for v in self.stages)
        at = 0x1EA if new else 0x104
        out[at:at + 7] = bytes((a, b, d, e, c, f, g))
        return bytes(out)


class World:
    def __init__(self, rng, key, memory, real):
        self.rng, self.key, self.memory = rng, key, memory
        self.game = az.GAMES[TITLES[key]]
        self.low, self.high = self.game["battle"]
        self.new = self.low >= 0x30000000
        self.gen = 7 if self.new else 6
        self.owner = (rng.getrandbits(16), rng.getrandbits(16) | 1)
        if real:
            self.owner = struct.unpack("<HH", memory.read(self.game["me"], 4))
        self.party = [Mon(rng, self.gen, self.owner) for _ in range(rng.randrange(1, 7))]
        self.zone, self.table = rng.randrange(1, 300), self.low + (0x404 if self.new else 0xB284)
        self.bag, self.money = [(4, 5), (1, 1), (50, 2)], rng.choice([0, 1234, 9999999])
        self.repel, self.flag = 0, rng.choice([0, self.game["expall"][1], 0xFF])
        self.shift = rng.choice([None, 0, 3600 * 12 + 5, 3600 * 30, 3600 * 49])
        self.dex = bytearray(rng.randbytes((self.game["dex"][2] + 7) // 8))
        for mon in self.party:
            if rng.random() < 0.8:
                self.own(mon.species)
        self.code = rng.choice([0, 0, 0x4000, None])
        self.share = rng.random() < 0.5
        self.stop()
        self.cache = {}

    def own(self, species):
        if species <= self.game["dex"][2]:
            self.dex[(species - 1) >> 3] |= 1 << ((species - 1) & 7)

    def start(self):
        rng = self.rng
        self.wild = rng.random() < 0.5
        self.style = rng.choice([0, 0, 0, 1, 1, 2, 3, 4, 5] if not self.new else [0, 0, 0, 1, 2, 3, 4])
        count = rng.choice([1, 1, 2, 5]) if self.wild else rng.randrange(1, 7)
        self.foes = [[Mon(rng, self.gen, self.owner if self.wild else (77, 88)) for _ in range(count)]]
        for mon in self.foes[0]:
            mon.owner = self.owner if self.wild else mon.owner
        self.mine = [list(self.party[:6])]
        if rng.random() < 0.15:
            self.mine.append([Mon(rng, self.gen, (5, 6)) for _ in range(rng.randrange(1, 4))])
        if rng.random() < 0.15:
            self.foes.append([Mon(rng, self.gen, (7, 9)) for _ in range(rng.randrange(1, 4))])
        if rng.random() < 0.3:
            self.table = rng.randrange(self.low + 0x100, self.low + 0x8000, 4)

    def stop(self):
        self.mine, self.foes, self.style, self.wild = [], [], 0, False

    def words(self, slots):
        return b"".join(struct.pack("<I", i | q << 10 | 0x40000000) if self.new else struct.pack("<HH", i, q) for i, q in slots)

    def render(self):
        g, out = self.game, []
        for i in range(6):
            raw = bytes(0x174)
            if i < len(self.party):
                raw = self.party[i].raw()
            out.append((g["party"] + 0x1E4 * i, raw))
        out.append((g["me"], struct.pack("<HH", *self.owner)))
        out.append((g["pos"][0], struct.pack("<H", self.zone)))
        out.append((g["money"], struct.pack("<I", self.money)))
        out.append((g["expall"][0], bytes([self.flag, 1, 2, 3]) if g["expall"][0] != g["money"] else b""))
        out.append((g["repel"][0], struct.pack("<H", self.repel)))
        out.append((g["pockets"][1][0], self.words(self.bag).ljust(4 * 40, b"\0")))
        out.append((g["pockets"][50][0], self.words([(17, 3), (50, 990)][:len(self.bag) % 3]).ljust(4 * 10, b"\0")))
        out.append((g["keyitems"][0], self.words([(2, 1), (216 if self.share else 217, 1)])))
        out.append((g["dex"][0] + g["dex"][1], bytes(self.dex)))
        if g.get("clock"):
            mark = b"\0\0\0\0" if self.shift is None else b"\x11\x09\x11\x20"
            out.append((g["clock"] - 0x48, mark))
            out.append((g["clock"], struct.pack("<Q", self.shift or 0)))
        teams = [self.mine[0] if self.mine else [], self.foes[0] if self.foes else [],
                 self.mine[1] if len(self.mine) > 1 else [], self.foes[1] if len(self.foes) > 1 else []]
        i, words = 0, []
        for team in teams:
            spots = []
            for mon in team:
                heads, holder, stored = self.low + 0x9000 + 0x240 * i, self.low + 0x40000 + 16 * i, self.low + 0x50000 + 0x400 * i
                if not self.new:
                    heads += 0x4000
                spots.append(heads)
                out += [(heads, mon.head(holder, self.new)), (holder, struct.pack("<II", 1, stored)), (stored, mon.raw())]
                i += 1
            words += spots + [0] * (6 - len(spots)) + [len(spots)]
        setup = self.low + 0x7F000
        if self.new:
            out += [(self.table - 4, struct.pack("<I", setup - 0x100)), (setup - 0xF4, struct.pack("<I", setup))]
        else:
            out.append((self.table - 0x7C, struct.pack("<I", setup)))
        out += [(setup, bytes((2, self.style))), (self.table, struct.pack("<28I", *words))]
        if self.code is not None:
            code = bytes.fromhex("d810a0e3010203eb000050e30102c405010203") + b"\x0a"
            out.append((g["expcode"] + self.code, code))
            self.code = None
        writes = []
        for at, data in out:
            if data and self.memory.read(at, len(data)) != data:
                self.memory.put(at, data)
                writes.append([at, data.hex()])
        return writes

    def turn(self):
        rng, roll = self.rng, self.rng.random()
        if not self.foes:
            if roll < 0.2:
                self.zone = rng.randrange(0, 400)
            elif roll < 0.65:
                self.start()
            elif roll < 0.75:
                self.bag = [(rng.choice([1, 2, 3, 4, 17, 492, 500, 576, 851, 900]), rng.choice([1, 5, 30, 999, 1000])) for _ in range(rng.choice([0, 1, 3, 38]))]
            elif roll < 0.78 and len(self.party) > 1:
                self.party.pop()
            elif roll < 0.80:
                self.party = []
            elif roll < 0.88 and len(self.party) < 6:
                self.party.append(Mon(rng, self.gen, self.owner))
            elif roll < 0.92:
                self.money, self.share, self.flag = rng.choice([5, 9999999, 10000000]), rng.random() < 0.5, rng.choice([0, 1, 8, 255])
            elif roll < 0.95:
                self.shift = rng.choice([None, 7200, 3600 * 13])
            elif self.party:
                rng.choice(self.party).status = rng.randrange(6)
            return
        sides = self.mine + self.foes
        mon = rng.choice([m for team in sides for m in team] or [None])
        if mon is None:
            self.stop()
        elif roll < 0.35:
            mon.hp = max(0, mon.hp - rng.randrange(1, max(1, mon.most) + 1) // rng.choice([1, 3, 6]))
            k = rng.randrange(4)
            mon.pp[k] = max(0, mon.pp[k] - 1)
        elif roll < 0.50:
            mon.turns = [0] * 5
            mon.turns[rng.randrange(5)] = rng.choice([0, 1, 2, 0x301, 0x502, 0x19, 0x29, 0x7F1, 8])
            if rng.random() < 0.2:
                mon.turns[rng.randrange(5)] = 1
        elif roll < 0.60:
            mon.stages[rng.randrange(7)] = rng.randrange(-6, 7)
        elif roll < 0.72:
            rng.shuffle(rng.choice(sides))
        elif roll < 0.77 and len(self.foes[0]) < 6:
            self.foes[0].insert(1, Mon(rng, self.gen, self.owner if self.wild else (77, 88)))
            self.foes[0][1].owner = self.foes[0][0].owner
        elif roll < 0.81:
            mon.teach(rng)
        elif roll < 0.84:
            mon.level = min(100, mon.level + 1)
            mon.most = min(999, mon.most + 7)
        elif roll < 0.87:
            setattr(mon, rng.choice(["most", "hp", "level", "species"]), rng.choice([0, 1, 101, 808]))
        elif roll < 0.95:
            self.stop()
        else:
            self.style = rng.randrange(6)


ACTS = ["heal", "exp_share", "exp_share", "exp?", "keep", "master_ball", "rare_candy", "money", "repel"]


def ticks(rng, now, steps, most=3):
    for _ in range(rng.randrange(1, most + 1)):
        now += rng.choice([0.0625, 0.25, 0.5, 1.0, 1.0, 1.5, 3.5])
        steps.append(["tick", round(now, 4)])
    return now


def places(memory, key):
    game = az.GAMES[TITLES[key]]
    low, high = game["battle"]
    rows = [(game["party"], 0x1E4 * 6), (low, 0x10000), (low, high - low), (game["me"], 4), (game["money"], 4), (game["expall"][0], 4),
            (game["pos"][0], 2), (game["dex"][0], 200), (game["expcode"], 20)]
    if game.get("clock"):
        rows.append((game["clock"] - 0x48, 0x50))
    reader = az.AzaharReader.__new__(az.AzaharReader)
    reader.rpc, reader.game = memory, game
    table = reader._find_table(low, high)
    if table:
        rows += [(table, 0x70)] * 3 + [(table - (4 if low >= 0x30000000 else 0x7C), 4)]
        for word in struct.unpack("<28I", memory.read(table, 0x70)):
            if low <= word < high:
                rows.append((word, 0x50))
                holder = memory.read(word, 4)
                holder = struct.unpack("<I", holder)[0] if holder else 0
                stored = memory.read(holder + 4, 4)
                if stored:
                    rows += [(holder, 8), (struct.unpack("<I", stored)[0], 0x174)]
    return rows


def spoil(rng, memory, key):
    writes, undo = [], []
    rows = places(memory, key)
    for _ in range(rng.choice([1, 1, 2, 8, 60])):
        at, span = rng.choice(rows)
        at, size = at + rng.randrange(span) & rng.choice([~0, ~1, ~3, ~3]), rng.choice([1, 2, 4, 4, 32])
        if memory.find(at, size) is None:
            continue
        near = rng.choice(rows)[0]
        value = rng.choice([bytes(size), b"\xff" * size, rng.randbytes(size), struct.pack("<I", near)[:size], struct.pack("<I", rng.randrange(9))[:size]])
        undo.append([at, memory.read(at, len(value)).hex()])
        memory.put(at, value)
        writes.append([at, value.hex()])
    return writes, undo[::-1]


def refused(rng, memory, key):
    at, span = rng.choice(places(memory, key))
    size = rng.choice([1, 4, 0x1000, 0x40000])
    start = at + rng.randrange(span)
    return [[start, start + size]]


def restore(memory, undo):
    for at, data in undo:
        memory.put(at, bytes.fromhex(data))


def kept(memory, key):
    game = az.GAMES[TITLES[key]]
    spans = [(game["party"], 0x1E4 * 6 - 0x70), (game["money"], 4), (game["repel"][0], 2), (game["expall"][0], 4), (game["expcode"], 20),
             (game["expcode"] + 0x4000, 20)]
    spans += [(p[0], 4 * p[1]) for p in game["pockets"].values()]
    return ["w", [[at, raw.hex()] for at, size in spans if (raw := memory.read(at, size))]]


def acts(rng, memory, key, steps, now):
    if rng.random() < 0.25:
        steps.append([rng.choice(["denied", "locked", "mute"]), refused(rng, memory, key)])
    for _ in range(rng.randrange(1, 5)):
        steps.append(["act", rng.choice(ACTS)])
        if rng.random() < 0.4:
            now = ticks(rng, now, steps, 1)
    steps += [["denied", []], ["locked", []], ["mute", []], kept(memory, key)]
    return now


def trouble(rng, memory, key, steps, now):
    if rng.random() < 0.3:
        steps.append(["denied", refused(rng, memory, key) + refused(rng, memory, key)])
        now = ticks(rng, now, steps, 4)
        steps.append(["denied", []])
    else:
        writes, undo = spoil(rng, memory, key)
        steps.append(["w", writes])
        now = ticks(rng, now, steps, 5)
        restore(memory, undo)
        steps.append(["w", undo])
    return ticks(rng, now, steps)


def settings(rng, key, image, segments, steps):
    changed = {str(rng.randrange(1, 808)): [rng.randrange(1, 19), rng.choice([None, rng.randrange(1, 19)])] for _ in range(rng.choice([0, 0, 40]))}
    return {"key": key, "image": image, "segments": segments, "types": changed, "steps": steps}


def played(rng, key, length, image=None, images=None):
    segments = [[at, size] for at, size in blank(key)] if not image else []
    memory = Memory(images[image][1] if image else [(at, bytes(size)) for at, size in segments])
    title = TITLES[key]
    steps, now = [["title", rng.choice([title, title, title | 0x80000000 | rng.randrange(256) << 24])]], 1000.0
    now = ticks(rng, now, steps)
    world = World(rng, key, memory, bool(image))
    steps.append(["w", world.render()])
    now = ticks(rng, now, steps)
    for _ in range(length):
        world.turn()
        writes = world.render()
        if writes:
            steps.append(["w", writes])
        now, roll = ticks(rng, now, steps), rng.random()
        if roll < 0.12:
            now = trouble(rng, memory, key, steps, now)
        elif roll < 0.25:
            now = acts(rng, memory, key, steps, now)
        elif roll < 0.26:
            steps.append(["forget"])
        elif roll < 0.27:
            steps += [["title", rng.choice([None, 1, TITLES[rng.choice(list(TITLES))]])], ["forget"]]
            now = ticks(rng, now, steps, 2)
            steps += [["title", title], ["forget"]]
    return settings(rng, key, image, segments, steps)


def recorded(rng, key, names, images, length, order):
    steps, now = [["title", images[names[0]][0]]], 1000.0
    for i in range(length):
        name = names[i % len(names)] if order else rng.choice(names)
        memory = Memory(images[name][1])
        steps.append(["image", name])
        now = ticks(rng, now, steps, 4)
        if rng.random() < 0.4:
            now = trouble(rng, memory, key, steps, now)
        if rng.random() < 0.3:
            now = acts(rng, memory, key, steps, now)
    return settings(rng, key, names[0], [], steps)


def hurt(rng, key, name, images):
    steps, now = [["title", images[name][0]]], 1000.0
    memory = Memory(images[name][1])
    now = ticks(rng, now, steps, 2)
    game = az.GAMES[TITLES[key]]
    new = game["battle"][0] >= 0x30000000
    reader = az.AzaharReader.__new__(az.AzaharReader)
    reader.rpc, reader.game = memory, game
    table = reader._find_table(*game["battle"])
    if table:
        spots = [w for i, w in enumerate(struct.unpack("<28I", memory.read(table, 0x70))) if w and i % 7 != 6]
        for kind in range(5):
            for turns in (1, 3, 0x201, 0x702, 0x19, 0x39):
                spot, at = rng.choice(spots), 0x28 + 8 * kind if new else 0x20 + 4 * kind
                steps += [["w", [[spot + at, struct.pack("<I", turns).hex()]]], ["tick", now := now + 1], ["w", [[spot + at, "00000000"]]]]
    for slot in range(6):
        at = game["party"] + 0x1E4 * slot
        raw = memory.read(at, 0x174)
        ec = struct.unpack_from("<I", raw)[0]
        for status in (rng.randrange(1, 6), rng.randrange(256)):
            stats = bytearray(az._xor(raw[0x158:], az._keys(ec, 14)))
            stats[0] = status
            steps += [["w", [[at + 0x158, az._xor(bytes(stats), az._keys(ec, 14)).hex()]]], ["tick", now := now + 1]]
        steps.append(["w", [[at + 0x158, raw[0x158:].hex()]]])
    return settings(rng, key, name, [], steps)


def noise(rng, key, length):
    segments = [[at, size] for at, size in blank(key)]
    memory = Memory([(at, bytes(size)) for at, size in segments])
    steps, now = [["title", TITLES[key]]], 1000.0
    for _ in range(length):
        writes = []
        for at, span in places(memory, key):
            size = min(span, 0x3000)
            if memory.find(at, size):
                words = [rng.choice([0, 1, 2, at + 4 * rng.randrange(size), rng.getrandbits(32), rng.getrandbits(10)]) for _ in range(size // 4)]
                writes.append([at & ~3, struct.pack(f"<{len(words)}I", *words).hex()])
        if rng.random() < 0.5:
            game = az.GAMES[TITLES[key]]
            for slot in range(rng.randrange(1, 7)):
                writes.append([game["party"] + 0x1E4 * slot, Mon(rng, 6, (1, 2)).raw().hex()])
        steps.append(["w", writes])
        now = ticks(rng, now, steps)
        steps.append(["act", rng.choice(ACTS)])
    return settings(rng, key, None, segments, steps)


def main():
    args = dict(arg.split("=", 1) for arg in sys.argv[1:])
    out, seed = args.get("out", OUT), int(args.get("seed", 67))
    rng = random.Random(seed)
    amount, length = int(args.get("cas", 8)), int(args.get("pas", 14))
    images, groups = {}, {}
    for pattern in filter(None, args.get("images", "").split(";")):
        for path in sorted(glob.glob(pattern, recursive=True)):
            images[path] = load_image(path)
            groups.setdefault(az.GAMES[images[path][0]]["key"], []).append(path)
    cases, start, keys = [], real_time.time(), list(TITLES)
    if images:
        for key, names in groups.items():
            cases += [run(recorded(rng, key, names, images, length, args.get("ordre") and i == 0), images) for i in range(int(args.get("suites", 2)))]
            if args.get("statuts"):
                cases += [run(hurt(rng, key, name, images), images) for name in names]
            cases += [run(played(rng, key, length, rng.choice(names), images), images) for _ in range(amount)]
    else:
        cases = [run(noise(rng, keys[i % len(keys)], length) if args.get("hasard") else played(rng, keys[i % len(keys)], length), images) for i in range(amount)]
    with open(out, "wb") as f:
        f.write(gzip.compress(json.dumps({"cases": cases}, ensure_ascii=False, separators=(",", ":")).encode("utf-8"), 9, mtime=0))
    shown = [row for case in cases for row in case["wanted"][:-1] if len(row) == 5]
    seen = [row[3] for row in shown if row[3]]
    foes, party = [m for row in seen for m in row[1]], [m for row in seen for m in row[0]]
    texts = [row[0] for row in shown if row[0]]
    count = lambda part: sum(part in text for text in texts)
    done = [row for case in cases for row in case["wanted"][:-1] if len(row) == 2]
    print(len(cases), "cas,", len(shown), "lectures,", len(seen), "réussies,", os.path.getsize(out), "octets,", round(real_time.time() - start), "s")
    print("combats", sum(bool(r[1]) for r in seen), "sauvages", count('"battleType": "wild"'), "dresseurs", count('"battleType": "trainer"'),
          "en jeu", sum(bool(m["active"]) for m in foes), "stades", sum(bool(m["stages"] and any(m["stages"])) for m in foes),
          "statuts", sum(bool(m["status"]) for m in foes), "statuts équipe", sum(bool(m["status"]) for m in party), "attaques", sum(bool(m["moves"]) for m in foes),
          "captures", count('"catch": {'), "banc", count('"foeBench": [{'), "horloge", sum(r[6] is not None for r in seen),
          "journaux", sum(len(r[1]) for r in shown), "actes", len(done), "réussis", sum(isinstance(r[0], list) and r[0][0] for r in done), "positions neutralisées", LOST[0])
    refusals = sorted({r[0][1] for r in done if isinstance(r[0], list) and r[0][1]})
    print("refus", refusals)


if __name__ == "__main__":
    main()

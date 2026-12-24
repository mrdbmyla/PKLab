import copy
import glob
import gzip
import json
import os
import random
import re
import shutil
import struct
import sys
import tempfile
import time as real_time
import types
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
OUT = os.path.join(ROOT, "rust", "crates", "pklab-live", "tests", "data", "live_nds.json.gz")

import app
import capture
import engine
import gen4_maps
import gen5_maps
import nds_reader as nds
import save_editor as SE
import tracker
from games import GAMES

BASE, SIZE, HOST = nds.NDS_RAM, nds.NDS_RAM_SIZE, 0x7FF000000000
CLOCK = [0.0]
LOCAL = types.SimpleNamespace(tm_mon=7, tm_hour=13)
fake_time = types.SimpleNamespace(time=lambda: CLOCK[0], monotonic=lambda: CLOCK[0], localtime=lambda *_a: LOCAL,
                                  strftime=app.time.strftime, sleep=lambda _s: None)
KEYS = ["POKEMON D", "POKEMON P", "POKEMON PL", "POKEMON HG", "POKEMON SS", "POKEMON B", "POKEMON W", "POKEMON B2", "POKEMON W2"]


class Pm:
    base_address = HOST

    def __init__(self, ram):
        self.ram = ram

    def _at(self, address, size):
        at = address - HOST
        if at < 0 or at + size > SIZE:
            raise OSError("lecture hors de la RAM")
        return at

    def read_bytes(self, address, size):
        at = self._at(address, size)
        return bytes(self.ram[at:at + size])

    def read_uint(self, address):
        return struct.unpack("<I", self.read_bytes(address, 4))[0]

    def read_ushort(self, address):
        return struct.unpack("<H", self.read_bytes(address, 2))[0]

    def write_bytes(self, address, data, size):
        at = self._at(address, size)
        self.ram[at:at + size] = data[:size]

    def write_uint(self, address, value):
        self.write_bytes(address, struct.pack("<I", value), 4)

    def write_ushort(self, address, value):
        self.write_bytes(address, struct.pack("<H", value), 2)


class Mem:
    def __init__(self, ram):
        self.pm = Pm(ram)

    def _big_readable_regions(self):
        return [(HOST, SIZE)]


def fake_map(key, zone, month):
    if zone % 11 == 0:
        raise ValueError("carte")
    if zone % 7 == 0:
        return None
    out = {"name": f"{key}:{zone}:{month}", "displayName": "" if zone % 5 == 0 else f"Zone {zone % 6}",
           "width": 400 if zone % 2 else None, "height": 900, "soulArea": zone, "cave": zone % 4 == 0}
    if zone % 3 == 0:
        out["originX"], out["originY"] = 32, 64
    return out


def echo(gen, _rom, key, species, level, hp, hpmax, status, balls, owned, env):
    if species % 17 == 0:
        raise ValueError("x")
    if species % 13 == 0:
        return None
    lead = env["lead"] and [env["lead"]["species"], env["lead"]["level"]]
    return {"balls": [b for b in balls or [] if b[1] % 2],
            "args": [gen, key, species, level, hp, hpmax, status, None if owned is None else sorted(owned), env["turns"], env["form"],
                     lead, env.get("cave"), env["night"]]}


def fake_trainer(key, candidates, species):
    if any(s % 19 == 0 for s in species):
        raise ValueError("dresseur")
    if len(candidates) % 2 == 0:
        return None
    tid, cls = candidates[0]
    return {"id": tid, "name": f"{key} {tid} {len(candidates)}", "cls": f"{cls} {sum(species)}"}


def install(folder):
    app.time = tracker.time = nds.time = fake_time
    app.TRACKER = tracker.Tracker(folder, app.TRACKER.name_of)
    app.GEN3_RAW_PATH = os.path.join(folder, "raw.json")
    app._bridge_file = lambda path: path
    app.CURRENT_ENGINE_KEY, app.CURRENT_EMULATOR_PROC, app.ROM_SIDE_PATH = "melonds", None, None
    app.CURRENT_ROM_PATH = "C:\\jeux\\un.nds"
    app.rom_scan_dirs = lambda: ()
    gen5_maps.get_zone_bundle = lambda key, zone, month=None, **_k: fake_map(key, zone, month)
    gen4_maps.get_zone_bundle = lambda key, zone, **_k: fake_map(key, zone, None)
    gen5_maps.trainer_lookup = fake_trainer
    capture.modern_species = lambda *_a: None
    capture.where_met = lambda *_a: None
    capture.is_night = lambda _gen, hour, month: [hour, month]
    capture.modern_odds = echo


def encode_bank(lines):
    count = len(lines)
    table, body = b"", b""
    for units in lines:
        whole = units + [0xFFFF]
        keys = [0x3A5C] * len(whole)
        for j in range(len(whole) - 2, -1, -1):
            keys[j] = ((keys[j + 1] >> 3) | (keys[j + 1] << 13)) & 0xFFFF
        enc = [c ^ k for c, k in zip(whole, keys)]
        table += struct.pack("<IHH", 4 + 8 * count + len(body), len(enc), 0)
        body += struct.pack(f"<{len(enc)}H", *enc)
    return struct.pack("<HHIII", 1, count, len(table) + len(body) + 4, 0, 16) + struct.pack("<I", 0) + table + body


def message(text):
    out = []
    for part in re.split(r"(\{\w+\}|\n)", text):
        if part == "\n":
            out.append(0xFFFE)
        elif part.startswith("{"):
            kind = {"nom": 0x0102, "dresseur": 0x0101, "couleur": 0x0300, "vide": 0x0105}[part[1:-1]]
            out += [0xF000, kind, 0] if part == "{vide}" else [0xF000, kind, 1, 0]
        else:
            out += [ord(c) for c in part]
    return out


BANKS = {
    "fr": ["{dresseur} envoie\n{nom} !", "{dresseur} envoie {nom}\net {nom} !", "{dresseur} envoie {nom}, {nom}\net {nom} !",
           "En avant, {nom} !", "En avant, {nom} et {nom} !", "En avant, {nom}, {nom} et {nom} !", "{dresseur} remplace par {nom} !",
           "Que doit faire\n{nom} ?", "Que doit faire {dresseur}{vide} ?"],
    "en": ["{dresseur} sent out {nom}!", "{dresseur} sent out {nom} and {nom}!", "{dresseur} sent out {nom}, {nom} and {nom}!",
           "Go! {nom}!", "Go! {nom} and {nom}!", "Go! {nom}, {nom} and {nom}!", "{dresseur} is about to use {nom}.",
           "What will {nom} do?", "What will {dresseur} do?"],
}


def bank(lang):
    texts = BANKS[lang]
    lines = [message(f"ligne {i}") for i in range(14)] + [message(t) for t in texts[:7]]
    lines += [message("...") for _ in range(69 - 21)] + [message(t) for t in texts[7:]]
    return encode_bank(lines)


def banks_of(kind):
    if kind is None:
        return None
    if kind == "casse":
        return [bank("fr")[:900], bank("fr")]
    return [b"\0" * 8, encode_bank([message("a")] * 80), bank(kind)]


def use_texts(key, kind):
    gen5_maps._battle_texts.clear()
    gen5_maps._ROM_PATHS.update({k: None for k in gen5_maps._ROM_PATHS})
    if key in gen5_maps._ROM_PATHS and kind is not None:
        gen5_maps._ROM_PATHS[key] = __file__
        kept = gen4_maps._rom_file, gen4_maps._narc_files
        gen4_maps._rom_file, gen4_maps._narc_files = lambda *_a: b"", lambda _d: banks_of(kind)
        try:
            gen5_maps.battle_dialogue_patterns(key)
        finally:
            gen4_maps._rom_file, gen4_maps._narc_files = kept


def plain(mon):
    out = {k: v for k, v in mon.items() if k not in ("abilityId", "ppMaxMoves")}
    out["ot"] = list(mon["ot"])
    return dict(out, abilityId=mon["abilityId"], ppMaxMoves=mon.get("ppMaxMoves"), stages=mon.get("stages"),
                active=mon.get("active"), announced=mon.get("announced"))


def play(case, folder, images):
    install(folder)
    state = app.State()
    app.STATE = state
    logs = []
    state.log = logs.append
    engine.SHINY_THRESHOLD = case["shiny"]
    engine.TYPE_OVERRIDE = {int(k): tuple(v) for k, v in case["types"].items()}
    state.hack_mode = case["modern"]
    app._season5_choice = lambda _key: case["season"]
    use_texts(case["key"], case["texts"])
    ram = bytearray(images[case["image"]]) if case["image"] else bytearray(SIZE)
    mem = Mem(ram)
    state.mem = mem
    shots = []
    snapshot = nds.NdsReader.snapshot
    depth = [0]

    def watched(reader):
        depth[0] += 1
        try:
            found = snapshot(reader)
        finally:
            depth[0] -= 1
        if not depth[0]:
            shots.append(copy.deepcopy(found))
        return found
    nds.NdsReader.snapshot = watched
    wanted = []
    try:
        for step in case["steps"]:
            kind = step[0]
            if kind == "w":
                for at, data in step[1]:
                    data = bytes.fromhex(data)
                    ram[at:at + len(data)] = data
            elif kind == "image":
                ram[:] = images[step[1]]
            elif kind == "forget":
                state.request_redetect()
                state.mem = mem
            elif kind == "act":
                reader, party = state.nds, state.nds_party_addr
                name, on = step[1], step[2]
                try:
                    if reader is None or party is None:
                        shown = None
                    elif name == "exp":
                        shown = reader.exp_all(on, party)
                    elif name == "heal":
                        app._in_battle = lambda: False
                        app.read_gen3_raw = lambda: None
                        shown = list(app.heal_party())
                    else:
                        shown = list(app.give_cheat_item_nds(app.GEN5_CHEATS[name]))
                except OSError:
                    shown = "illisible"
                wanted.append([shown, zlib.crc32(ram)])
            else:
                CLOCK[0] = step[1]
                state.last_output_json, logs[:], shots[:] = None, [], []
                state.tick_once_nds()
                out, pos, reader = state.last_output_json, state.minimap_pos, state.nds
                seen = None
                if shots and shots[-1] is not None:
                    party_at, party, foes, fighting = shots[-1]
                    balls, owned = reader.catch_info(party_at)
                    seen = [party_at, [plain(m) for m in party], [plain(m) for m in foes], fighting, reader.is_wild(foes, party_at),
                            reader.read_location(party_at), reader.player_gender(party_at), balls, None if owned is None else sorted(owned),
                            [list(c) for c in reader.trainer_candidates()], state.game_clock and list(state.game_clock)]
                wanted.append([out and out.decode("utf-8"), list(logs), pos and [pos["x"], pos["y"], pos["mapGroup"], pos["mapNum"]], seen,
                               state.nds_game_key])
        wanted.append([app.TRACKER.battles(app.CURRENT_ROM_PATH), app.TRACKER.get(app.CURRENT_ROM_PATH)])
        return json.loads(json.dumps(wanted))
    finally:
        nds.NdsReader.snapshot = snapshot


def run(case, images):
    folder = tempfile.mkdtemp(prefix="pklab_nds_")
    try:
        return dict(case, wanted=play(case, folder, images))
    finally:
        shutil.rmtree(folder, ignore_errors=True)


def pick_moves(rng):
    count = rng.randrange(1, 5)
    moves = [rng.randrange(1, 468) for _ in range(count)] + [0] * (4 - count)
    most = [rng.randrange(1, 41) if m else 0 for m in moves]
    return moves, [rng.randrange(0, x + 1) for x in most], most


class Mon:
    def __init__(self, rng, gen, owner):
        self.gen = gen
        self.pid = rng.getrandbits(32) or 1
        self.owner = owner if rng.random() < 0.9 else (rng.getrandbits(16), rng.getrandbits(16))
        if rng.random() < 0.1:
            self.pid = (self.pid & 0xFFFF0000) | ((self.pid >> 16) ^ self.owner[0] ^ self.owner[1] ^ rng.randrange(20)) & 0xFFFF or 1
        self.species = rng.choice([rng.randrange(1, 494 if gen == 4 else 650), 25, 501, 81, 133])
        self.level = rng.randrange(1, 101)
        self.most = rng.choice([1, 12, 40, 200, 700])
        self.hp = rng.randrange(1, self.most + 1)
        self.status = rng.choice([0, 0, 0, 1, 2, 3, 4, 5]) if gen == 5 else rng.choice([0, 0, 0, 1, 3, 8, 16, 32, 64, 128])
        self.moves, self.pp, self.limits = pick_moves(rng)
        self.ability, self.nature, self.flags = rng.randrange(1, 165), rng.randrange(25), rng.randrange(4)
        self.evs, self.ivs = bytes(rng.randrange(256) for _ in range(6)), rng.getrandbits(32)
        self.name = rng.choice(["Pika", "Élé", "A", "Rex", ""])
        self.stages = [0] * 7
        self.wounds = [0] * 5
        self.sum = rng.random() < 0.97

    def raw(self, size):
        head = struct.pack("<IHH", self.pid, 0, 0)
        a, b, c, d = (bytearray(32) for _ in range(4))
        struct.pack_into("<HHHHI", a, 0, self.species, 0, *self.owner, 8000)
        a[12], a[13] = 70, self.ability
        a[0x10:0x16] = self.evs
        struct.pack_into("<4H", b, 0, *self.moves)
        b[8:12], b[12:16] = bytes(self.pp), bytes([1, 0, 3, 2])
        struct.pack_into("<I", b, 0x10, self.ivs)
        b[0x19], b[0x1A] = self.nature, self.flags & 1
        name = [ord(x) for x in self.name[:10]] + [0xFFFF] if self.gen == 5 else [0xFFFF]
        struct.pack_into(f"<{len(name)}H", c, 0, *name)
        extra = bytearray(size - 136)
        struct.pack_into("<IBBHH", extra, 0, self.status, self.level, 0, self.hp, self.most)
        blocks = dict(zip("ABCD", (a, b, c, d)))
        total = sum(sum(struct.unpack("<16H", blocks[k])) for k in "ABCD") & 0xFFFF
        head = struct.pack("<IHH", self.pid, 0, total if self.sum else total ^ 1)
        return SE.pk45_pack(head, blocks, extra)[:size]

    def fighter4(self):
        out = bytearray(0x70)
        struct.pack_into("<H", out, 0, self.species)
        struct.pack_into("<4H", out, 0x0C, *self.moves)
        out[0x19:0x20] = bytes(s + 6 for s in self.stages)
        out[0x2C:0x30] = bytes(self.pp)
        struct.pack_into("<iI", out, 0x4C, self.hp, self.most)
        struct.pack_into("<II", out, 0x68, self.pid, self.status)
        return out

    def fighter5(self, stored):
        out = bytearray(0x13C)
        struct.pack_into("<I", out, 0, stored)
        struct.pack_into("<HHH", out, 0xC, self.species, self.most, self.hp)
        struct.pack_into("<5I", out, 0x20, *self.wounds)
        s = [x + 6 for x in self.stages]
        out[0xFC:0x103] = bytes([s[0], s[1], s[3], s[4], s[2], s[5], s[6]])
        for k, (m, pp, most) in enumerate(zip(self.moves, self.pp, self.limits)):
            struct.pack_into("<HBBHH", out, 0x104 + 14 * k, m, pp, most, 0, m)
        return out


class World:
    def __init__(self, rng, key, ram, real):
        self.rng, self.key, self.game = rng, key, GAMES[key]
        self.gen, self.size = self.game["gen"], self.game["slot_size"]
        self.ram, self.pending = ram, []
        self.owner = (rng.getrandbits(16), rng.getrandbits(16))
        self.french = rng.random() < 0.7
        self.party = [Mon(rng, self.gen, self.owner) for _ in range(rng.randrange(1, 7))]
        self.foes, self.wild, self.style, self.partner = [], True, 0, []
        self.active, self.mine = [], [0]
        self.zone, self.x, self.y = rng.randrange(2, self.game["zone_count"]), rng.randrange(900), rng.randrange(900)
        self.money, self.bag = rng.randrange(1, 999999), [(1, 5), (4, 10)]
        self.month, self.hour, self.minute = rng.randrange(1, 13), rng.randrange(24), 0
        self.text, self.trainers = None, []
        self.alias = {}
        self.shift = 4 * rng.randrange(-300, 300) if rng.random() < 0.5 and not real else 0
        self.save = BASE + 0x27F000 + 4 * rng.randrange(64)
        if self.gen == 4:
            self.root = self.game["pointer_addr"] + self.shift
            if real:
                found = nds.NdsReader.locate(Mem(ram), (HOST, key))
                self.root = found.ptr_addr
                self.save = struct.unpack_from("<I", ram, self.root - BASE)[0]
                self.month = None
        else:
            self.root = self.game["addrs"]["player"] + self.shift
            if real:
                self.month = None
        self.battle = BASE + (0x300000 if self.gen == 4 else 0x2A0000)
        if not real:
            self.put(nds.TITLE_NDS, key.encode().ljust(12, b"\0") + b"IRA" + (b"F" if self.french else b"O"))
        self.code()

    def put(self, address, data):
        at = address - BASE
        data = bytes(data)
        if at < 0 or at + len(data) > SIZE or self.ram[at:at + len(data)] == data:
            return
        self.ram[at:at + len(data)] = data
        self.pending.append([at, data.hex()])

    def code(self):
        rng = self.rng
        if self.gen == 4:
            sites = [b"\x32\x28\x02\xd1\x00\x98\x40\x1c\x00\x90", b"\x06\x21\x00\x22\x06\x1c1234\x00\x04\x00\x0c\x01\x21\x05\x225678\x33\x28\x11\xd0",
                     b"\x33\x28\x06\xd1\x05\x98\xa0\x30"]
        else:
            sites = [b"\xd8\x28\x02\xd1\x78\x1c\x00\x04\x07\x0c", b"\x30\x1c1234\xd8\x28\x02\xd1\x0c\x20\x60\x43\x2f\x50"]
        at = nds.EXP_REGION[0] + 0x90000 + rng.randrange(0x1000)
        for site in sites:
            if rng.random() < 0.97:
                self.put(at, site)
            if rng.random() < 0.02:
                self.put(at + 0x400, site)
            at += 0x100 + rng.randrange(64)

    def party_at(self):
        return self.save + self.game["player_offset"] if self.gen == 4 else self.root

    def field(self, name):
        if self.gen == 4:
            off = self.game["live_offsets"].get(name)
        else:
            off = self.game["addrs"].get(name)
            off = off and off - self.game["addrs"]["player"]
        return None if off is None else self.party_at() + off

    def team(self, at, mons):
        self.put(at - 4, struct.pack("<I", len(mons)))
        for i in range(6):
            self.put(at + i * self.size, mons[i].raw(self.size) if i < len(mons) else bytes(self.size))

    def render(self):
        party = self.party_at()
        if self.gen == 4:
            self.put(self.root, struct.pack("<I", self.save))
        self.team(party, self.party)
        self.put(self.field("money"), struct.pack("<I", self.money))
        if self.gen == 4:
            self.put(self.field("money") - 4, struct.pack("<HH", *self.owner))
            self.put(self.field("money") + 4, bytes([self.rng.choice([0, 1])]))
        else:
            self.put(party + 0x619, bytes([self.rng.choice([0, 1])]))
        pocket = self.field("bag_balls") or self.field("bag_items")
        for i, slot in enumerate(self.bag + [(0, 0)]):
            self.put(pocket + 4 * i, struct.pack("<HH", *slot))
        dex, skip, last = nds.DEX_REL[self.key]
        bits = bytearray((last + 7) // 8)
        for mon in self.party[:5]:
            if mon.species <= last:
                bits[mon.species - 1 >> 3] |= 1 << (mon.species - 1 & 7)
        self.put(party + dex, struct.pack("<I", 0xBEEFCAFE))
        self.put(party + dex + skip, bits)
        place = self.game["location_offsets"]
        for name, value in (("zone", self.zone), ("x", self.x), ("y", self.y)):
            self.put(party + place[name], struct.pack("<H", value))
        if self.month:
            head = struct.pack("<7I", 26, self.month, 24, 4, self.hour, self.minute, 30)
            self.put(BASE + 0x3F0000, head + struct.pack("<4I", 26, self.month, 24, 4))
        (self.battle4 if self.gen == 4 else self.battle5)(party)
        out, self.pending = self.pending, []
        return out

    def battle4(self, party):
        g, foes_at = self.game, self.battle + self.game["enemy_sub_offset"]
        self.put(self.save + g["battle_flag_offset"], struct.pack("<I", 1 if self.foes else 0))
        self.put(self.save + g["enemy_ptr_offset"], struct.pack("<I", self.battle if self.foes else 0))
        if not self.foes:
            return
        other = self.battle + 0x4000
        kind = (0 if self.wild else 1) | (8 if self.partner else 0)
        self.put(self.battle, struct.pack("<5I", kind, 0, foes_at - 8, 0, other if self.partner else 0))
        self.team(foes_at, self.foes)
        self.team(other + 8, self.partner)
        live = [self.foes[i] for i in self.active if i < len(self.foes)] + self.partner[:1]
        live += [self.party[i] for i in self.mine if i < len(self.party)]
        for i in range(4):
            self.put(self.battle + 0x9000 + 0xC0 * i, live[i].fighter4() if i < len(live) else bytes(0x70))

    def battle5(self, party):
        g = self.game
        foes_at = party + g["addrs"]["trainer"] - g["addrs"]["player"]
        if "battle_flag_addr" in g:
            self.put(g["battle_flag_addr"], struct.pack("<I", 1 if self.foes else self.rng.choice([0, 0, 0, 7])))
        self.team(foes_at, self.foes)
        wild = party + g["addrs"]["wild"] - g["addrs"]["player"]
        self.put(wild, self.foes[0].raw(self.size) if self.foes and self.wild else bytes(self.size))
        table, style = (0x38F80, 0x76978) if self.key in ("POKEMON B2", "POKEMON W2") else (0x34E84, 0x71944)
        groups = bytearray(6 * 0x1C)
        if self.foes:
            sides = ([(self.party, party, self.mine), (self.foes, foes_at, self.active)])
            many = self.style >= 4
            for side, (mons, at, inside) in enumerate(sides):
                for n, i in enumerate(inside[:3]):
                    if i >= len(mons):
                        continue
                    stored = at + i * self.size
                    if (side, i) in self.alias:
                        stored = self.battle + 0x8000 + 0x200 * (6 * side + i)
                        self.put(stored, mons[i].raw(self.size))
                    fighter = self.battle + 0x400 * side + 0x140 * n
                    self.put(fighter, mons[i].fighter5(stored))
                    group = 2 * n + side if many else side
                    struct.pack_into("<I", groups, group * 0x1C + (0 if many else 4 * n), fighter)
                    struct.pack_into("<I", groups, group * 0x1C + 0x18, 1)
            if many and self.style == 5:
                for group in range(4):
                    struct.pack_into("<I", groups, group * 0x1C + 0x18, 1)
        self.put(party + table, groups)
        self.put(party + style, bytes([self.style if self.style < 4 else 1]))
        core, words = self.battle + 0x20010, self.battle + 0x21000
        if self.text is None:
            self.put(core, bytes(12))
        else:
            self.put(core, nds.BATTLE_VIEW5)
            self.put(core + 0xC4, struct.pack("<I", words))
            units = self.text + [0xFFFF]
            self.put(words, struct.pack("<HHI", 0x300, len(self.text), 0xB6F8D2EC) + struct.pack(f"<{len(units)}H", *units))
        for i in range(3):
            at = BASE + 0x2C0000 + 0x100 * i
            if i < len(self.trainers):
                tid, cls = self.trainers[i]
                self.put(at, b"btl_setup.c\0" + bytes(4) + struct.pack("<6I", tid, cls, 7, 0, 0, at + 0x80))
                self.put(at + 0x84, struct.pack("<I", 0xB6F8D2EC))
            else:
                self.put(at, bytes(12))

    def start(self):
        rng = self.rng
        self.wild = rng.random() < 0.5
        owner = self.owner if self.wild else (rng.getrandbits(16), rng.getrandbits(16))
        count = rng.choice([1, 1, 1, 2]) if self.wild and self.gen == 5 else 1 if self.wild else rng.randrange(1, 7)
        self.foes = [Mon(rng, self.gen, owner) for _ in range(count)]
        for mon in self.foes:
            mon.owner = owner
            mon.hp = mon.most
        self.style = rng.choice([0, 0, 0, 1, 2, 3, 4, 4, 5])
        self.partner = []
        if self.gen == 4 and rng.random() < 0.2:
            self.partner = [Mon(rng, 4, owner)]
        width = 1 if self.style == 0 else 2 if self.style in (1, 4, 5) else 3
        self.active = list(range(min(width, len(self.foes))))
        alive = [i for i, m in enumerate(self.party) if m.hp]
        self.mine = (alive or [0])[:width]
        self.alias = {(s, i) for s in (0, 1) for i in range(6) if rng.random() < 0.3}
        self.trainers = [(rng.randrange(1, 800), rng.randrange(200)) for _ in range(rng.randrange(0, 4))]
        for mon in self.party + self.foes:
            mon.stages, mon.wounds = [0] * 7, [0] * 5
        self.text = None

    def stop(self):
        self.foes, self.partner, self.active, self.text = [], [], [], None

    def speak(self):
        rng = self.rng
        name = lambda: (rng.choice([m.name, (engine.SPECIES.get(m.species) or ('?',))[0]]) if (m := rng.choice(self.foes)) else "") or "Rien"
        lang = rng.choice(["fr", "en"])
        text = rng.choice(BANKS[lang])
        text = re.sub(r"\{nom\}", lambda _m: rng.choice(["", "", "un ", "a ", "une "]) + name(), text).replace("{dresseur}", "Topdresseur Léo").replace("{vide}", "")
        if rng.random() < 0.3:
            text = rng.choice([f"{name()} est envoyé par Léo !", f"Un {name()} et une {name()} sont envoyés par Léo !",
                               f"{name()} va être envoyé par Léo.", "Que doit faire Rex ?", "", "Il ne se passe rien."])
        self.text = [0xFFFE if c == "\n" else ord(c) for c in text]
        if rng.random() < 0.2:
            self.text[1:1] = [0xF000, 0x0200, 2, 65, 66]
        if rng.random() < 0.03:
            self.text += [0xF000, 1]

    def turn(self):
        rng, roll = self.rng, self.rng.random()
        self.minute = (self.minute + 1) % 60
        if not self.foes:
            if roll < 0.35:
                self.x, self.y = max(0, self.x + rng.choice([-1, 0, 1])), max(0, self.y + rng.choice([-1, 0, 1]))
            elif roll < 0.45:
                self.zone, self.x = rng.randrange(0, self.game["zone_count"] + 2), rng.randrange(900)
            elif roll < 0.75:
                self.start()
            elif roll < 0.80 and self.month:
                self.month, self.hour = rng.randrange(1, 13), rng.randrange(24)
            elif roll < 0.85:
                self.bag = [(rng.choice([1, 2, 3, 4, 17, 492, 500, 576]), rng.choice([1, 5, 30, 999])) for _ in range(rng.randrange(0, 5))]
                self.bag = [slot for slot in self.bag if slot[0] != 576] or self.bag[:0]
            elif roll < 0.88 and len(self.party) > 1:
                self.party.pop()
            elif roll < 0.90:
                self.party = []
            elif roll < 0.95 and len(self.party) < 6:
                self.party.append(Mon(rng, self.gen, self.owner))
            elif self.party:
                rng.choice(self.party).status = rng.randrange(6) if self.gen == 5 else rng.choice([0, 8, 64])
            return
        live = [self.foes[i] for i in self.active if i < len(self.foes)] + [self.party[i] for i in self.mine if i < len(self.party)] + self.partner
        mon = rng.choice(live) if live else None
        if roll < 0.35 and mon:
            mon.hp = max(0, mon.hp - rng.randrange(1, max(1, mon.most) + 1) // rng.choice([1, 3, 6]))
            k = rng.randrange(4)
            mon.pp[k] = max(0, mon.pp[k] - 1)
        elif roll < 0.45 and mon:
            mon.wounds = [rng.choice([0, 0, 1, 2, 0x19, 0x800]) for _ in range(5)]
            mon.status = rng.randrange(6) if self.gen == 5 else rng.choice([0, 1, 8, 16, 32, 64, 136])
        elif roll < 0.52 and mon:
            mon.stages[rng.randrange(7)] = rng.randrange(-6, 7)
        elif roll < 0.67 and self.gen == 5:
            self.speak()
        elif roll < 0.70:
            self.text = None
        elif roll < 0.80:
            alive = [i for i, m in enumerate(self.foes) if m.hp]
            rng.shuffle(alive)
            self.active = alive[:max(1, len(self.active))]
        elif roll < 0.86:
            alive = [i for i, m in enumerate(self.party) if m.hp]
            rng.shuffle(alive)
            self.mine = alive[:max(1, len(self.mine))]
        elif roll < 0.89 and mon:
            mon.moves, mon.pp, mon.limits = pick_moves(rng)
        elif roll < 0.96:
            self.stop()
        elif mon:
            name = rng.choice(["most", "hp", "level", "species"])
            setattr(mon, name, rng.choice([0, 1, 200 if name == "level" else 650]))


def settings(rng, key, image, steps):
    types_ = {str(rng.randrange(1, 650)): [rng.randrange(1, 18), rng.choice([None, rng.randrange(1, 18)])] for _ in range(rng.choice([0, 0, 40]))}
    return {"key": key, "image": image, "shiny": rng.choice([8, 8, 0x10000, 64]), "types": types_, "modern": rng.random() < 0.2,
            "season": rng.choice([None, None, 0, 3]), "texts": rng.choice([None, "fr", "en", "casse"]) if GAMES[key]["gen"] == 5 else None, "steps": steps}


def ticks(rng, now, steps, most=3):
    for _ in range(rng.randrange(1, most + 1)):
        now += rng.choice([0.125, 0.25, 0.5, 1.0, 1.0, 1.5, 3.5])
        steps.append(["tick", round(now, 3)])
    return now


def spoil(rng, ram, world):
    party = world.party_at() if world else BASE + rng.randrange(SIZE)
    near = [party - 4, party + rng.randrange(0xDC * 6), party + (world.game["addrs"]["trainer"] - world.game["addrs"]["player"] if world and world.gen == 5
                                                                 else 0) - 4 + rng.randrange(0x500)]
    if world:
        near += [world.root, world.battle + rng.randrange(0x22000), world.battle + rng.randrange(0x800), world.field("money")]
        if world.gen == 5:
            near.append(party + (0x38F80 if world.key in ("POKEMON B2", "POKEMON W2") else 0x34E84) + 4 * rng.randrange(42))
        else:
            near += [world.save + world.game["enemy_ptr_offset"], world.battle + 4 * rng.randrange(5)]
    writes, undo = [], []
    for _ in range(rng.choice([1, 1, 2, 8, 60])):
        at = rng.choice(near + [BASE + rng.randrange(SIZE)]) - BASE + rng.choice([0, 0, 0, 1, 2])
        size = rng.choice([1, 2, 4, 4, 32, 512])
        if not 0 <= at <= SIZE - size:
            continue
        value = rng.choice([bytes(size), b"\xff" * size, rng.randbytes(size), struct.pack("<I", BASE + rng.randrange(SIZE + 64))[:size],
                            struct.pack("<I", BASE + SIZE - rng.randrange(256))[:size]])
        undo.append([at, bytes(ram[at:at + len(value)]).hex()])
        ram[at:at + len(value)] = value
        writes.append([at, value.hex()])
    return writes, undo[::-1]


def restore(ram, undo):
    for at, data in undo:
        data = bytes.fromhex(data)
        ram[at:at + len(data)] = data


ACTS = ["exp", "exp", "heal", "master_ball", "rare_candy", "money", "repel"]


def played(rng, key, length, image=None, images=None):
    ram = bytearray(images[image]) if image else bytearray(SIZE)
    steps, now = [], 1000.0
    if image:
        now = ticks(rng, now, steps, 6)
    world = World(rng, key, ram, bool(image))
    steps.append(["w", world.render()])
    now = ticks(rng, now, steps)
    for _ in range(length):
        world.turn()
        writes = world.render()
        if writes:
            steps.append(["w", writes])
        now = ticks(rng, now, steps)
        roll = rng.random()
        if roll < 0.10:
            writes, undo = spoil(rng, ram, world)
            steps.append(["w", writes])
            now = ticks(rng, now, steps, 5)
            restore(ram, undo)
            steps.append(["w", undo])
            now = ticks(rng, now, steps)
        elif roll < 0.18:
            for _ in range(rng.randrange(1, 4)):
                steps.append(["act", rng.choice(ACTS), rng.random() < 0.7])
            steps.append(["w", [[at, bytes(ram[at:at + size]).hex()] for at, size in kept(world)]])
        elif roll < 0.19:
            steps.append(["forget"])
    return settings(rng, key, image, steps)


def kept(world):
    code = nds.EXP_REGION[0] + 0x90000 - BASE
    party = world.party_at() - BASE
    spans = [(code, 0x2000), (party, world.size * 6), (world.field("money") - BASE, 4), (world.field("repel") - BASE, 4)]
    for name in ("bag_items", "bag_balls", "bag_medicine"):
        if world.field(name):
            spans.append((world.field(name) - BASE, 240))
    return spans


def recorded(rng, key, names, images, length):
    steps, now = [], 1000.0
    ram = bytearray(images[names[0]])
    for _ in range(length):
        name = rng.choice(names)
        ram[:] = images[name]
        steps.append(["image", name])
        now = ticks(rng, now, steps, 6)
        if rng.random() < 0.6:
            writes, _ = spoil(rng, ram, None)
            steps.append(["w", writes])
            now = ticks(rng, now, steps, 4)
        if rng.random() < 0.3:
            steps.append(["act", rng.choice(ACTS), rng.random() < 0.7])
            now = ticks(rng, now, steps, 2)
    return settings(rng, key, names[0], steps)


def title(ram):
    return ram[0x3FFE00:0x3FFE0C].split(b"\0")[0].rstrip(b" ").decode("latin-1")


def main():
    args = dict(arg.split("=", 1) for arg in sys.argv[1:])
    out, seed = args.get("out", OUT), int(args.get("seed", 64))
    rng = random.Random(seed)
    amount, length = int(args.get("cas", 9)), int(args.get("pas", 14))
    images, groups = {}, {}
    keys = [key for key in KEYS if str(GAMES[key]["gen"]) in args.get("gen", "45")]
    for pattern in filter(None, args.get("images", "").split(";")):
        for path in sorted(glob.glob(pattern, recursive=True)):
            data = open(path, "rb").read()
            if len(data) == SIZE and title(data) in GAMES:
                images[path] = data
                groups.setdefault(title(data), []).append(path)
    cases, start = [], real_time.time()
    if images:
        for key, names in groups.items():
            for _ in range(int(args.get("suites", 2))):
                cases.append(run(recorded(rng, key, names, images, length), images))
            located = [n for n in names if nds.NdsReader.locate(Mem(bytearray(images[n])), (HOST, key))]
            for _ in range(amount if located else 0):
                cases.append(run(played(rng, key, length, rng.choice(located), images), images))
    else:
        cases = [run(played(rng, keys[i % len(keys)], length), images) for i in range(amount)]
    with open(out, "wb") as f:
        f.write(gzip.compress(json.dumps({"banks": {k: [b.hex() for b in banks_of(k)] for k in ("fr", "en", "casse")}, "cases": cases}, ensure_ascii=False, separators=(",", ":")).encode("utf-8"), 9, mtime=0))
    shown = [row for case in cases for row in case["wanted"][:-1] if len(row) == 5]
    seen = [row[3] for row in shown if row[3]]
    foes = [m for row in seen for m in row[2]]
    texts = [row[0] for row in shown if row[0]]
    count = lambda part: sum(part in text for text in texts)
    print(len(cases), "cas,", len(shown), "lectures,", len(seen), "réussies,", os.path.getsize(out), "octets,", round(real_time.time() - start), "s")
    print("combats", sum(bool(r[2]) for r in seen), "sauvages", count('"battleType": "wild"'), "dresseurs", count('"battleType": "trainer"'),
          "en jeu", sum(bool(m["active"]) for m in foes), "annoncés", sum(bool(m["announced"]) for m in foes), "non annoncés",
          sum(m["announced"] is False for m in foes), "stades", sum(bool(m["stages"] and any(m["stages"])) for m in foes),
          "statuts", sum(bool(m["status"]) for m in foes), "ppMax", sum(bool(m["ppMaxMoves"]) for m in foes),
          "captures", count('"catch": {'), "banc", count('"foeBench": [{'), "horloge", sum(bool(r[10]) for r in seen),
          "journaux", sum(len(r[1]) for r in shown), "actes", sum(len(r) == 2 for c in cases for r in c["wanted"][:-1]))


if __name__ == "__main__":
    main()

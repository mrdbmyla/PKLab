import hashlib
import json
import os
import random
import struct
import sys
from types import SimpleNamespace

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path[:0] = [os.path.join(HERE, "relay_site"), os.path.join(ROOT, "app")]
import garde
import bw2_coop_actor as actor
import bw2_coop_live as live
import bw2_coop_nameplate as nameplate
import bw2_coop_party as party
import nds_reader
from bw2_coop_rom import BW2Rom, FIELD_MARKER, MOVE_CODE, REMOVE_CODE, SPAWN_CODE
from social_client import SocialError

assert garde.watch
OUT = os.path.join(ROOT, "rust", "crates", "pklab-coop", "tests", "golden", "coop_bw2.json")
BASE = 0x2000000
SYSTEM, FIELD, GAME, PLAYER, CORE = 0x2100000, 0x2200000, 0x2210000, 0x2220000, 0x2220100
MANAGER, SLOTS, EYE, CAMERA, SAVE, CONTROL = 0x2230000, 0x2231000, 0x2240000, 0x2240100, 0x2280000, 0x2250000
COUNT = 8
CLOCK = [0.0]
for module in (actor, nds_reader):
    module.time = SimpleNamespace(monotonic=lambda: CLOCK[0], sleep=lambda _s: None, time=lambda: CLOCK[0])


def rom(game, native=True):
    known = actor.BW2_REVISIONS[game]
    values = dict(game=game, digest=known.digest, code=known.code if native else b"IRXX",
                  field_marker=known.field_marker, actor_template=known.actor_template, spawn=known.spawn,
                  move=known.move, remove=known.remove, field_bss=0x21D0000, field_bss_size=0x400)
    return BW2Rom(**{name: values[name] for name in BW2Rom._fields})


def base_pokes(game, native=True, static=True):
    known = rom(game, native)
    system_at = actor.GAME_SYSTEM if native else known.field_bss + 0x40
    word = lambda *values: struct.pack("<%dI" % len(values), *values)
    entity = bytearray(0x100)
    struct.pack_into("<IIHHHH", entity, 0, 1, 0, 0xFF, 0, 0x10, 0)
    struct.pack_into("<HI", entity, 0x18, 2, 0)
    struct.pack_into("<3i", entity, 0x44, 10 << 16 | 0x8000, 0, 12 << 16 | 0x8000)
    struct.pack_into("<II", entity, 0x84, 0x2260000, MANAGER)
    template = bytearray(36)
    template[:4] = bytes.fromhex("ff00e700")
    pokes = {
        0x23FFE0C: known.code, known.field_marker: FIELD_MARKER, system_at: word(SYSTEM),
        SYSTEM + 0x14: word(FIELD, 0, GAME, FIELD), FIELD + 4: word(SYSTEM, GAME), FIELD + 0x10: word(EYE),
        FIELD + 0x40: word(MANAGER), FIELD + 0x94: word(PLAYER), FIELD + 0xD4: word(3), FIELD + 0xE8: word(489),
        PLAYER: word(FIELD, CORE), CORE + 8: word(FIELD), CORE + 0x1C: word(SLOTS), SLOTS: bytes(entity),
        MANAGER + 4: struct.pack("<H", COUNT), MANAGER + 0x1C: word(SLOTS), EYE + 0xC: word(CAMERA),
        CAMERA: struct.pack("<17i", 0, 1200, 3900, 5461, 0, 4096, 4096 * 4000, 0, 10 << 16, 300 * 4096, 60 << 16,
                            0, 4096, 0, 10 << 16, 0, 12 << 16),
        known.actor_template: bytes(template), known.spawn & ~1: SPAWN_CODE, known.move & ~1: MOVE_CODE,
        known.remove & ~1: REMOVE_CODE,
        GAME: word(CONTROL), CONTROL + 0xCC: word(SAVE), GAME + 0x1AC: word(SAVE + live.EVENT_WORK[0]),
        GAME + 0x190: word(SAVE + 0x18400, SAVE + 0x18E00), GAME + 0x1C0: word(0x700),
        actor.FRAME_CALL: actor.PARTNER_FRAME_CALL if static else actor.ORIGINAL_FRAME_CALL,
    }
    if static:
        pokes[actor.SCRATCH] = actor.STATIC_CODE
    return pokes


class Machine:
    def __init__(self, game, native=True, static=True):
        self.memory = bytearray(0x400000)
        self.writes = []
        self.rom = rom(game, native)
        self.pokes = base_pokes(game, native, static)
        for address, data in self.pokes.items():
            self.poke(address, data)
        self.reader = reader = nds_reader.NdsReader.__new__(nds_reader.NdsReader)
        reader.key, reader.gen, reader.base = game, 5, 0
        reader.game = nds_reader.GAMES[game]
        reader.coop_revision, reader.coop_system_address, reader.coop_system_scan_at = self.rom, None, 0.0
        reader.coop_static = static
        reader.host = lambda address: address - BASE
        reader.in_ram = lambda address: BASE <= address < BASE + 0x400000
        reader.pm = SimpleNamespace(read_bytes=lambda at, size: bytes(self.memory[at:at + size]), write_bytes=self.write)

    def poke(self, address, data):
        self.memory[address - BASE:address - BASE + len(data)] = data

    def write(self, at, data, size):
        self.writes.append((at + BASE, bytes(data[:size])))
        self.memory[at:at + size] = data[:size]
        if at + BASE == actor.REQUEST and bytes(data[:size]) == struct.pack("<I", 1):
            self.run()

    def run(self):
        read = lambda at, form: struct.unpack_from(form, self.memory, at - BASE)
        _, who, payload, direction, function, _, walk = read(actor.REQUEST, "<7I")
        result = 0
        if function == self.rom.spawn:
            raw = bytes(self.memory[payload - BASE:payload - BASE + 36])
            for slot in range(COUNT):
                at = SLOTS + slot * 0x100
                if not self.memory[at - BASE] & 1:
                    entity = bytearray(0x100)
                    struct.pack_into("<IIH", entity, 0, 1, 0, struct.unpack_from("<H", raw)[0])
                    struct.pack_into("<H", entity, 0xC, 0xE7)
                    struct.pack_into("<II", entity, 0x84, 0x2260000, MANAGER)
                    self.poke(at, entity)
                    result = at
                    break
        elif function == self.rom.move:
            self.poke(who + 0x44, bytes(self.memory[payload - BASE:payload - BASE + 12]))
            self.poke(who + 0x18, struct.pack("<H", direction))
        elif function == self.rom.remove:
            self.poke(who, bytes(4))
        else:
            static = function == actor.COMPARE_ADDRESS | 1
            start = payload if static else payload + len(actor.COMPARE_STORE)
            records = [read(start + 12 * k, "<3I") for k in range(direction)]
            if all(read(at, "<I")[0] == old for at, old, _ in records):
                for at, _, new in records:
                    self.poke(at, struct.pack("<I", new))
                result = 1
        self.poke(actor.REQUEST + 20, struct.pack("<I", result))
        if walk:
            self.poke(who + 0x2A, struct.pack("<H", walk - 1))
        self.poke(actor.REQUEST, struct.pack("<I", 2))


def pokes_of(machine):
    return [[address, data.hex()] for address, data in machine.pokes.items()]


def log(machine, start=0):
    return [[address, data.hex()] for address, data in machine.writes[start:]]


def with_rom(machine, build):
    known = actor.verified_bw2_rom
    actor.verified_bw2_rom = lambda _path: machine.rom
    try:
        return build()
    finally:
        actor.verified_bw2_rom = known


def field_cases(rng):
    cases = []
    for game in ("POKEMON W2", "POKEMON B2"):
        for native in (True, False):
            machine = Machine(game, native)
            clean = bytes(machine.memory)
            spots = [address + 4 * k for address, data in machine.pokes.items() for k in range(min(len(data), 0x50) // 4)]
            for number in range(250):
                machine.memory[:] = clean
                changes = []
                for _ in range(rng.choice((0, 1, 1, 1, 2))):
                    address = rng.choice(spots + [SLOTS + 0x24, SLOTS + 0x28, SLOTS + 0x18, SLOTS + 0x44, FIELD + 0xE8] * 4)
                    value = rng.choice((0, 1, 2, 3, 4, 5, 0xFF, 10, 0x40004, 0x580000, 0x5B0000, 0x170000, 0xFFFFFFFF,
                                        0x1FFFFFFF, 0x20000000, SYSTEM, FIELD, GAME, rng.getrandbits(32)))
                    changes.append([address, struct.pack("<I", value).hex()])
                    machine.poke(address, struct.pack("<I", value))
                machine.reader.coop_system_address, machine.reader.coop_system_scan_at = None, 0.0
                CLOCK[0] = 10.0
                found = machine.reader.read_coop_field()
                cases.append(dict(game=game, native=native, changes=changes,
                                  found=None if found is None else [found[0], found[1], *found[2].values()]))
    return cases


def path(rng, count):
    x, z, facing = 11 << 16 | 0x8000, 12 << 16 | 0x8000, 1
    for step in range(count):
        if step % 9 == 0:
            facing = rng.randrange(4)
        gait = rng.randrange(3)
        dx, dz = ((0, -1), (0, 1), (-1, 0), (1, 0))[facing]
        x, z = x + dx * 0x4000 * gait, z + dz * 0x4000 * gait
        yield {"zone": 489, "x": x, "height": rng.choice((0, 0, 0x8000)), "z": z, "facing": facing, "gait": gait}


def party_cases(rng):
    cases = []
    for game, native, static in (("POKEMON B2", True, True), ("POKEMON W2", True, True), ("POKEMON B2", False, True),
                                 ("POKEMON W2", True, False), ("POKEMON B2", False, False)):
        machine = Machine(game, native, static)
        display = with_rom(machine, lambda: party.BW2PartyDisplay(machine.reader, "x.nds", None))
        original = party.BW2Partner
        party.BW2Partner = lambda *a, **k: with_rom(machine, lambda: original(*a, **k))
        steps, now = [], 20.0
        still = {"zone": 489, "x": 11 << 16 | 0x8000, "height": 0, "z": 12 << 16 | 0x8000, "facing": 1, "gait": 0}
        poses = [still] * 6 + list(path(rng, 40)) + [None] * 8 + [still] * 4 + [{**still, "zone": 12}] * 4 + [None] * 4
        for pose in poses:
            now += 0.075
            CLOCK[0] = now
            display.receive({"a": {"nickname": "A", "seat": 2, "joined": True}}, {"a": pose}, now, 1, "me")
            for _ in range(8):
                now += 1 / 60
                CLOCK[0] = now
                display.render(now, None, None, False)
            steps.append(None if pose is None else list(pose.values()))
        party.BW2Partner = original
        cases.append(dict(game=game, native=native, static=static, pokes=pokes_of(machine), steps=steps, writes=log(machine),
                          slots=hashlib.sha256(machine.memory[SLOTS - BASE:SLOTS - BASE + 0x100 * COUNT]).hexdigest()))
    return cases


def project_cases(rng):
    cases = []
    machine = Machine("POKEMON B2")
    read = lambda at, size: bytes(machine.memory[at - BASE:at - BASE + size])
    for _ in range(600):
        values = [rng.choice((0, 0, 0, 0, 0, 1)), rng.randrange(-5, 4200), rng.randrange(-5, 4200), rng.randrange(1900, 8300), 0,
                  rng.randrange(-2, 9000), rng.randrange(4096, 40000000), 0, *(rng.randrange(-1 << 22, 1 << 22) for _ in range(9))]
        if rng.random() < 0.8:
            values[:7] = [0, rng.randrange(400, 3000), rng.randrange(2000, 4096), 5461, 0, 4096, 1 << 29]
            values[8:17] = [10 << 16, rng.randrange(1 << 19, 1 << 21), 20 << 16, 0, 4096, 0, 10 << 16, 0, 12 << 16]
        place = [rng.randrange(0, 24 << 16), rng.randrange(-0x20000, 0x20000), rng.randrange(0, 24 << 16)]
        machine.poke(CAMERA, struct.pack("<17i", *values))
        machine.poke(SLOTS + 0x144, struct.pack("<3i", *place))
        battle = rng.random() < 0.3
        try:
            found = nameplate.project_partner(read, FIELD, SLOTS + 0x100, battle=battle)
        except ValueError:
            found = None
        cases.append([values, place, battle, None if found is None else [struct.pack("<d", v).hex() for v in found]])
    return cases


def story_of(machine):
    story = live.BW2LiveStory.__new__(live.BW2LiveStory)
    story.field = with_rom(machine, lambda: live._StoryFrame(machine.reader, "x.nds"))
    story.frame_lock = live.RLock()
    return story


def wins_cases(rng):
    cases = []
    for _ in range(500):
        machine = Machine("POKEMON B2")
        story = story_of(machine)
        events = bytearray(rng.randbytes(live.EVENT_WORK[1]))
        for flag in (0x73, 0x69B, 0x69C, *live.CHEREN_SET_FLAGS, live.CHEREN_CLEAR_FLAG):
            live._set_flag(events, flag, rng.random() < (0.95 if flag == 0x73 else 0.6))
        count = sum(live._flag(events, flag) for flag in live.GYM_TRAINERS.values())
        struct.pack_into("<HH", events, live.GYM_STAGE - live.EVENT_WORK[0], rng.choice((0, 1, 2, 3)),
                         1 + count + (rng.random() < 0.05))
        items = [(rng.randrange(328, 420), rng.randrange(3)) for _ in range(live.TM_SLOTS)]
        for slot in range(rng.choice((0, 0, 40)), live.TM_SLOTS):
            items[slot] = rng.choice(((0, 0), (0, 0), items[slot]))
        if rng.random() < 0.3:
            items = [(328, 1)] * live.TM_SLOTS
        pocket = b"".join(struct.pack("<HH", *item) for item in items)
        badges = rng.choice((0, 0, 1, 0xFF00))
        medal = rng.choice((0, 5))
        for offset, data in ((live.EVENT_WORK[0], bytes(events)), (live.TM_POCKET, pocket),
                             (live.BADGE, struct.pack("<I", badges)), (live.CHEREN_MEDAL, struct.pack("<I", medal))):
            machine.poke(SAVE + offset, data)
        shared = [win for win in live.LIVE_WINS if rng.random() < 0.7]
        view = story._view()
        blocks = story._live_blocks(view[1])
        local = live._gym_wins(*blocks)
        sent = []
        story.field.compare_and_store = lambda _scene, records: sent.extend(records)
        try:
            story._apply(view, blocks, shared)
            error = None
        except SocialError as problem:
            error = str(problem)
        cases.append(dict(events=bytes(events).hex(), pocket=pocket.hex(), badges=badges, medal=medal, shared=shared,
                          wins=None if local is None else list(local), error=error, records=sent or None))
    return cases


def trade_cases(rng):
    cases = []
    for static in (True, False):
        for case in range(12):
            machine = Machine("POKEMON B2", True, static)
            story = story_of(machine)
            words = [(0x18E08 + 4 * k, rng.getrandbits(32), rng.getrandbits(32)) for k in range(rng.choice((1, 40, 110)))]
            for offset, old, new in words:
                machine.poke(SAVE + offset, struct.pack("<I", new if case == 1 else old))
            changes = []
            if case >= 2:
                address = (SAVE + words[-1][0], GAME + 0x1C0, SYSTEM + 0x18, FIELD + 0xD4, GAME + 0x194, GAME + 0x1AC, CONTROL + 0xCC,
                           FIELD + 8, 0x23FFE0C, actor.REQUEST + 0x700)[case - 2]
                changes = [[address, "01000000"]]
                machine.poke(address, struct.pack("<I", 1))
            try:
                snapshot = hashlib.sha256(story.trade_snapshot()).hexdigest()
            except SocialError as problem:
                snapshot = str(problem)
            try:
                story.trade_apply(words)
                outcome = None
            except SocialError as problem:
                outcome = str(problem)
            except RuntimeError as problem:
                outcome = str(problem)
            cases.append(dict(static=static, words=words, applied=case == 1, changes=changes, snapshot=snapshot, outcome=outcome,
                              writes=log(machine)))
    return cases


def main():
    rng = random.Random(20261224)
    data = dict(pokes={f"{game}|{int(native)}|{int(static)}": pokes_of(Machine(game, native, static))
                       for game in ("POKEMON W2", "POKEMON B2") for native in (True, False) for static in (True, False)},
                field=field_cases(rng), party=party_cases(rng), project=project_cases(rng), wins=wins_cases(rng),
                trade=trade_cases(rng))
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w", encoding="utf-8", newline="\n") as target:
        json.dump(data, target, separators=(",", ":"))
    print({name: len(value) for name, value in data.items()}, os.path.getsize(OUT))
    print("champs lus :", sum(case["found"] is not None for case in data["field"]),
          "| projections :", sum(case[3] is not None for case in data["project"]),
          "| échanges :", [case["outcome"] for case in data["trade"]],
          "| écritures :", [len(case["writes"]) for case in data["party"]])


main()

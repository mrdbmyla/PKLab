import hashlib
import json
import os
import random
import sys
from types import SimpleNamespace

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path[:0] = [os.path.join(HERE, "relay_site"), os.path.join(ROOT, "app")]
import garde
import coop_trade_live as trade
import nds_reader
import save_editor as saves
from social_relay import SocialError

assert garde.watch
OUT = os.path.join(ROOT, "rust", "crates", "pklab-coop", "tests", "golden", "coop_trade.json")
SAVES = [("rust_proto/gb_sauves/or.sav", "GOLD"), ("rust_proto/gb_sauves/ag.sav", "SILVER"), ("rust_proto/gb_sauves/cr.sav", "CRYSTAL"),
         ("rust_proto/gb_random/cr.sav", "CRYSTAL"), ("rust_proto/gb_sauves/em.sav", "EMERALD"),
         ("rust_proto/gb_sauves/ru.sav", "RUBY"), ("rust_proto/gb_sauves/sa.sav", "SAPPHIRE"),
         ("rust_proto/gb_sauves/rf.sav", "FIRERED"), ("rust_proto/gb_sauves/vf.sav", "LEAFGREEN"),
         ("rust_proto/gb_random/em.sav", "EMERALD"), ("exe2m/ds_walk/dp.sav", "POKEMON P"), ("exe2m/ds_walk/pt.sav", "POKEMON PL"),
         ("exe2m/ds_walk/ss.sav", "POKEMON SS"), ("exe2m/ds_walk/bw.sav", "POKEMON W"), ("exe2m/ds_walk/b2.sav", "POKEMON B2")]
PARTY_DS = 0x22A0000
FIRST, SECOND, PARTY3 = 0x2025E00, 0x2024EA4, 0x20244EC


def sha(data):
    return hashlib.sha256(bytes(data)).hexdigest()


class Machine:
    def __init__(self, gen, disk, game):
        self.memory, self.budget, self.gen = {}, None, gen
        self.layout = None
        if gen == 2:
            self.layout = game
        elif gen == 3:
            inside = 0x38 if game in ("FIRERED", "LEAFGREEN") else 0x238
            self.layout = f"{FIRST:x},{SECOND:x},{PARTY3:x},{PARTY3 - 3:x},{inside:x}"

    def read(self, address, size):
        return bytes(self.memory.get(address + k, 0) for k in range(size))

    def poke(self, address, data):
        self.memory.update((address + k, value) for k, value in enumerate(data))

    def write(self, address, data, size=None):
        if self.budget is not None:
            if self.budget == 0:
                self.budget = None
                self.poke(address, bytes(data[:1]))
                raise OSError("injected")
            self.budget -= 1
        self.poke(address, bytes(data))

    def call(self, text):
        kind, *parts = text.split(":")
        if kind == "livelayout":
            return self.layout
        address = int(parts[0], 16)
        if kind == "peek":
            return self.read(address, int(parts[1], 16)).hex()
        old, new = bytes.fromhex(parts[1]), bytes.fromhex(parts[2])
        if self.read(address, len(old)) != old:
            return None
        try:
            self.write(address, new)
        except OSError:
            return None
        return ""

    def open(self, disk, game):
        if self.gen <= 3:
            return trade.gb_live(self.call, disk, game)
        reader = nds_reader.NdsReader.__new__(nds_reader.NdsReader)
        reader.gen, reader.game, reader.host = self.gen, nds_reader.GAMES[game], lambda address: address
        reader.pm = SimpleNamespace(read_bytes=self.read, write_bytes=self.write)
        return trade.ds_live(reader, PARTY_DS, disk, game)


def seed(machine, disk, game):
    if machine.gen in (2, 3):
        original = trade.LiveSave.__init__
        seen = []
        trade.LiveSave.__init__ = lambda self, disk, regions, *rest: (seen.append(regions), original(self, disk, regions, *rest))[1]
        try:
            machine.open(disk, game)
        except SocialError:
            pass
        finally:
            trade.LiveSave.__init__ = original
        regions = seen[0]
    elif machine.gen == 4:
        family = saves.GEN4_FAMILY[game]
        layout = saves.GEN4_LAYOUT[family]
        at = saves.Gen4Save(disk, family).blocks["general"]
        regions = [(at, layout["general"][1] - layout["footer"], PARTY_DS - layout["party"] - 4)]
    else:
        regions = [(0, 0x23F00, PARTY_DS - 0x18E08)]
    for offset, length, address in regions:
        machine.poke(address, disk[offset:offset + length])
    return regions


def main():
    rng = random.Random(24122026)
    cases = []
    for name, game in SAVES:
        path = os.path.join(ROOT, "_3dstest", *name.split("/"))
        with open(path, "rb") as source:
            disk = source.read()
        gen = saves.open_save_bytes(disk, game).gen
        machine = Machine(gen, disk, game)
        if game == "POKEMON B2":
            assert machine.open(disk, game) is None
            cases.append(dict(file=name, sha=sha(disk), game=game, unsupported=True))
            continue
        regions = seed(machine, disk, game)
        clean = dict(machine.memory)
        for number in range(12):
            machine.memory, machine.budget = dict(clean), None
            spots = []
            for _ in range(rng.randrange(1, 40)):
                offset, length, address = rng.choice(regions)
                spots.append((address + rng.randrange(length), rng.randrange(256)))
            if number == 11:
                offset, length, address = regions[0]
                spots = [(address + (0xA if gen == 3 else 0), clean[address + (0xA if gen == 3 else 0)] ^ 0x55)]
                if gen == 4:
                    family = saves.GEN4_FAMILY[game]
                    spot = address + saves.GEN4_LAYOUT[family]["trainer"] + 0x10
                    spots = [(spot, clean[spot] ^ 0x55)]
                if gen == 5:
                    spots = [(address + 0x19414, clean[address + 0x19414] ^ 0x55)]
            for address, value in spots:
                machine.poke(address, bytes([value]))
            entry = dict(file=name, sha=sha(disk), game=game, layout=machine.layout, party=PARTY_DS if gen >= 4 else None,
                         regions=regions, pokes=spots)
            cases.append(entry)
            try:
                live = machine.open(disk, game)
            except SocialError as error:
                entry["refused"] = str(error)
                continue
            before = live.snapshot()
            entry["snapshot"] = sha(before)
            if gen == 3:
                entry["right_slot"] = saves.Gen3Save(before[:0x20000]).slot == saves.Gen3Save(disk[:0x20000]).slot
            after = bytearray(before)
            edits = []
            for _ in range(rng.randrange(1, 12)):
                offset, length, _ = rng.choice(regions)
                start = offset + rng.randrange(length)
                for k in range(start, min(offset + length, start + rng.randrange(1, 14))):
                    value = rng.randrange(256)
                    after[k] = value
                    edits.append((k, value))
            changes = live.changes(before, bytes(after))
            entry["edits"] = edits
            entry["changes"] = [[address, old.hex(), new.hex()] for address, old, new in changes]
            mode = number % 4
            if mode == 1 and changes:
                address, old, _ = changes[-1]
                machine.poke(address, bytes([old[0] ^ 1]))
                entry["moved"] = [address, old[0] ^ 1]
            if mode in (2, 3) and changes:
                machine.budget = entry["broken_write"] = rng.randrange(len(changes))
            try:
                live.apply(changes)
                entry["outcome"] = None
            except (SocialError, OSError) as error:
                entry["outcome"] = str(error)
            entry["memory"] = sha(b"".join(machine.read(address, length) for _, length, address in regions))
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w", encoding="utf-8", newline="\n") as target:
        json.dump(cases, target, separators=(",", ":"))
    outcomes = [case.get("outcome", case.get("refused", "-")) for case in cases]
    print(len(cases), "cas", {name: outcomes.count(name) for name in set(outcomes)}, os.path.getsize(OUT))
    print("3G au mauvais emplacement :", sum(case.get("right_slot") is False for case in cases))


main()

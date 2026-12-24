import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import app
import azahar_reader as az

SIZE = 0x400


class Ram:
    def __init__(self, base, size):
        self.base, self.raw = base, bytearray(size)

    def put(self, addr, data):
        self.raw[addr - self.base:addr - self.base + len(data)] = data

    def read(self, addr, size):
        off = addr - self.base
        return bytes(self.raw[off:off + size]) if 0 <= off and off + size <= len(self.raw) else None


class Battle:
    def __init__(self, title, table):
        self.game = az.GAMES[title]
        self.lo = self.game["battle"][0]
        self.table = table
        self.gen7 = self.lo >= 0x30000000
        self.ram = Ram(self.lo, 0x80000)
        self.reader = az.AzaharReader()
        self.reader.close()
        self.reader.rpc = self.ram
        self.reader.game = self.game
        self.mons = {}
        self.setup = self.lo + 0x7F000
        if self.gen7:
            self.ram.put(table - 4, struct.pack("<I", self.setup - 0x100))
            self.ram.put(self.setup - 0x100 + 0xC, struct.pack("<I", self.setup))
        else:
            self.ram.put(table - 0x7C, struct.pack("<I", self.setup))

    def add(self, key, species, pid, hp=100, top=100):
        i = len(self.mons)
        bpp, holder, pk_addr = self.lo + 0x10000 + i * SIZE, self.lo + 0x40000 + i * 0x10, self.lo + 0x50000 + i * SIZE
        pk = bytearray(232)
        struct.pack_into("<I", pk, 0, 0x1000 + pid)
        struct.pack_into("<H", pk, 8, species)
        struct.pack_into("<I", pk, 0x18, pid)
        stats = bytearray(28)
        stats[4] = 50
        struct.pack_into("<HH", stats, 8, top, top)
        self.ram.put(pk_addr, az.encrypt_pk6(pk).ljust(az.BATTLE_PK_STATS, b"\0") + az._xor(bytes(stats), az._keys(0x1000 + pid, 14)))
        self.ram.put(holder, struct.pack("<II", 0, pk_addr))
        self.ram.put(bpp, struct.pack("<IIIHHH", holder, 0, 0, species, top, hp))
        self.mons[key] = bpp

    def hp(self, key, value):
        self.ram.put(self.mons[key] + 0x10, struct.pack("<H", value))

    def groups(self, *groups, style=0):
        for g in range(4):
            keys = groups[g] if g < len(groups) else []
            pointers = [self.mons[k] for k in keys] + [0] * (6 - len(keys))
            self.ram.put(self.table + g * 0x1C, struct.pack("<7I", *pointers, len(keys)))
        self.ram.put(self.setup, bytes((2, style, 0, 0)))

    def shown(self, now, party=None):
        party = [{"pid": 1, "hpMax": 100}, {"pid": 2, "hpMax": 100}] if party is None else party
        foes = self.reader.opponents(party, now)
        entries = [(str(i + 1), m) for i, m in enumerate(foes)]
        return [(m["species"], m["hpCur"]) for _, m in app._visible_foes(entries, "trainer")]


LAYOUTS = {"Y": (0x0004000000055E00, 0x081FB284), "OR": (0x000400000011C400, 0x081FB58C),
           "US": (0x00040000001B5000, 0x30000404), "S": (0x0004000000164800, 0x30000404)}


class BattleTableTests(unittest.TestCase):
    def each(self):
        for title, table in LAYOUTS.values():
            b = Battle(title, table)
            for key, species, pid in (("a", 282, 1), ("b", 9, 2), ("x", 436, 11), ("y", 92, 12), ("z", 343, 13)):
                b.add(key, species, pid)
            yield b

    def test_first_foe_is_shown_and_follows_the_order(self):
        for b in self.each():
            b.groups("ab", "xyz")
            self.assertEqual(b.shown(10), [(436, 100)])
            b.hp("x", 0)
            self.assertEqual(b.shown(10.1), [])
            b.groups("ab", "yxz")
            self.assertEqual(b.shown(10.2), [(92, 100)])

    def test_two_foes_of_the_same_species(self):
        for b in self.each():
            b.add("w", 436, 14, hp=40)
            b.groups("ab", "wx")
            self.assertEqual(b.shown(10), [(436, 40)])

    def test_double_battle_shows_both_foes(self):
        for b in self.each():
            b.groups("ab", "xyz", style=1)
            self.assertEqual(b.shown(10), [(436, 100), (92, 100)])
            b.hp("y", 0)
            b.groups("ab", "xzy", style=1)
            self.assertEqual(b.shown(10.1), [(436, 100), (343, 100)])

    def test_horde_puts_every_foe_and_only_my_first_pokemon_on_the_field(self):
        b = Battle(*LAYOUTS["Y"])
        for i, key in enumerate("abvwxyz"):
            b.add(key, 54, i + 1)
        b.groups("ab", "vwxyz", style=4)
        party = [{"pid": 1, "hpMax": 100}, {"pid": 2, "hpMax": 100}]
        self.assertEqual([m.get("active") for m in b.reader.opponents(party, 10)], [True] * 5)
        self.assertEqual([m.get("active") for m in party], [True, None])

    def test_wild_ally_called_for_help_is_on_the_field(self):
        b = Battle(*LAYOUTS["S"])
        for key, species, pid, hp in (("a", 282, 1, 100), ("x", 210, 11, 30), ("y", 210, 12, 0), ("z", 210, 13, 90)):
            b.add(key, species, pid, hp=hp)
        b.groups("a", "xzy")
        b.reader.is_wild = lambda foes: True
        self.assertEqual([m.get("active") for m in b.reader.opponents([], 10)], [True, True, None])
        b.reader.is_wild = lambda foes: False
        self.assertEqual([m.get("active") for m in b.reader.opponents([], 10)], [True, None, None])

    def test_two_enemy_trainers_each_show_their_own_foe(self):
        for b in self.each():
            b.groups("a", "xz", "b", "y", style=1)
            self.assertEqual(b.shown(10), [(436, 100), (92, 100)])

    def test_next_battle_replaces_the_previous_foes(self):
        for b in self.each():
            b.groups("ab", "x")
            self.assertEqual(b.shown(10), [(436, 100)])
            b.groups("ab", "zy")
            self.assertEqual(b.shown(10.1), [(343, 100)])

    def test_battle_end_clears_the_foes(self):
        for b in self.each():
            b.groups("ab", "x")
            b.shown(10)
            b.ram.raw[:] = bytes(len(b.ram.raw))
            self.assertEqual(b.shown(10.1), [])

    def test_my_pokemon_on_the_field_is_marked(self):
        for b in self.each():
            b.groups("ba", "x")
            party = [{"pid": 1, "hpMax": 100}, {"pid": 2, "hpMax": 100}]
            b.shown(10, party)
            self.assertEqual([m.get("active") for m in party], [None, True])

    def test_my_hp_stays_live_after_a_level_up_in_battle(self):
        for b in self.each():
            b.add("up", 785, 3, hp=148, top=175)
            b.groups(["up"], "x")
            party = [{"pid": 3, "hpCur": 172, "hpMax": 172, "level": 49}]
            b.shown(10, party)
            self.assertEqual([(m["hpCur"], m["hpMax"], m["level"]) for m in party], [(148, 175, 50)])


if __name__ == "__main__":
    unittest.main()

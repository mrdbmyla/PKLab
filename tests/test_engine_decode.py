import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import engine
import save_editor


class Memory:
    def __init__(self, raw):
        self.raw = raw

    def read_bytes(self, address, length):
        return self.raw[:length]


def pk45(pid, species, hidden=False):
    blk = {c: bytearray(32) for c in "ABCD"}
    struct.pack_into("<H", blk["A"], 0, species)
    blk["A"][0x15 - 0x08] = 0
    blk["B"][0x42 - 0x28] = 1 if hidden else 0
    head = struct.pack("<IHH", pid, 0, 0)
    extra = bytearray(100)
    extra[4] = 50
    struct.pack_into("<HH", extra, 6, 100, 100)
    return save_editor.pk45_pack(head, blk, extra)


class AbilityTests(unittest.TestCase):
    def ability(self, pid, gen, hidden=False):
        return engine.decode_pokemon(Memory(pk45(pid, 16, hidden)), 0, gen=gen)["ability"]

    def test_gen5_uses_bit_16_of_the_pid(self):
        a1, a2, _ = engine.ABILITIES[16]
        self.assertEqual(self.ability(0x00010000, 5), a2)
        self.assertEqual(self.ability(0x00000001, 5), a1)

    def test_gen5_hidden_ability_flag(self):
        hidden = engine.ABILITIES[16][2]
        self.assertEqual(self.ability(0x00000002, 5, hidden=True), hidden)

    def test_gen4_still_uses_bit_0(self):
        a1, a2, _ = engine.ABILITIES[16]
        self.assertEqual(self.ability(0x00000001, 4), a2)
        self.assertEqual(self.ability(0x00010000, 4), a1)


if __name__ == "__main__":
    unittest.main()

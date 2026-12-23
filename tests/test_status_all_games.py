import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import app
import azahar_reader
import engine
import gen3_engine
import save_editor

FLAGS = {0: None, 1: "slp", 3: "slp", 0x08: "psn", 0x10: "brn", 0x20: "frz", 0x40: "par", 0x80: "tox", 0x380: "tox"}
NUMBERS = {0: None, 1: "par", 2: "slp", 3: "frz", 4: "brn", 5: "psn"}


class Memory:
    def __init__(self, raw):
        self.raw = raw

    def read_bytes(self, address, length):
        return self.raw[:length]


def shown(mon):
    return engine.serialize_mon("1", mon, engine.GEN6)["status"]


def ds_mon(value, gen):
    blk = {c: bytearray(32) for c in "ABCD"}
    struct.pack_into("<H", blk["A"], 0, 25)
    extra = bytearray(100)
    struct.pack_into("<I", extra, 0, value)
    extra[4] = 50
    struct.pack_into("<HH", extra, 6, 100, 100)
    raw = save_editor.pk45_pack(struct.pack("<IHH", 0x12345678, 0, 0), blk, extra)
    return engine.decode_pokemon(Memory(raw), 0, gen)


def ctr_mon(value):
    pk = bytearray(232)
    struct.pack_into("<I", pk, 0, 0x1234)
    struct.pack_into("<H", pk, 8, 25)
    stats = bytearray(28)
    struct.pack_into("<I", stats, 0, value)
    stats[4] = 50
    struct.pack_into("<HH", stats, 8, 100, 100)
    raw = azahar_reader.encrypt_pk6(pk) + azahar_reader._xor(bytes(stats), azahar_reader._keys(0x1234, 14))
    return azahar_reader.decode_mon(raw, 232)


class StatusTests(unittest.TestCase):
    def test_gen2_status_reaches_the_screen(self):
        for value, name in FLAGS.items():
            if value < 0x80:
                raw = {"species": 25, "level": 50, "hpCur": 10, "hpMax": 100, "status": value,
                       "dv": {"atk": 1, "def": 1, "spe": 1, "spc": 1}}
                self.assertEqual(shown(app.finalize_gen2_mon(raw)), name, value)

    def test_gen3_status_reaches_the_screen(self):
        for value, name in FLAGS.items():
            raw = {"species": 25, "level": 50, "hpCur": 10, "hpMax": 100, "status": value, "pid": 1, "otid": 2,
                   "abilitySlot": 0, "ivs": dict.fromkeys(("hp", "atk", "def", "spa", "spd", "spe"), 1)}
            self.assertEqual(shown(gen3_engine.finalize_gen3_mon(raw)), name, value)

    def test_gen4_party_status_is_a_bit_field(self):
        for value, name in FLAGS.items():
            self.assertEqual(shown(ds_mon(value, 4)), name, value)

    def test_gen5_party_status_is_a_number(self):
        for value, name in NUMBERS.items():
            self.assertEqual(shown(ds_mon(value, 5)), name, value)

    def test_3ds_party_status_is_a_number(self):
        for value, name in NUMBERS.items():
            self.assertEqual(shown(ctr_mon(value)), name, value)


if __name__ == "__main__":
    unittest.main()

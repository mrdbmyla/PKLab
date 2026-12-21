import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import azahar_reader
import engine
import gen3_engine
import mon_stats
import save_editor


def ivs(hp=0, atk=0, df=0, spa=0, spd=0, spe=0):
    return {"hp": hp, "atk": atk, "def": df, "spa": spa, "spd": spd, "spe": spe}


def dvs(atk, df, spe, spc):
    return {"hp": 0, "atk": atk, "def": df, "spa": spc, "spd": spc, "spe": spe, "dv": True}


class HiddenPowerTests(unittest.TestCase):
    def test_gen3_all_31_is_dark_70(self):
        self.assertEqual(mon_stats.hidden_power(ivs(*[31] * 6)), {"type": "Tenebres", "power": 70})

    def test_gen3_all_even_is_fighting_30(self):
        self.assertEqual(mon_stats.hidden_power(ivs()), {"type": "Combat", "power": 30})

    def test_bulbapedia_example_type_bits(self):
        mon = ivs(hp=1, atk=0, df=0, spe=1, spa=1, spd=0)
        self.assertEqual(mon_stats.hidden_power(mon)["type"], "Insecte")

    def test_bulbapedia_example_power_bits(self):
        mon = ivs(atk=2)
        self.assertEqual(mon_stats.hidden_power(mon)["power"], 31)

    def test_gen6_power_is_fixed(self):
        self.assertEqual(mon_stats.hidden_power(ivs(*[31] * 6), fixed_power=True), {"type": "Tenebres", "power": 60})

    def test_gen2_max_dvs_is_dark_70(self):
        self.assertEqual(mon_stats.hidden_power(dvs(15, 15, 15, 15)), {"type": "Tenebres", "power": 70})

    def test_gen2_zero_dvs_is_fighting_31(self):
        self.assertEqual(mon_stats.hidden_power(dvs(0, 0, 0, 0)), {"type": "Combat", "power": 31})

    def test_gen2_type_uses_attack_and_defense_only(self):
        self.assertEqual(mon_stats.hidden_power(dvs(2, 1, 0, 0))["type"], "Eau")

    def test_gen2_shiny_dvs_are_grass_or_dragon(self):
        for atk in (2, 3, 6, 7, 10, 11, 14, 15):
            self.assertIn(mon_stats.hidden_power(dvs(atk, 10, 10, 10))["type"], ("Plante", "Dragon"))

    def test_gen2_power_formula(self):
        self.assertEqual(mon_stats.hidden_power(dvs(8, 0, 0, 3))["power"], (5 * 1 + 3) // 2 + 31)

    def test_missing_or_invalid_data(self):
        self.assertIsNone(mon_stats.hidden_power(None))
        self.assertIsNone(mon_stats.hidden_power({}))
        self.assertIsNone(mon_stats.hidden_power(ivs(32)))
        self.assertIsNone(mon_stats.hidden_power(dvs(16, 0, 0, 0)))


class CleanEvsTests(unittest.TestCase):
    def test_valid(self):
        evs = {"hp": 252, "atk": 0, "def": 0, "spa": 0, "spd": 4, "spe": 252}
        self.assertEqual(mon_stats.clean_evs(evs), evs)

    def test_invalid(self):
        self.assertIsNone(mon_stats.clean_evs(None))
        self.assertIsNone(mon_stats.clean_evs({"hp": 1}))
        self.assertIsNone(mon_stats.clean_evs({"hp": 256, "atk": 0, "def": 0, "spa": 0, "spd": 0, "spe": 0}))


class Memory:
    def __init__(self, raw):
        self.raw = raw

    def read_bytes(self, address, length):
        return self.raw[:length]


class DecodeEvTests(unittest.TestCase):
    def test_gen45_evs_are_read_from_block_a(self):
        blk = {c: bytearray(32) for c in "ABCD"}
        struct.pack_into("<H", blk["A"], 0, 25)
        blk["A"][0x10:0x16] = bytes([252, 1, 2, 3, 4, 5])
        extra = bytearray(100)
        extra[4] = 50
        struct.pack_into("<HH", extra, 6, 100, 100)
        raw = save_editor.pk45_pack(struct.pack("<IHH", 0x12345678, 0, 0), blk, extra)
        mon = engine.decode_pokemon(Memory(raw), 0, gen=4)
        self.assertEqual(mon["evs"], {"hp": 252, "atk": 1, "def": 2, "spe": 3, "spa": 4, "spd": 5})

    def test_gen6_evs_are_read_at_0x1e(self):
        pk = bytearray(232)
        struct.pack_into("<I", pk, 0, 0x01020304)
        struct.pack_into("<H", pk, 0x08, 25)
        pk[0x1E:0x24] = bytes([10, 20, 30, 40, 50, 60])
        enc = azahar_reader.encrypt_pk6(bytes(pk))
        stats = bytearray(28)
        stats[4] = 50
        struct.pack_into("<HH", stats, 8, 100, 100)
        keys = azahar_reader._keys(0x01020304, 14)
        raw = enc + azahar_reader._xor(bytes(stats), keys)
        mon = azahar_reader.decode_mon(raw, 232)
        self.assertEqual(mon["evs"], {"hp": 10, "atk": 20, "def": 30, "spe": 40, "spa": 50, "spd": 60})
        self.assertIs(mon["hpFixedPower"], True)

    def test_gen3_passes_evs_through(self):
        raw = {"species": 25, "hpCur": 1, "hpMax": 1, "level": 5, "pid": 1, "abilitySlot": 0,
               "ivs": ivs(), "evs": {"hp": 1, "atk": 2, "def": 3, "spa": 4, "spd": 5, "spe": 6}}
        self.assertEqual(gen3_engine.finalize_gen3_mon(raw)["evs"], raw["evs"])
        del raw["evs"]
        self.assertIsNone(gen3_engine.finalize_gen3_mon(raw)["evs"])


class SerializeTests(unittest.TestCase):
    base = {"species": 25, "hpCur": 10, "hpMax": 10, "level": 5, "ability": None, "nature": None}

    def serialize(self, **extra):
        return engine.serialize_mon("Pokémon", {**self.base, **extra}, "official")

    def test_evs_and_hidden_power_are_serialized(self):
        out = self.serialize(ivs=ivs(*[31] * 6), evs={"hp": 252, "atk": 0, "def": 0, "spa": 0, "spd": 4, "spe": 252})
        self.assertEqual(out["evs"]["hp"], 252)
        self.assertEqual(out["hiddenPower"], {"type": "Tenebres", "power": 70})

    def test_fixed_power_flag(self):
        out = self.serialize(ivs=ivs(*[31] * 6), hpFixedPower=True)
        self.assertEqual(out["hiddenPower"]["power"], 60)

    def test_gen2_has_hidden_power_without_evs(self):
        out = self.serialize(ivs=dvs(15, 15, 15, 15))
        self.assertEqual(out["hiddenPower"], {"type": "Tenebres", "power": 70})
        self.assertIsNone(out["evs"])

    def test_absent_data_gives_none(self):
        out = self.serialize(ivs=None)
        self.assertIsNone(out["evs"])
        self.assertIsNone(out["hiddenPower"])


if __name__ == "__main__":
    unittest.main()

import random
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import save_fixtures as F
import save_repair as R


def fix_ids(rep):
    return {f["id"]: f for f in rep["fixes"]}


class Gen3DiagnoseTests(unittest.TestCase):
    def test_blank_save_needs_nothing(self):
        rep = R.diagnose_bytes(b"\xFF" * 0x20000)
        self.assertEqual((rep["gen"], rep["state"], rep["fixes"]), (3, "vierge", []))

    def test_valid_save_is_ok(self):
        rep = R.diagnose_bytes(bytes(F.make_gen3((1, 2))))
        self.assertEqual((rep["gen"], rep["family"], rep["state"]), (3, "FRLG", "ok"))
        self.assertEqual(rep["fixes"], [])

    def test_corrupt_newest_slot_means_game_loads_previous(self):
        raw = F.make_gen3((5, 6))
        raw[0xE000 + 0x1000 + 0x500] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw))
        self.assertEqual(rep["state"], "secours")
        fixes = fix_ids(rep)
        self.assertIn("g3_recalc_slot1", fixes)
        self.assertFalse(fixes["g3_recalc_slot1"]["default"])

    def test_both_slots_corrupt_offers_only_opt_in_recalc(self):
        raw = F.make_gen3((5, 6))
        raw[0x1000 + 0x500] ^= 0xFF
        raw[0xE000 + 0x1000 + 0x500] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw))
        self.assertEqual(rep["state"], "reparable")
        self.assertTrue(any(i["level"] == "error" for i in rep["structure"]))
        self.assertFalse(any(f["default"] for f in rep["fixes"]))

    def test_torn_slot_without_all_sections_has_no_recalc(self):
        raw = F.make_gen3((5, 6))
        raw[0xE000 + 0x3000 + 0xFF8:0xE000 + 0x3000 + 0xFFC] = b"\xFF" * 4
        raw[0x1000 + 0x500] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw))
        self.assertNotIn("g3_recalc_slot1", fix_ids(rep))
        self.assertIn("g3_recalc_slot0", fix_ids(rep))

    def test_japanese_save_is_refused(self):
        raw = F.make_gen3((1, None))
        o = 0
        raw[o + 6:o + 8] = b"\x00\x00"
        F.gen3_sector(raw, 0, 0, 0, 1, bytes(raw[0:0xF80]))
        rep = R.diagnose_bytes(bytes(raw))
        self.assertEqual(rep["state"], "non_pris_en_charge")
        self.assertEqual(rep["fixes"], [])

    def test_unknown_size_is_refused(self):
        rep = R.diagnose_bytes(b"\x00" * 1234)
        self.assertEqual(rep["state"], "non_pris_en_charge")

    def test_garbage_never_raises(self):
        rnd = random.Random(7)
        for size in (0x20000, 0x80000, 0x8000):
            rep = R.diagnose_bytes(bytes(rnd.getrandbits(8) for _ in range(size)))
            self.assertIn(rep["state"], R.STATES)


if __name__ == "__main__":
    unittest.main()

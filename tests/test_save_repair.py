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


class Gen4DiagnoseTests(unittest.TestCase):
    def test_valid_save_is_ok_and_family_detected(self):
        for fam in ("DP", "PT", "HGSS"):
            rep = R.diagnose_bytes(bytes(F.make_gen4(fam)))
            self.assertEqual((rep["gen"], rep["family"], rep["state"], rep["fixes"]), (4, fam, "ok", []), fam)

    def test_blank_save_needs_nothing(self):
        for key in (None, "POKEMON PL"):
            rep = R.diagnose_bytes(b"\xFF" * 0x80000, key)
            self.assertEqual((rep["state"], rep["fixes"]), ("vierge", []))

    def test_corrupt_newest_general_copy_means_game_loads_previous(self):
        raw = F.make_gen4("PT", general=((1, 3), (1, 2)))
        raw[0x20] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "POKEMON PL")
        self.assertEqual(rep["state"], "secours")
        fixes = fix_ids(rep)
        self.assertIn("g4_recalc_general_0", fixes)
        self.assertFalse(fixes["g4_recalc_general_0"]["default"])

    def test_old_corrupt_copy_is_only_info(self):
        raw = F.make_gen4("PT", general=((1, 3), (1, 2)))
        raw[0x40000 + 0x20] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "POKEMON PL")
        self.assertEqual((rep["state"], rep["fixes"]), ("ok", []))

    def test_no_valid_general_copy_is_opt_in_only(self):
        raw = F.make_gen4("DP", general=((1, 3), (1, 2)))
        raw[0x20] ^= 0xFF
        raw[0x40000 + 0x20] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "POKEMON D")
        self.assertEqual(rep["state"], "reparable")
        self.assertEqual(set(fix_ids(rep)), {"g4_recalc_general_0", "g4_recalc_general_1"})
        self.assertFalse(any(f["default"] for f in rep["fixes"]))

    def test_korean_save_is_refused(self):
        raw = F.make_gen4("PT")
        start, size = (0, 0xCF2C)
        raw[start + size - 8:start + size - 4] = (0x20070903).to_bytes(4, "little")
        rep = R.diagnose_bytes(bytes(raw), "POKEMON PL")
        self.assertEqual(rep["state"], "non_pris_en_charge")


class Gen5DiagnoseTests(unittest.TestCase):
    def test_valid_save_is_ok(self):
        for fam, key in (("BW", None), ("BW", "POKEMON W"), ("B2W2", "POKEMON B2")):
            rep = R.diagnose_bytes(bytes(F.make_gen5(fam)), key)
            self.assertEqual((rep["gen"], rep["family"], rep["state"], rep["fixes"]), (5, fam, "ok", []), key)

    def test_b2w2_family_detected_without_key(self):
        rep = R.diagnose_bytes(bytes(F.make_gen5("B2W2")))
        self.assertEqual(rep["family"], "B2W2")

    def test_corrupt_main_block_with_sane_backup_offers_restore(self):
        raw = F.make_gen5("BW")
        raw[0x3400 + 0x20] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "POKEMON B")
        self.assertEqual(rep["state"], "reparable")
        self.assertTrue(fix_ids(rep)["g5_restore_4"]["default"])

    def test_corrupt_main_and_backup_is_opt_in_recalc(self):
        raw = F.make_gen5("BW")
        raw[0x3400 + 0x20] ^= 0xFF
        raw[0x24000 + 0x3400 + 0x20] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "POKEMON B")
        self.assertEqual(set(fix_ids(rep)), {"g5_recalc_4"})
        self.assertFalse(fix_ids(rep)["g5_recalc_4"]["default"])

    def test_stale_table_mirror_is_safe_fix(self):
        raw = F.make_gen5("B2W2")
        raw[0x25F00 + 8] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "POKEMON W2")
        self.assertEqual(set(fix_ids(rep)), {"g5_table"})
        self.assertTrue(fix_ids(rep)["g5_table"]["default"])

    def test_corrupt_backup_only_is_info(self):
        raw = F.make_gen5("BW")
        raw[0x24000 + 0x3400 + 0x20] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "POKEMON B")
        self.assertEqual((rep["state"], rep["fixes"]), ("ok", []))


class Gen2DiagnoseTests(unittest.TestCase):
    def test_valid_save_is_ok(self):
        for fam, key in (("C", None), ("GS", None), ("C", "CRYSTAL"), ("GS", "GOLD")):
            rep = R.diagnose_bytes(bytes(F.make_gen2(fam)), key)
            self.assertEqual((rep["gen"], rep["family"], rep["state"], rep["fixes"]), (2, fam, "ok", []), fam)

    def test_rtc_footer_is_accepted(self):
        rep = R.diagnose_bytes(bytes(F.make_gen2("C")) + b"\x01" * 0x30)
        self.assertEqual(rep["state"], "ok")

    def test_corrupt_main_copy_uses_backup_like_the_game(self):
        raw = F.make_gen2("C")
        raw[0x2100] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw))
        self.assertEqual(rep["state"], "secours")
        self.assertTrue(fix_ids(rep)["g2_restore_main"]["default"])

    def test_both_copies_corrupt_is_opt_in_recalc(self):
        raw = F.make_gen2("GS")
        raw[0x2100] ^= 0xFF
        raw[0x0C6B + 4] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "GOLD")
        self.assertEqual(rep["state"], "reparable")
        self.assertEqual(set(fix_ids(rep)), {"g2_recalc"})
        self.assertFalse(fix_ids(rep)["g2_recalc"]["default"])

    def test_never_saved_is_blank(self):
        self.assertEqual(R.diagnose_bytes(b"\xFF" * 0x8000)["state"], "vierge")
        raw = bytearray(range(256)) * 128
        raw[0x2008] = 0xFF
        self.assertEqual(R.diagnose_bytes(bytes(raw))["state"], "vierge")

    def test_box_count_overflow_is_reported_with_opt_in_fix(self):
        raw = F.make_gen2("C")
        raw[2 * 0x2000 + 1 * 0x450] = 25
        rep = R.diagnose_bytes(bytes(raw))
        self.assertTrue(any(i["level"] == "error" for i in rep["structure"]))
        self.assertFalse(fix_ids(rep)["g2_box_count_1"]["default"])


class CtrDiagnoseTests(unittest.TestCase):
    def test_valid_gen6_is_ok(self):
        rep = R.diagnose_bytes(bytes(F.make_gen6()))
        self.assertEqual((rep["gen"], rep["family"], rep["state"], rep["fixes"]), (6, "XY", "ok", []))

    def test_bad_block_is_diagnosis_only_unless_opted_in(self):
        raw = F.make_gen6()
        raw[0x10] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw))
        self.assertEqual(rep["state"], "reparable")
        self.assertEqual(set(fix_ids(rep)), {"ctr_recalc"})
        self.assertFalse(fix_ids(rep)["ctr_recalc"]["default"])

    def test_never_saved_is_blank(self):
        self.assertEqual(R.diagnose_bytes(bytes(0x65600))["state"], "vierge")
        self.assertEqual(R.diagnose_bytes(bytes(0x6BE00))["state"], "vierge")


if __name__ == "__main__":
    unittest.main()

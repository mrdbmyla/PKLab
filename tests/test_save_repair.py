import random
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import save_fixtures as F
from save_fixtures import SE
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


def mon_fixes(rep, where):
    key = "mon:" + ".".join(map(str, where)) + ":"
    return {f["id"][len(key):]: f for f in rep["fixes"] if f["id"].startswith(key)}


def mon_entry(rep, where):
    return next(m for m in rep["mons"] if m["where"] == list(where))


class MonScanTests(unittest.TestCase):
    def test_clean_save_has_no_mon_issue(self):
        rep = R.diagnose_bytes(bytes(F.make_gen3(boxes={(0, 0): F.make_pk3(party=False)})), table=SE.base_table(3))
        self.assertEqual((rep["state"], rep["mons"], rep["fixes"]), ("ok", [], []))

    def test_wrong_checksum_with_plausible_data(self):
        pk = bytearray(F.make_pk3(party=False))
        pk[0x1C] ^= 1
        rep = R.diagnose_bytes(bytes(F.make_gen3(boxes={(2, 5): bytes(pk)})))
        self.assertEqual(mon_entry(rep, ("box", 2, 5))["issues"][0]["level"], "error")
        fixes = mon_fixes(rep, ("box", 2, 5))
        self.assertEqual(set(fixes), {"checksum", "remove"})
        self.assertFalse(fixes["checksum"]["default"] or fixes["remove"]["default"])
        self.assertEqual(rep["state"], "reparable")

    def test_game_flagged_bad_egg_can_only_be_removed(self):
        pk = bytearray(F.make_pk3(party=False))
        pk[0x13] |= 1
        rep = R.diagnose_bytes(bytes(F.make_gen3(boxes={(0, 1): bytes(pk)})))
        self.assertEqual(set(mon_fixes(rep, ("box", 0, 1))), {"remove"})

    def test_gen5_sanity_bad_egg_flag(self):
        pk = bytearray(F.make_pk45(5))
        pk[4] |= 4
        rep = R.diagnose_bytes(bytes(F.make_gen5("BW", party=[bytes(pk)])), "POKEMON B")
        self.assertEqual(set(mon_fixes(rep, ("party", 0))), {"remove"})

    def test_unknown_move_is_safe_default_fix(self):
        rep = R.diagnose_bytes(bytes(F.make_gen3(party=[F.make_pk3(moves=(33, 999))])))
        fixes = mon_fixes(rep, ("party", 0))
        self.assertTrue(fixes["moves"]["default"])
        self.assertNotIn("remove", fixes)

    def test_unknown_item_only_checked_against_rom_pockets(self):
        raw = bytes(F.make_gen3(party=[F.make_pk3(item=500)]))
        self.assertEqual(R.diagnose_bytes(raw)["mons"], [])
        rep = R.diagnose_bytes(raw, pockets={1: 1, 13: 2})
        self.assertTrue(mon_fixes(rep, ("party", 0))["item"]["default"])

    def test_level_checks_need_rom_table(self):
        pk = bytearray(F.make_pk3(level=5))
        pk[0x54] = 50
        raw = bytes(F.make_gen3(party=[bytes(pk)]))
        self.assertEqual(R.diagnose_bytes(raw)["mons"], [])
        rep = R.diagnose_bytes(raw, table=SE.base_table(3))
        self.assertTrue(mon_fixes(rep, ("party", 0))["level"]["default"])

    def test_species_outside_rom_table_proposes_removal_only(self):
        rep = R.diagnose_bytes(bytes(F.make_gen5("BW", party=[F.make_pk45(5, nat=600)])), "POKEMON B",
                               table={1: SE.base_table(5)[1]})
        fixes = mon_fixes(rep, ("party", 0))
        self.assertEqual(set(fixes), {"remove"})
        self.assertFalse(fixes["remove"]["default"])

    def test_randomized_but_valid_mon_is_not_flagged(self):
        pk = F.make_pk45(5, nat=150, moves=(1, 2, 3, 4), level=3, pid=0xABCD0001)
        rep = R.diagnose_bytes(bytes(F.make_gen5("BW", party=[pk])), "POKEMON B", table=SE.base_table(5))
        self.assertEqual(rep["mons"], [])

    def test_party_count_overflow(self):
        raw = F.make_gen5("BW", party=[F.make_pk45(5)])
        raw[0x18E04] = 9
        F.gen5_seal(raw, "BW")
        rep = R.diagnose_bytes(bytes(raw), "POKEMON B")
        self.assertIn("party_count", fix_ids(rep))

    def test_removal_is_never_default(self):
        pk = bytearray(F.make_pk45(5))
        pk[6] ^= 1
        rep = R.diagnose_bytes(bytes(F.make_gen5("BW", party=[bytes(pk)])), "POKEMON B")
        removes = [f for f in rep["fixes"] if f["id"].endswith(":remove")]
        self.assertTrue(removes)
        self.assertFalse(any(f["default"] for f in removes))


if __name__ == "__main__":
    unittest.main()

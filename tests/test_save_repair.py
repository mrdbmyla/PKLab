import random
import struct
import sys
import unittest
from pathlib import Path
from unittest import mock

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

    def test_japanese_save_with_both_slots_broken_gets_no_recalc(self):
        raw = F.make_gen3((5, 6), japanese=True)
        raw[0x1000 + 0x500] ^= 0xFF
        raw[0xE000 + 0x1000 + 0x500] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw))
        self.assertEqual((rep["state"], rep["fixes"]), ("non_pris_en_charge", []))

    def test_emerald_whose_random_key_is_one_is_refused(self):
        from test_save_blocks import emerald_with_key_one
        raw = bytes(emerald_with_key_one())
        for key in (None, "POKEMON EMER"):
            rep = R.diagnose_bytes(raw, key)
            self.assertEqual((rep["state"], rep["fixes"]), ("non_pris_en_charge", []), key)
        self.assertEqual(R.diagnose_bytes(bytes(F.make_gen3()), "POKEMON FIRE")["state"], "ok")

    def test_frlg_with_seven_party_members_is_not_taken_for_rse(self):
        raw = F.make_gen3((1, 2), count=7)
        self.assertEqual(SE.Gen3Save(raw).family, "FRLG")
        rep = R.diagnose_bytes(bytes(raw))
        self.assertEqual((rep["family"], rep["state"]), ("FRLG", "reparable"))
        self.assertIn("party_count", fix_ids(rep))

    def test_counter_wrap_only_from_ffffffff_to_zero(self):
        self.assertEqual(SE.Gen3Save(F.make_gen3((0xFFFFFFFF, 4))).slot, 0)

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

    def test_partial_save_layout_like_real_diamond_is_ok(self):
        raw = F.make_gen4("DP", general=((1, 2), (1, 1)), storage=(None, (1, 1)))
        raw[0x40000 + 0x20] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "POKEMON D")
        self.assertEqual((rep["state"], rep["fixes"]), ("ok", []))

    def test_hgss_newer_copy_with_altered_signature_means_previous_save(self):
        raw = F.make_gen4("HGSS", general=((1,), (2,)), storage=((1,), (2,)))
        F.gen4_block(raw, "HGSS", "general", 1, (2,), magic=0x11111111)
        rep = R.diagnose_bytes(bytes(raw), "POKEMON HG")
        self.assertEqual(rep["state"], "secours")
        self.assertNotIn("g4_recalc_general_1", fix_ids(rep))
        self.assertEqual(SE.Gen4Save(raw, "HGSS").blocks["general"], 0)

    def test_korean_save_is_refused(self):
        raw = F.make_gen4("PT")
        start, size = (0, 0xCF2C)
        raw[start + size - 8:start + size - 4] = (0x20070903).to_bytes(4, "little")
        rep = R.diagnose_bytes(bytes(raw), "POKEMON PL")
        self.assertEqual(rep["state"], "non_pris_en_charge")


class NdsIdentificationTests(unittest.TestCase):
    def test_black2_save_with_black_rom_is_refused_untouched(self):
        raw = F.make_gen5("B2W2")
        rep = R.diagnose_bytes(bytes(raw), "POKEMON B")
        self.assertEqual((rep["state"], rep["fixes"]), ("non_pris_en_charge", []))
        with self.assertRaises(ValueError):
            R.repair_bytes(bytes(raw), ["g5_table"], "POKEMON B")

    def test_black2_is_identified_without_rom(self):
        rep = R.diagnose_bytes(bytes(F.make_gen5("B2W2")))
        self.assertEqual((rep["family"], rep["state"]), ("B2W2", "ok"))

    def test_arbitrary_512k_file_is_never_repairable(self):
        rnd = random.Random(3)
        raw = bytes(rnd.getrandbits(8) for _ in range(0x80000))
        for key in (None, "POKEMON B", "POKEMON B2", "POKEMON PL", "POKEMON HG", "POKEMON D"):
            rep = R.diagnose_bytes(raw, key)
            self.assertEqual((rep["state"], rep["fixes"]), ("non_pris_en_charge", []), key)

    def test_gen4_family_contradicting_rom_is_refused(self):
        rep = R.diagnose_bytes(bytes(F.make_gen4("PT")), "POKEMON HG")
        self.assertEqual((rep["state"], rep["fixes"]), ("non_pris_en_charge", []))

    def test_gen2_and_gen3_contradicting_rom_are_refused(self):
        cases = ((F.make_gen2("C"), "GOLD"), (F.make_gen3((1, 2)), "POKEMON RUBY"),
                 (F.make_gen3((1, 2)), "POKEMON PL"), (F.make_gen5("BW"), "POKEMON FIRE"))
        for raw, key in cases:
            rep = R.diagnose_bytes(bytes(raw), key)
            self.assertEqual((rep["state"], rep["fixes"]), ("non_pris_en_charge", []), key)
        self.assertEqual(R.diagnose_bytes(bytes(F.make_gen3((1, 2))), "POKEMON FIRE")["state"], "ok")
        self.assertEqual(R.diagnose_bytes(bytes(F.make_gen2("C")), "CRYSTAL")["state"], "ok")

    def test_gen4_save_with_gen5_rom_is_refused(self):
        rep = R.diagnose_bytes(bytes(F.make_gen4("DP")), "POKEMON W")
        self.assertEqual((rep["state"], rep["fixes"]), ("non_pris_en_charge", []))


class Gen5DiagnoseTests(unittest.TestCase):
    def test_valid_save_is_ok(self):
        for fam, key in (("BW", None), ("BW", "POKEMON W"), ("B2W2", "POKEMON B2")):
            rep = R.diagnose_bytes(bytes(F.make_gen5(fam)), key)
            self.assertEqual((rep["gen"], rep["family"], rep["state"], rep["fixes"]), (5, fam, "ok", []), key)

    def test_b2w2_family_detected_without_key(self):
        rep = R.diagnose_bytes(bytes(F.make_gen5("B2W2")))
        self.assertEqual(rep["family"], "B2W2")

    def test_corrupt_main_block_with_sane_backup_offers_restore_never_checked(self):
        raw = F.make_gen5("BW")
        raw[0x3400 + 0x20] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "POKEMON B")
        self.assertEqual(rep["state"], "reparable")
        self.assertFalse(fix_ids(rep)["g5_restore_4"]["default"])
        self.assertNotIn("g5_checksum_4", fix_ids(rep))

    def test_only_the_stored_crc_is_damaged_keeps_recent_data(self):
        party = [F.make_pk45(level=30)]
        raw = F.make_gen5("BW", party=party)
        d = SE.GEN5_BLOCKS["BW"]["backup"]
        o, ln, chk, _ = SE.gen5_blocks("BW")[26]
        raw[d + o + 8:d + o + 8 + 220] = F.make_pk45(level=5)
        F.gen5_seal(raw, "BW", d)
        recent = bytes(raw[o:o + ln])
        raw[chk] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw), "POKEMON B")
        fixes = fix_ids(rep)
        self.assertTrue(fixes["g5_checksum_26"]["default"])
        self.assertFalse(fixes.get("g5_restore_26", {"default": False})["default"])
        out, after = R.repair_bytes(bytes(raw), [f["id"] for f in rep["fixes"] if f["default"]], "POKEMON B")
        self.assertEqual(out[o:o + ln], recent)
        self.assertEqual(after["state"], "ok")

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

    def test_corrupt_main_offers_only_the_restore(self):
        sv = R.g2_shell(bytes(F.make_gen2("C")), "C")
        sv.raw[sv.box_base(1)] = 25
        raw = bytearray(sv.finish())
        raw[0x2100] ^= 0xFF
        backup = bytes(raw[0x1209:0x1F0F])
        rep = R.diagnose_bytes(bytes(raw))
        self.assertEqual((rep["state"], set(fix_ids(rep))), ("secours", {"g2_restore_main"}))
        with self.assertRaises(ValueError):
            R.repair_bytes(bytes(raw), ["g2_box_count_1"])
        out, after = R.repair_bytes(bytes(raw), ["g2_restore_main"])
        self.assertEqual(out[0x1209:0x1F0F], backup)
        self.assertIn("g2_box_count_1", fix_ids(after))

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

    def test_move_beyond_vanilla_is_never_removed_by_default(self):
        for table in (None, SE.base_table(3)):
            rep = R.diagnose_bytes(bytes(F.make_gen3(party=[F.make_pk3(moves=(33, 355))])), table=table)
            fixes = mon_fixes(rep, ("party", 0))
            self.assertFalse(fixes["moves"]["default"])
            self.assertNotIn("remove", fixes)
        rep = R.diagnose_bytes(bytes(F.make_gen3(party=[F.make_pk3(moves=(33, 355))])))
        self.assertFalse(any(i["level"] == "error" for m in rep["mons"] for i in m["issues"]))
        self.assertEqual(rep["state"], "ok")

    def test_without_rom_no_pokemon_fix_is_pre_checked(self):
        pk = bytearray(F.make_pk3(nat=1, level=5))
        raw = F.make_gen3(party=[bytes(pk)])
        rep = R.diagnose_bytes(bytes(raw))
        self.assertFalse(any(f["default"] for f in rep["fixes"] if f["id"].startswith("mon:")))

    def test_unknown_item_only_checked_against_rom_pockets(self):
        raw = bytes(F.make_gen3(party=[F.make_pk3(item=500)]))
        self.assertEqual(R.diagnose_bytes(raw)["mons"], [])
        rep = R.diagnose_bytes(raw, pockets={1: 1, 13: 2})
        self.assertFalse(mon_fixes(rep, ("party", 0))["item"]["default"])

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

    def test_structure_and_mon_fixes_cannot_be_combined(self):
        egg = bytearray(F.make_pk3(pid=0x11111111))
        egg[0x13] |= 1
        raw = F.make_gen3((5, 6), party=[F.make_pk3(), bytes(egg)])
        raw[0xE000 + 0x1000 + 0x700] ^= 0xFF
        rep = R.diagnose_bytes(bytes(raw))
        ids = fix_ids(rep)
        self.assertIn("g3_recalc_slot1", ids)
        self.assertIn("mon:party.1:remove", ids)
        with self.assertRaises(ValueError):
            R.repair_bytes(bytes(raw), ["g3_recalc_slot1", "mon:party.1:remove"])
        raw5 = F.make_gen5("BW", party=[F.make_pk45(5, item=999)])
        raw5[0x3400 + 0x20] ^= 0xFF
        rep5 = R.diagnose_bytes(bytes(raw5), "POKEMON B", pockets={1: 1})
        self.assertIn("mon:party.0:item", fix_ids(rep5))
        self.assertFalse(any(f["default"] for f in rep5["fixes"] if f["id"].startswith("mon:")))
        with self.assertRaises(ValueError):
            R.repair_bytes(bytes(raw5), ["g5_restore_4", "mon:party.0:item"], "POKEMON B", pockets={1: 1})

    def test_new_error_counts_by_place_and_occurrence(self):
        issue = {"level": "error", "text": "Données illisibles (somme de contrôle fausse)."}
        before = {"structure": [], "mons": [{"where": ["box", 0, 1], "species": 1, "name": "", "issues": [issue]}]}
        moved = {"structure": [], "mons": [{"where": ["box", 0, 2], "species": 1, "name": "", "issues": [issue]}]}
        twice = {"structure": [], "mons": [{"where": ["box", 0, 1], "species": 1, "name": "", "issues": [issue, issue]}]}
        self.assertTrue(R.new_errors(before, moved))
        self.assertTrue(R.new_errors(before, twice))
        self.assertFalse(R.new_errors(before, before))

    def test_bytes_outside_fixed_zones_must_stay_identical(self):
        raw = F.make_gen5("BW", party=[F.make_pk45(5, item=999), F.make_pk45(5, pid=0x22222222)])
        args = (bytes(raw), ["mon:party.0:item"], "POKEMON B")
        kw = {"pockets": {1: 1}}
        real = R._apply

        def outside(raw, rep, chosen, table):
            out = bytearray(real(raw, rep, chosen, table))
            out[0x19400 + 0x10] ^= 1
            F.gen5_seal(out, "BW")
            return bytes(out)

        def other_mon(raw, rep, chosen, table):
            out = bytearray(real(raw, rep, chosen, table))
            head, blk, extra = SE.pk45_unpack(bytes(out[0x18E08 + 220:0x18E08 + 440]))
            struct.pack_into("<I", blk["A"], 8, 1234)
            out[0x18E08 + 220:0x18E08 + 440] = SE.pk45_pack(head, blk, extra)
            F.gen5_seal(out, "BW")
            return bytes(out)

        for bad in (outside, other_mon):
            with mock.patch.object(R, "_apply", bad):
                with self.assertRaises(ValueError):
                    R.repair_bytes(*args, **kw)
        out, after = R.repair_bytes(*args, **kw)
        self.assertEqual(after["mons"], [])

    def test_removal_is_never_default(self):
        pk = bytearray(F.make_pk45(5))
        pk[6] ^= 1
        rep = R.diagnose_bytes(bytes(F.make_gen5("BW", party=[bytes(pk)])), "POKEMON B")
        removes = [f for f in rep["fixes"] if f["id"].endswith(":remove")]
        self.assertTrue(removes)
        self.assertFalse(any(f["default"] for f in removes))

    def test_unknown_held_item_removal_is_never_default(self):
        for gen, raw in ((5, F.make_gen5("BW", party=[F.make_pk45(5, item=700)])),
                         (3, F.make_gen3(party=[F.make_pk3(item=380)]))):
            rep = R.diagnose_bytes(bytes(raw), "POKEMON B" if gen == 5 else None, pockets={1: 1})
            item = fix_ids(rep).get("mon:party.0:item")
            self.assertIsNotNone(item, gen)
            self.assertFalse(item["default"], gen)
            self.assertNotEqual(item["risk"], "sûr", gen)


class RepairTests(unittest.TestCase):
    def repair(self, raw, ids, key=None, **kw):
        out, after = R.repair_bytes(bytes(raw), ids, key, **kw)
        return out, after

    def test_gen3_recalc_newest_slot(self):
        raw = F.make_gen3((5, 6))
        raw[0xE000 + 0x1000 + 0x500] ^= 0xFF
        out, after = self.repair(raw, ["g3_recalc_slot1"])
        self.assertEqual(after["state"], "ok")
        self.assertEqual(SE.Gen3Save(out).slot, 1)

    def test_gen3_recalc_when_both_slots_broken(self):
        raw = F.make_gen3((5, 6))
        raw[0x1000 + 0x500] ^= 0xFF
        raw[0xE000 + 0x1000 + 0x500] ^= 0xFF
        out, after = self.repair(raw, ["g3_recalc_slot1"])
        self.assertEqual(after["state"], "ok")

    def test_gen3_keeps_flash_tail(self):
        raw = bytes(F.make_gen3((5, 6))) + b"\x42" * 16
        pk = bytearray(F.make_pk3(party=False))
        pk[0x1C] ^= 1
        raw = bytes(F.make_gen3((5, 6), boxes={(0, 0): bytes(pk)})) + b"\x42" * 16
        out, after = self.repair(raw, ["mon:box.0.0:checksum"])
        self.assertEqual(out[0x20000:], b"\x42" * 16)
        self.assertEqual((after["state"], after["mons"]), ("ok", []))

    def test_gen4_recalc_copy(self):
        raw = F.make_gen4("PT", general=((1, 3), (1, 2)))
        raw[0x20] ^= 0xFF
        out, after = self.repair(raw, ["g4_recalc_general_0"], "POKEMON PL")
        self.assertEqual(after["state"], "ok")
        self.assertEqual(SE.Gen4Save(out, "PT").blocks["general"], 0)

    def test_gen5_restore_block_from_backup(self):
        raw = F.make_gen5("BW")
        good = bytes(raw[0x3400:0x4400])
        raw[0x3400 + 0x20] ^= 0xFF
        out, after = self.repair(raw, ["g5_restore_4"], "POKEMON B")
        self.assertEqual(after["state"], "ok")
        self.assertEqual(out[0x3400:0x4400], good)

    def test_gen5_table(self):
        raw = F.make_gen5("B2W2")
        raw[0x25F00 + 8] ^= 0xFF
        out, after = self.repair(raw, ["g5_table"], "POKEMON W2")
        self.assertEqual(after["state"], "ok")

    def test_gen2_restore_main_keeps_rtc(self):
        raw = F.make_gen2("C")
        good = bytes(raw)
        raw[0x2100] ^= 0xFF
        out, after = self.repair(bytes(raw) + b"\x07" * 0x30, ["g2_restore_main"])
        self.assertEqual(after["state"], "ok")
        self.assertEqual(out[:0x8000], good)
        self.assertEqual(out[0x8000:], b"\x07" * 0x30)

    def test_gen2_box_count(self):
        raw = F.make_gen2("C")
        raw[2 * 0x2000 + 1 * 0x450] = 25
        out, after = self.repair(raw, ["g2_box_count_1"])
        self.assertEqual((after["state"], out[0x4450]), ("ok", 0))

    def test_gen7_recalc_may_rewrite_the_signature_only(self):
        import memecrypto
        for fam in ("SM", "USUM"):
            good = F.make_gen7(fam)
            self.assertEqual(R.diagnose_bytes(bytes(good))["state"], "ok", fam)
            raw = bytearray(good)
            raw[0x10] ^= 0xFF
            rep = R.diagnose_bytes(bytes(raw))
            self.assertEqual(set(fix_ids(rep)), {"ctr_recalc"}, fam)
            out, after = self.repair(raw, ["ctr_recalc"])
            self.assertEqual(after["state"], "ok", fam)
            self.assertTrue(memecrypto.check_save(out))
            at = memecrypto.SIZES[len(out)][0]
            diff = [i for i in range(len(out)) if out[i] != raw[i]]
            self.assertTrue(all(at <= i < at + 0x80 or i >= len(out) - 0x200 for i in diff), fam)

    def test_ctr_recalc_only_when_chosen(self):
        raw = F.make_gen6()
        raw[0x10] ^= 0xFF
        out, after = self.repair(raw, ["ctr_recalc"])
        self.assertEqual(after["state"], "ok")
        self.assertEqual(out[0x10], raw[0x10])

    def test_mon_moves_item_level_and_exp(self):
        table, pockets = SE.base_table(3), {1: 1}
        a = bytearray(F.make_pk3(moves=(33, 999)))
        b = bytearray(F.make_pk3(item=500, pid=0x11111111))
        c = bytearray(F.make_pk3(level=5, pid=0x22222222))
        c[0x54] = 50
        raw = F.make_gen3((5, 6), party=[bytes(a), bytes(b), bytes(c)])
        ids = ["mon:party.0:moves", "mon:party.1:item", "mon:party.2:level"]
        out, after = self.repair(raw, ids, table=table, pockets=pockets)
        self.assertEqual(after["mons"], [])
        party = SE.Gen3Save(out).party()
        self.assertEqual(party[0]["moves"], [33, 0, 0, 0])
        self.assertEqual(party[1]["item"], 0)
        self.assertEqual(party[2]["level"], 5)

    def test_pp_over_max_is_opt_in_and_clamped(self):
        head, sub, tail = SE.pk3_unpack(F.make_pk3(moves=(33,)))
        sub["A"][8] = 60
        raw = F.make_gen3((5, 6), party=[SE.pk3_pack(head, sub, tail)])
        fixes = mon_fixes(R.diagnose_bytes(bytes(raw)), ("party", 0))
        self.assertFalse(fixes["pp"]["default"])
        out, after = self.repair(raw, ["mon:party.0:pp"])
        self.assertEqual(SE.Gen3Save(out).party()[0]["pp"][0], SE._move_pp(3, 33))
        self.assertEqual(after["mons"], [])

    def test_mon_exp_over_cap(self):
        pk = SE.pk45_unpack(F.make_pk45(5))
        head, blk, extra = pk
        blk["A"][8:12] = (10 ** 7).to_bytes(4, "little")
        raw = F.make_gen5("BW", party=[SE.pk45_pack(head, blk, extra)])
        out, after = self.repair(raw, ["mon:party.0:exp"], "POKEMON B", table=SE.base_table(5))
        self.assertEqual(after["mons"], [])

    def test_remove_box_mon(self):
        pk = bytearray(F.make_pk3(party=False))
        pk[0x13] |= 1
        raw = F.make_gen3((5, 6), boxes={(1, 3): bytes(pk)})
        out, after = self.repair(raw, ["mon:box.1.3:remove"])
        self.assertEqual((after["state"], after["mons"]), ("ok", []))
        self.assertIsNone(SE.Gen3Save(out).pc()[0][1][3])

    def test_remove_party_mon_shifts(self):
        bad = bytearray(F.make_pk45(5, pid=0x1))
        bad[6] ^= 1
        raw = F.make_gen5("BW", party=[bytes(bad), F.make_pk45(5, nat=4, pid=0x2)])
        out, after = self.repair(raw, ["mon:party.0:remove"], "POKEMON B")
        self.assertEqual([m["species"] for m in SE.Gen5Save(out, "BW").party()], [4])
        self.assertEqual(after["state"], "ok")

    def test_party_count(self):
        raw = F.make_gen5("BW", party=[F.make_pk45(5)])
        raw[0x18E04] = 9
        F.gen5_seal(raw, "BW")
        out, after = self.repair(raw, ["party_count"], "POKEMON B")
        self.assertEqual((after["state"], out[0x18E04]), ("ok", 1))

    def test_unknown_fix_and_blank_are_refused(self):
        with self.assertRaises(ValueError):
            R.repair_bytes(bytes(F.make_gen3()), ["g3_recalc_slot0"])
        with self.assertRaises(ValueError):
            R.repair_bytes(b"\xFF" * 0x20000, ["g3_recalc_slot0"])

    def test_no_fix_returns_same_bytes(self):
        raw = bytes(F.make_gen3())
        self.assertEqual(R.repair_bytes(raw, [])[0], raw)


if __name__ == "__main__":
    unittest.main()

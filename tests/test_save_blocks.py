import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import save_fixtures as F
from save_fixtures import SE


class Gen4ActiveBlockTests(unittest.TestCase):
    def test_minor_counter_breaks_tie_on_major_counter(self):
        raw = F.make_gen4("PT", general=((1, 3), (1, 2)))
        sv = SE.Gen4Save(raw, "PT")
        self.assertEqual(sv.blocks["general"], 0)

    def test_newer_second_copy_is_selected(self):
        raw = F.make_gen4("DP", general=((1, 2), (1, 3)))
        sv = SE.Gen4Save(raw, "DP")
        self.assertEqual(sv.blocks["general"], 0x40000)

    def test_major_counter_wins_over_minor(self):
        raw = F.make_gen4("PT", general=((2, 0), (1, 9)), storage=((2, 1), None))
        sv = SE.Gen4Save(raw, "PT")
        self.assertEqual(sv.blocks["general"], 0)

    def test_corrupt_newer_copy_falls_back_to_valid_copy(self):
        raw = F.make_gen4("PT", general=((1, 3), (1, 2)))
        raw[0x20] ^= 0xFF
        sv = SE.Gen4Save(raw, "PT")
        self.assertEqual(sv.blocks["general"], 0x40000)

    def test_hgss_counter_is_the_footer_word_not_data(self):
        raw = F.make_gen4("HGSS", general=((0,), (1,)), storage=((0,), (1,)))
        start, size = SE.GEN4_LAYOUT["HGSS"]["general"]
        struct.pack_into("<I", raw, start + size - 0x14, 5)
        struct.pack_into("<H", raw, start + size - 2, SE._crc16_ccitt(bytes(raw[start:start + size - 0x10])))
        sv = SE.Gen4Save(raw, "HGSS")
        self.assertEqual(sv.blocks["general"], 0x40000)
        self.assertEqual(sv.blocks["storage"], 0x40000 + SE.GEN4_LAYOUT["HGSS"]["storage"][0])

    def test_altered_footer_signature_is_not_valid(self):
        for fam in ("PT", "DP", "HGSS"):
            raw = F.make_gen4(fam, general=((1, 3), (1, 2)), storage=((1, 1), (1, 1)))
            start, size = SE.GEN4_LAYOUT[fam]["general"]
            F.gen4_block(raw, fam, "general", 0, (2, 3) if fam != "HGSS" else (2,), magic=0x12345678)
            self.assertFalse(SE.gen4_block_ok(raw, fam, "general", start), fam)
            self.assertEqual(SE.Gen4Save(raw, fam).blocks["general"], 0x40000, fam)

    def test_wrong_block_id_is_not_valid(self):
        raw = F.make_gen4("PT")
        start, size = SE.GEN4_LAYOUT["PT"]["general"]
        raw[start + size - 4] = 1
        struct.pack_into("<H", raw, start + size - 2, SE._crc16_ccitt(bytes(raw[start:start + size - 0x14])))
        self.assertFalse(SE.gen4_block_ok(raw, "PT", "general", start))

    def test_counter_wrap_is_only_ffffffff_to_zero(self):
        self.assertEqual(SE.counter_cmp(0xFFFFFFFF, 4), 1)
        self.assertEqual(SE.counter_cmp(0, 0xFFFFFFFF), 1)
        self.assertEqual(SE.counter_cmp(0xFFFFFFFF, 0), -1)
        raw = F.make_gen4("PT", general=((0xFFFFFFFF, 1), (4, 1)), storage=((0xFFFFFFFF, 1), (4, 1)))
        self.assertEqual(SE.Gen4Save(raw, "PT").blocks["general"], 0)

    def test_platinum_general_and_boxes_must_agree(self):
        raw = F.make_gen4("PT", general=((2, 2), (3, 3)), storage=((2, 2), None))
        sel = SE.gen4_select(raw, "PT")
        self.assertEqual((sel["status"], sel["general"], sel["storage"]), ("secours", 0, 0))
        self.assertEqual(SE.Gen4Save(raw, "PT").blocks["general"], 0)

    def test_hgss_loads_both_blocks_from_one_coherent_copy(self):
        raw = F.make_gen4("HGSS", general=((5,), (4,)), storage=(None, (4,)))
        sel = SE.gen4_select(raw, "HGSS")
        self.assertEqual((sel["status"], sel["general"], sel["storage"]), ("secours", 1, 1))
        self.assertEqual(SE.Gen4Save(raw, "HGSS").blocks["general"], 0x40000)

    def test_incoherent_copies_are_an_error(self):
        raw = F.make_gen4("HGSS", general=((5,), None), storage=(None, (5,)))
        sel = SE.gen4_select(raw, "HGSS")
        self.assertEqual(sel["status"], "erreur")
        self.assertTrue(SE.Gen4Save(raw, "HGSS").problems)


class Gen3SlotTests(unittest.TestCase):
    def test_fixture_is_valid_frlg(self):
        sv = SE.Gen3Save(F.make_gen3((1, 2)))
        self.assertEqual((sv.slot, sv.family, sv.problems), (1, "FRLG", []))
        self.assertEqual(sv.party()[0]["species"], 1)

    def test_newer_slot_with_bad_checksum_is_not_used(self):
        raw = F.make_gen3((5, 6))
        raw[0xE000 + 0x1000 + 0x500] ^= 0xFF
        sv = SE.Gen3Save(raw)
        self.assertEqual(sv.slot, 0)
        self.assertEqual(sv.problems, [])

    def test_counter_rollover_prefers_zero(self):
        sv = SE.Gen3Save(F.make_gen3((0xFFFFFFFF, 0)))
        self.assertEqual(sv.slot, 1)


class Gen5BackupTests(unittest.TestCase):
    def test_corrupt_main_block_does_not_overwrite_sane_backup(self):
        for family in ("BW", "B2W2"):
            raw = F.make_gen5(family)
            d = SE.GEN5_BLOCKS[family]["backup"]
            good = bytes(raw[d + 0x3400:d + 0x4400])
            raw[0x3400 + 0x20] ^= 0xFF
            sv = SE.Gen5Save(raw, family)
            out = SE.save_bytes(sv, bytes(raw))
            self.assertEqual(out[d + 0x3400:d + 0x4400], good, family)
            self.assertTrue(all(SE.gen5_block_ok(out, d, b) for b in SE.gen5_blocks(family)), family)
            t0, tlen, tchk, _ = SE.gen5_blocks(family)[-1]
            self.assertEqual(out[d + t0 + 8:d + t0 + 10], out[d + 0x43F2:d + 0x43F4], family)

    def test_editing_an_initially_corrupt_block_is_refused_and_backup_kept(self):
        raw = F.make_gen5("BW")
        d = SE.GEN5_BLOCKS["BW"]["backup"]
        good = bytes(raw[d + 0x400:d + 0x1400])
        raw[0x400 + 0x900] ^= 0xFF
        sv = SE.Gen5Save(raw, "BW")
        SE.write_mon(sv, ("box", 0, 1), b"\x01" * 136)
        self.assertTrue(SE.gen5_block_ok(sv.raw, 0, SE.gen5_blocks("BW")[1]))
        with self.assertRaises(ValueError):
            SE.save_bytes(sv, bytes(raw))
        sv2 = SE.Gen5Save(raw, "BW")
        SE.write_mon(sv2, ("box", 2, 0), b"\x02" * 136)
        out = SE.save_bytes(sv2, bytes(raw))
        self.assertEqual(out[d + 0x400:d + 0x1400], good)
        self.assertEqual(out[0x400:0x1400], raw[0x400:0x1400])

    def assert_backup_table_coherent(self, out, family):
        d = SE.GEN5_BLOCKS[family]["backup"]
        blocks = SE.gen5_blocks(family)
        for o, ln, chk, mirror in blocks[:-1]:
            self.assertEqual(out[d + mirror:d + mirror + 2], out[d + chk:d + chk + 2], hex(o))
        self.assertTrue(SE.gen5_block_ok(out, d, blocks[-1]))

    def test_stale_main_table_entry_refuses_edit_and_keeps_backup(self):
        for family in ("BW", "B2W2"):
            t0, tlen, tchk, _ = SE.gen5_blocks(family)[-1]
            for reseal in (False, True):
                raw = F.make_gen5(family, party=[F.make_pk45(5)])
                raw[t0 + 2 * 5] ^= 0x5A
                if reseal:
                    struct.pack_into("<H", raw, tchk, SE._crc16_ccitt(bytes(raw[t0:t0 + tlen])))
                sv = SE.Gen5Save(raw, family)
                SE.set_money(sv, 4321)
                with self.assertRaises(ValueError, msg=(family, reseal)):
                    SE.save_bytes(sv, bytes(raw))

    def test_money_edit_keeps_backup_table_coherent(self):
        for family in ("BW", "B2W2"):
            raw = F.make_gen5(family, party=[F.make_pk45(5)])
            sv = SE.Gen5Save(raw, family)
            SE.set_money(sv, 4321)
            self.assert_backup_table_coherent(SE.save_bytes(sv, bytes(raw)), family)

    def test_valid_main_changes_reach_backup(self):
        raw = F.make_gen5("BW")
        d = SE.GEN5_BLOCKS["BW"]["backup"]
        sv = SE.Gen5Save(raw, "BW")
        SE.write_mon(sv, ("box", 0, 1), b"\x01" * 136)
        out = SE.save_bytes(sv, bytes(raw))
        self.assertEqual(out[d + 0x400 + 136:d + 0x400 + 272], b"\x01" * 136)
        self.assertTrue(all(SE.gen5_block_ok(out, d, b) for b in SE.gen5_blocks("BW")))


def emerald_with_key_one():
    raw = bytearray(b"\xFF" * 0x20000)
    data = F.gen3_slot_data()
    s1 = data[1]
    s1[0x234:0x234 + 4 + 100] = s1[0x34:0x34 + 4 + 100]
    s1[0x34:0x34 + 4 + 100] = bytes(104)
    struct.pack_into("<HH", s1, 0x34, 0x12, 0x2A1)
    for k in range(14):
        F.gen3_sector(raw, 0, k, k, 1, data.get(k))
    return raw


class EditorIdentityTests(unittest.TestCase):
    def test_ds_family_comes_from_the_save_not_the_rom(self):
        raw = bytes(F.make_gen5("B2W2", party=[F.make_pk45(5)]))
        sv = SE.open_save_bytes(raw, "POKEMON B")
        self.assertEqual((sv.gen, sv.family), (5, "B2W2"))
        self.assertTrue(sv.read_only)
        self.assertIn(SE.ROM_MISMATCH, sv.problems)
        SE.set_money(sv, 1234)
        with self.assertRaises(ValueError):
            SE.save_bytes(sv, raw)

    def test_gen4_save_with_gen5_rom_is_read_only(self):
        raw = bytes(F.make_gen4("PT"))
        sv = SE.open_save_bytes(raw, "POKEMON B")
        self.assertEqual((sv.gen, sv.family), (4, "PT"))
        self.assertTrue(sv.read_only)

    def test_matching_rom_stays_writable(self):
        for fam, key in (("BW", "POKEMON B"), ("B2W2", "POKEMON W2"), ("B2W2", None)):
            raw = bytes(F.make_gen5(fam, party=[F.make_pk45(5)]))
            sv = SE.open_save_bytes(raw, key)
            self.assertEqual((sv.family, sv.read_only, sv.problems), (fam, None, []), key)
            SE.set_money(sv, 1234)
            SE.save_bytes(sv, raw)
        sv = SE.open_save_bytes(bytes(F.make_gen4("PT")), "POKEMON PL")
        self.assertEqual((sv.family, sv.read_only), ("PT", None))

    def test_gen3_rom_contradiction_is_read_only(self):
        raw = bytes(F.make_gen3())
        for key, ro in (("POKEMON EMER", True), ("POKEMON RUBY", True), ("POKEMON FIRE", False),
                        ("POKEMON LEAF", False), (None, False)):
            sv = SE.open_save_bytes(raw, key)
            self.assertEqual((sv.family, bool(sv.read_only)), ("FRLG", ro), key)
        sv = SE.open_save_bytes(raw, "POKEMON EMER")
        SE.set_money(sv, 1)
        with self.assertRaises(ValueError):
            SE.save_bytes(sv, raw)

    def test_emerald_whose_random_key_is_one_is_not_written_as_frlg(self):
        raw = bytes(emerald_with_key_one())
        sv = SE.open_save_bytes(raw, None)
        self.assertTrue(sv.read_only)
        SE.set_money(sv, 1)
        with self.assertRaises(ValueError):
            SE.save_bytes(sv, raw)
        self.assertTrue(SE.open_save_bytes(raw, "POKEMON EMER").read_only)

    def test_write_save_leaves_file_untouched_on_mismatch(self):
        import tempfile
        raw = bytes(F.make_gen5("B2W2"))
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "s.sav"
            p.write_bytes(raw)
            sv = SE.open_save(str(p), "POKEMON B")
            SE.set_money(sv, 99)
            with self.assertRaises(ValueError):
                SE.write_save(sv, str(p))
            self.assertEqual(p.read_bytes(), raw)
            self.assertEqual(sorted(x.name for x in Path(d).iterdir()), ["s.sav"])


if __name__ == "__main__":
    unittest.main()

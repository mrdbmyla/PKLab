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
        raw = F.make_gen4("HGSS", general=((2, 0), (1, 9)), storage=((1, 1), None))
        sv = SE.Gen4Save(raw, "HGSS")
        self.assertEqual(sv.blocks["general"], 0)

    def test_corrupt_newer_copy_falls_back_to_valid_copy(self):
        raw = F.make_gen4("PT", general=((1, 3), (1, 2)))
        raw[0x20] ^= 0xFF
        sv = SE.Gen4Save(raw, "PT")
        self.assertEqual(sv.blocks["general"], 0x40000)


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

    def test_valid_main_changes_reach_backup(self):
        raw = F.make_gen5("BW")
        d = SE.GEN5_BLOCKS["BW"]["backup"]
        sv = SE.Gen5Save(raw, "BW")
        SE.write_mon(sv, ("box", 0, 1), b"\x01" * 136)
        out = SE.save_bytes(sv, bytes(raw))
        self.assertEqual(out[d + 0x400 + 136:d + 0x400 + 272], b"\x01" * 136)
        self.assertTrue(all(SE.gen5_block_ok(out, d, b) for b in SE.gen5_blocks("BW")))


if __name__ == "__main__":
    unittest.main()

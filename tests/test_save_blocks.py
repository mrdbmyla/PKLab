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


if __name__ == "__main__":
    unittest.main()

import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import coop_trade_files
import save_editor
from social_relay import SocialError


def pk5(species=1):
    blk = {c: bytearray(32) for c in "ABCD"}
    struct.pack_into("<H", blk["A"], 0, species)
    return save_editor.pk45_pack(struct.pack("<IHH", 0x12345678, 0, 0), blk, b"")


class Box:
    gen, family = 5, "B2W2"

    def __init__(self):
        self.raw = bytearray(0x80000)


class TradeMonSizeTests(unittest.TestCase):
    def test_valid_box_mon_is_accepted(self):
        self.assertEqual(len(pk5()), 136)
        self.assertEqual(coop_trade_files._valid_mon(pk5())["species"], 1)

    def test_oversized_mon_is_refused_before_touching_the_save(self):
        with self.assertRaises(SocialError):
            coop_trade_files._valid_mon(pk5() + bytes(96))

    def test_write_mon_never_changes_the_save_length(self):
        save = Box()
        with self.assertRaises(ValueError):
            save_editor.write_mon(save, ("box", 0, 0), pk5() + bytes(96))
        self.assertEqual(len(save.raw), 0x80000)


if __name__ == "__main__":
    unittest.main()

import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import cap_color as cap


def gbc():
    rom = bytearray(512)
    for row, transparent in enumerate((0x43fc, 0x6ffb, 0x61cf, 0x821)):
        for index, value in enumerate((0x4ff, 0x7d2a)):
            struct.pack_into("<4H", rom, 256 + row * 64 + index * 8, transparent, 0x2a7f, value, 0)
    return rom


def gba():
    rom = bytearray(512)
    for offset, tag in ((64, 0x1100), (72, 0x1110), (80, 0x1101)):
        struct.pack_into("<IH", rom, offset, 0x8000000 + 256, tag)
    struct.pack_into("<4H", rom, 256 + 20, 0x6ad6, 0x25bf, 0x1cf8, 0x2f7f)
    return rom


class CapTests(unittest.TestCase):
    def test_shared_obj_accent_only(self):
        for game in ("GOLD", "SILVER", "CRYSTAL"):
            changes = cap.handheld(gbc(), game, "blue")
            self.assertEqual(set(changes), {260 + 64*r + i for r in range(4)
                                            for i in ([0, 8] if game == "CRYSTAL" else [0])})

    def test_shared_firered_palette_once(self):
        self.assertEqual(len(cap.COLORS), 10)
        for color in cap.COLORS:
            changes = cap.handheld(gba(), "FIRERED", color)
            self.assertEqual(set(changes), {278, 280})
            self.assertNotEqual(changes[278], changes[280])
            self.assertTrue(all(0 < c < 32768 for c in changes.values()))

    def test_unknown_ambiguous_or_truncated(self):
        for rom, game in ((gbc()[:-60], "GOLD"), (gbc()*2, "SILVER"), (gba()[:280], "LEAFGREEN"),
                          (gba(), "EMERALD"), (gbc(), "UNKNOWN")):
            with self.assertRaises(ValueError):
                cap.handheld(rom, game, "blue")

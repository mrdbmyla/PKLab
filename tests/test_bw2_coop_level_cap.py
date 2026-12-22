import os
import struct
import sys
import unittest
from unittest.mock import patch

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path[:0] = [os.path.join(ROOT, "app"), os.path.join(ROOT, "tests")]

import bw2_coop_rom as coop
import level_cap_ds as L
import nds_rebuild as N
from test_level_cap_ds import CAPS, gen5

KEY = "POKEMON B2"
TABLE = 0x8000
FAT = 0xC000
FILES = {"a/0/5/6": 2}


def add_file(rom, index, data):
    at = (N._content_end(rom) + 0x1FF) & ~0x1FF
    rom[at:at + len(data)] = data
    struct.pack_into("<II", rom, FAT + 8 * index, at, at + len(data))


def coop_rom():
    rom = gen5(KEY, compressed=True)
    struct.pack_into("<4I", rom, 0x30, 0x7000, 0, 0, 0)
    struct.pack_into("<II", rom, 0x40, 0x7000, 0x10)
    struct.pack_into("<I", rom, 0x4C, 40)
    rom[FAT + 16:FAT + 40] = bytes(24)
    add_file(rom, 2, N.narc_pack([b"gym1", b"gym2"], b"BTNF" + struct.pack("<IHHI", 16, 4, 0, 1)))
    add_file(rom, 3, b"randomized")
    add_file(rom, 4, bytes(0x400))
    for number in range(L.OVERLAYS[KEY]):
        struct.pack_into("<I", rom, TABLE + 32 * number + 24, 4 if number == 36 else 1)
    struct.pack_into("<I", rom, 0x80, N._content_end(rom))
    return rom


class CoopLevelCapTests(unittest.TestCase):
    def digest(self, rom):
        with patch.object(coop, "file_id", lambda _, path: FILES.get(path, 3)), \
                patch.object(coop, "GYM_SCRIPTS", (0, 1)):
            return coop._layout_digest(rom, 0x800, 0)

    def capped(self):
        rom = coop_rom()
        log = []
        self.assertTrue(L.patch(rom, KEY, CAPS, log), log)
        return rom

    def test_level_cap_keeps_the_layout(self):
        rom, capped = coop_rom(), self.capped()
        self.assertNotEqual(rom, capped)
        self.assertEqual(self.digest(capped), self.digest(rom))
        self.assertTrue(L.patch(capped, KEY, [c + 1 for c in CAPS], []))
        self.assertEqual(self.digest(capped), self.digest(rom))

    def test_changed_battle_code_is_still_refused(self):
        wanted = self.digest(coop_rom())
        for offset in (0x700, 0x410):
            rom = self.capped()
            body = bytearray(N.overlay_read(rom, L.OVERLAYS[KEY]))
            body[offset] ^= 1
            N.overlay_write_compressed(rom, L.OVERLAYS[KEY], bytes(body))
            self.assertNotEqual(self.digest(rom), wanted)

    def test_forged_original_is_still_refused(self):
        wanted = self.digest(coop_rom())
        rom = self.capped()
        start = L._find_meta(N.overlay_read(rom, L.OVERLAYS[KEY]))[1][0]
        rom[start] ^= 1
        self.assertNotEqual(self.digest(rom), wanted)

    def test_consistent_forgery_is_still_refused(self):
        rom = coop_rom()
        wanted = self.digest(rom)
        body = bytearray(N.overlay_read(rom, L.OVERLAYS[KEY]))
        body[0x700] ^= 1
        N.overlay_write_compressed(rom, L.OVERLAYS[KEY], bytes(body))
        self.assertTrue(L.patch(rom, KEY, CAPS, []))
        self.assertIsNotNone(L.original_overlay(rom, KEY))
        self.assertNotEqual(self.digest(rom), wanted)

    def test_changes_elsewhere_are_still_refused(self):
        wanted = self.digest(coop_rom())
        for at in (TABLE + 32 * 5 + 4, TABLE + 32 * 167 + 4, N._fat(self.capped())[1][1][0], 0x4000 + 0x100):
            rom = self.capped()
            rom[at] ^= 1
            self.assertNotEqual(self.digest(rom), wanted, hex(at))


if __name__ == "__main__":
    unittest.main()

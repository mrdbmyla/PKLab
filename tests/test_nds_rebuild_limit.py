import os
import struct
import sys
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path[:0] = [os.path.join(ROOT, "app"), os.path.join(ROOT, "tests")]

import nds_rebuild as N
from test_level_cap_ds import make_rom

KEY = "POKEMON B2"
OVERLAY = 167
LIMIT = 0x80000


def noise(size, seed=1):
    out = bytearray()
    while len(out) < size:
        seed = seed * 1103515245 + 12345 & 0x7FFFFFFF
        out.append(seed >> 16 & 0xFF)
    return bytes(out)


def rom_with(unit, end=LIMIT, size=2 * LIMIT):
    arm9 = bytearray(noise(0x1000) + bytes(0x1000))
    struct.pack_into("<2I", arm9, 0x14, 0, 0)
    struct.pack_into("<I", arm9, 0x1C, 0xDEC00621)
    rom = make_rom(KEY, bytes(0x1000), arm9, unit=unit, compressed=True)
    rom.extend(b"\xFF" * (size - len(rom)))
    rom[0x3000:0x3010] = struct.pack("<IHH", 8, 0, 1) + b"\x01f\x01g\x00\xFF\xFF\xFF"
    struct.pack_into("<II", rom, 0x40, 0x3000, 0x10)
    after = N._fat(rom)[1][1][1]
    struct.pack_into("<I", rom, 0x4C, 24)
    struct.pack_into("<II", rom, 0xC010, after, after + 0x10)
    struct.pack_into("<I", rom, 0x210 if unit else 0x80, end)
    struct.pack_into("<HH", rom, 0x90, 1, 1)
    struct.pack_into("<H", rom, 0x15E, N.crc16(rom[:0x15E]))
    return rom


def move_file(rom):
    data = noise(0x3000)
    assert N.replace_file(rom, "g", data) == "déplacé"
    start, end = N._fat(rom)[1][1]
    assert rom[start:end] == data
    return end


def move_overlay(rom):
    body = noise(0x3000) + bytes(0x1000)
    N.overlay_write_compressed(rom, OVERLAY, body)
    assert N.overlay_read(rom, OVERLAY) == body
    return N._fat(rom)[1][0][1]


def move_arm9(rom):
    arm9, module = N.arm9_read(rom)
    arm9 += noise(0x5000, 7) + bytes(0x2000)
    N.arm9_write(rom, arm9, module)
    assert N.arm9_read(rom)[0][0x18:] == arm9[0x18:]
    offset, _, _, size = struct.unpack_from("<4I", rom, 0x20)
    return offset + size


MOVES = (move_file, move_overlay, move_arm9)


class RomLimitTests(unittest.TestCase):
    def assert_header(self, rom, limits):
        self.assertEqual(struct.unpack_from("<HH", rom, 0x90), limits)
        self.assertEqual(struct.unpack_from("<H", rom, 0x15E)[0], N.crc16(rom[:0x15E]))

    def test_moved_data_stays_below_the_readable_limit_on_dsi_enhanced_roms(self):
        for move in MOVES:
            with self.subTest(move.__name__):
                rom = rom_with(2)
                end = move(rom)
                self.assertGreater(end, LIMIT)
                self.assert_header(rom, (2, 2))

    def test_header_is_kept_when_the_data_still_fits(self):
        for move in MOVES:
            with self.subTest(move.__name__):
                rom = rom_with(2, end=0x20000)
                self.assertLess(move(rom), LIMIT)
                self.assert_header(rom, (1, 1))

    def test_plain_ds_roms_keep_their_header(self):
        for move in MOVES:
            with self.subTest(move.__name__):
                rom = rom_with(0)
                self.assertGreater(move(rom), LIMIT)
                self.assertEqual(struct.unpack_from("<HH", rom, 0x90), (1, 1))

    def test_a_higher_limit_is_never_lowered(self):
        rom = rom_with(2)
        struct.pack_into("<HH", rom, 0x90, 1, 9)
        move_file(rom)
        self.assert_header(rom, (2, 9))

    def test_file_already_out_of_reach_is_repaired_when_rewritten(self):
        rom = rom_with(2)
        move_file(rom)
        struct.pack_into("<HH", rom, 0x90, 1, 1)
        self.assertEqual(N.replace_file(rom, "g", noise(0x2000)), "en place")
        self.assert_header(rom, (2, 2))

    def test_full_rom_grows_to_a_power_of_two(self):
        for move in MOVES:
            for end in (LIMIT, LIMIT - 0x10):
                with self.subTest(move.__name__, end=end):
                    rom = rom_with(2, end=end, size=LIMIT)
                    move(rom)
                    self.assertEqual(len(rom), 2 * LIMIT)
                    self.assert_header(rom, (2, 2))


if __name__ == "__main__":
    unittest.main()

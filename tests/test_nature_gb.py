import os
import struct
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "app"))
import level_cap_gb as L
import nature_gb as N

SITES = (0x1002, 0x1088, 0x1104, 0x1182)
DIV = 0x20400
VIA = 0x2000C


def rom3(free=0x4000):
    r = bytearray(0x90000)
    r[0xA0:0xAC] = b"POKEMON RUBY"
    before = (b"\x82\x44\x2c\x19", b"\x82\x44\x43\x46\xdc\x19", b"\x82\x44\x2d\x19", b"\x82\x44\x43\x46\xdd\x19")
    for at, lead, reg in zip(SITES, before, (0x21, 0x21, 0x29, 0x29)):
        block = bytes([reg]) + b"\x88\x48\x01\x40\x1a\xff\x21" + N._bl(at + 8, DIV) + b"\x00\x06\x06\x0e"
        r[at - len(lead):at + 16] = lead + block
    r[VIA - 12:VIA + 4] = b"\x00\x47\xc0\x46\x08\x47\xc0\x46\x10\x47\xc0\x46\x18\x47\xc0\x46"
    r[0x80000:0x80000 + free] = b"\xff" * free
    return r


class NatureGb(unittest.TestCase):
    def refused(self, rom, game="RUBY"):
        before, log = bytes(rom), []
        self.assertFalse(N.patch(rom, game, log))
        self.assertEqual(bytes(rom), before)
        self.assertEqual(len(log), 1)
        self.assertTrue(log[0].startswith("Natures et talents : NON appliqués ("), log)

    def test_mark(self):
        self.assertEqual(N.mark(), 0)
        self.assertEqual(N.mark(None, None), 0)
        self.assertEqual(N.OFFSET, 3)
        values = {N.mark(n, a) for n in [None, *range(25)] for a in (None, 0, 1)}
        self.assertEqual(len(values), 78)
        self.assertTrue(all(0 <= v < 128 for v in values))
        self.assertEqual((N.mark(0), N.mark(24, 1), N.mark(None, 0)), (1, 25 | 64, 32))

    def test_mark_invalid(self):
        for bad in ((25, 0), (-1, 0), (3, 2), (3, -1), (True, 0), (3, True), ("3", 0)):
            with self.assertRaises(ValueError):
                N.mark(*bad)

    def test_sites_call_hook_and_nothing_else_changes(self):
        rom, old = rom3(), bytes(rom3())
        self.assertTrue(N.patch(rom, "RUBY", []))
        hook = rom.find(N.MAGIC) + len(N.MAGIC)
        allowed = set(range(hook - 8, hook + 2 * len(N.HOOK) + 8))
        for at, reg in zip(SITES, (4, 4, 5, 5)):
            allowed |= set(range(at, at + 16))
            move, load = struct.unpack_from("<HH", rom, at)
            self.assertEqual(move, 0x1C00 | reg << 3)
            self.assertEqual(load >> 8, 0x4B)
            literal = ((at + 6) & ~3) + (load & 0xFF) * 4
            self.assertEqual(struct.unpack_from("<I", rom, literal)[0], L.GBA + hook | 1)
            self.assertEqual(L._bl(rom, at + 4), VIA)
            self.assertEqual(rom[at + 8:at + 10], b"\x02\xe0")
        self.assertTrue({i for i in range(len(rom)) if rom[i] != old[i]} <= allowed)

    def test_twice_changes_nothing(self):
        rom = rom3()
        self.assertTrue(N.patch(rom, "RUBY", []))
        first = bytes(rom)
        self.assertTrue(N.patch(rom, "RUBY", []))
        self.assertEqual(bytes(rom), first)

    def test_missing_ambiguous_or_wrong_game(self):
        self.refused(bytearray())
        self.refused(bytearray(0x90000))
        self.refused(rom3(), "EMERALD")
        self.refused(rom3(), "CRYSTAL")
        for at in (SITES[0], SITES[1] - 6, SITES[2] + 9, SITES[3] + 14, VIA):
            rom = rom3()
            rom[at] ^= 0x01
            self.refused(rom)
        rom = rom3()
        rom[0x3000:0x3014] = rom[SITES[0] - 4:SITES[0] + 16]
        self.refused(rom)

    def test_no_room(self):
        self.refused(rom3(0x1100))

    def test_damaged_previous_patch(self):
        rom = rom3()
        self.assertTrue(N.patch(rom, "RUBY", []))
        rom[SITES[0] + 10] ^= 0x04
        self.refused(rom)


if __name__ == "__main__":
    unittest.main()

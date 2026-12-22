import os
import struct
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "app"))
import level_cap_gb as L

CAPS2 = [9, 16, 20, 25, 30, 35, 35, 40, 50, 50, 50, 50, 50, 50, 50, 58, 81]
CAPS3 = [15, 19, 24, 29, 31, 33, 42, 46, 58]
SITE2 = 0x3ED0A
CHAIN = 0x1000


def rom2(free=0x200):
    r = bytearray(b"\x01" * 0x80000)
    r[0x134:0x13F] = b"POKEMON_GLD"
    code = (b"\x3e\x01\xcd\x3a\x3a\x7e\xfe\x7e\xcc\x6f\x31\xf0\xb8\xea\x7f\xcf\xf0\xb7\xea\x7e\xcf\xfa\x05\xd0\x21\x8c\xdb"
            b"\xcd\x00\x10\x21\x00\x40\xcd\x00\x11" + b"\x01" * 30
            + b"\x19\x7e\xea\x60\xce\xcd\x24\x3a\xc5\x16\x64\x21\x55\x55\x3e\x14\xcf\xc1")
    at = SITE2 - 11
    r[at:at + len(code)] = code
    johto = b"\xfa\x7c\xd5\x57\xe6\x04\x87\x87\x47\x7a\xe6\x10\x0f\x0f\x4f"
    r[0x3EB00:0x3EB00 + len(johto)] = johto
    r[0x7BF00:0x7BF08] = b"\xfa\x7d\xd5\x47\xfa\x7c\xd5\x4f"
    for bank in (0x0F, 0x14):
        end = (bank + 1) * 0x4000
        r[end - free:end] = bytes(free)
    return r


def rom3(free=0x4000):
    r = bytearray(0x90000)
    r[0xA0:0xAC] = b"POKEMON EMER"

    def h(o, *v):
        struct.pack_into(f"<{len(v)}H", r, o, *v)

    def ldr(o, rd, lit, value):
        h(o, 0x4800 | rd << 8 | (lit - ((o + 4) & ~3)) >> 2)
        struct.pack_into("<I", r, lit, value)
    s = CHAIN
    r[s:s + 10] = L.G3_LOOP
    ldr(s + 0xC, 3, s + 0x40, L.GBA + 0x20000)
    ldr(s + 0x104, 5, s + 0x110, 0x0202449C)
    h(s + 0x12E, 0x7C01, 0x2064, 0x4348)
    ldr(s + 0x134, 1, s + 0x150, 0x020244EC)
    h(s + 0x136, 0x1840, 0x2138, 0xF000, 0xF87F, 0x2864, 0xD112)
    ldr(s + 0x296, 1, s + 0x2D0, 0x020241F0)
    h(s + 0x298, 0x4689)
    ldr(s + 0x29A, 0, s + 0x2D4, 0x02022FEC)
    h(s + 0x29C, 0x6801, 0x2001, 0x4001, 0x2900, 0xD02F)
    flag = (b"\x10\xb5\x00\x04\x04\x0c\x20\x1c\x00\xf0\x00\xf8\x00\x28\x09\xd0\x00\x78\x07\x21\x21\x40\x08\x41\x01\x21"
            b"\x08\x40\x00\x28\x01\xd0\x01\x20\x00\xe0\x00\x20\x10\xbc\x02\xbc\x08\x47")
    r[0x30000:0x30000 + len(flag)] = flag
    for k, top in enumerate(L.EXP_TOP):
        struct.pack_into("<I", r, 0x40000 + 404 * k + 400, top)
    struct.pack_into("<6I", r, 0x40000, 0, 1, 8, 27, 64, 125)
    r[0x80000:0x80000 + free] = b"\xff" * free
    return r


class LevelCapGb(unittest.TestCase):
    cases = (("GOLD", rom2, CAPS2), ("EMERALD", rom3, CAPS3))

    def refused(self, rom, game, caps):
        before, log = bytes(rom), []
        self.assertFalse(L.patch(rom, game, caps, log))
        self.assertEqual(bytes(rom), before)
        self.assertEqual(len(log), 1)
        self.assertTrue(log[0].startswith("Level cap : NON appliqué ("), log)

    def test_steps(self):
        for game in L.GAMES2 + L.GAMES3:
            self.assertEqual(len(L.STEPS[game]), 17 if game in L.GAMES2 else 9)
            self.assertIn(game, L.TITLES)

    def test_applied(self):
        for game, make, caps in self.cases:
            rom, log = make(), []
            size = len(rom)
            self.assertTrue(L.patch(rom, game, caps, log), log)
            self.assertEqual(len(rom), size)
            at = rom.find(L.MAGIC)
            self.assertEqual(list(rom[at + 8:at + 8 + len(caps)]), caps)
            self.assertIn(f"{len(caps) - 1} → niv. {caps[-1]}", log[0])

    def test_gold_jump_and_checksum(self):
        rom = rom2()
        self.assertTrue(L.patch(rom, "GOLD", CAPS2, []))
        code = rom.find(L.MAGIC) + 8 + 17
        self.assertEqual(rom[SITE2:SITE2 + 10],
                         bytes([0x3E, code // 0x4000, 0x21]) + struct.pack("<H", code % 0x4000 + 0x4000) + b"\xcf\0\0\0\0")
        self.assertEqual(struct.unpack_from(">H", rom, 0x14E)[0], (sum(rom) - rom[0x14E] - rom[0x14F]) & 0xFFFF)

    def test_emerald_jump_keeps_multi_exp_code(self):
        rom, old = rom3(), bytes(rom3())
        self.assertTrue(L.patch(rom, "EMERALD", CAPS3, []))
        code = rom.find(L.MAGIC) + L.CODE3
        site = CHAIN + 0x29A
        self.assertEqual(rom[site:site + 10], b"\xc0\x46\x00\x48\x00\x47" + struct.pack("<I", L.GBA + code | 1))
        self.assertEqual(rom[:site], old[:site])
        self.assertEqual(rom[site + 10:0x80000], old[site + 10:0x80000])

    def test_twice_updates_only_caps(self):
        for game, make, caps in self.cases:
            rom = make()
            self.assertTrue(L.patch(rom, game, caps, []))
            first = bytes(rom)
            self.assertTrue(L.patch(rom, game, caps, []))
            self.assertEqual(bytes(rom), first)
            self.assertTrue(L.patch(rom, game, [c + 1 for c in caps], []))
            at = first.find(L.MAGIC) + 8
            changed = {i for i in range(len(rom)) if rom[i] != first[i]} - {0x14E, 0x14F}
            self.assertEqual(changed, set(range(at, at + len(caps))))

    def test_caps_never_decrease(self):
        rom = rom3()
        self.assertTrue(L.patch(rom, "EMERALD", [15, 19, 12, 29, 20, 33, 42, 46, 58], []))
        at = rom.find(L.MAGIC) + 8
        self.assertEqual(list(rom[at:at + 9]), [15, 19, 19, 29, 29, 33, 42, 46, 58])

    def test_invalid_caps(self):
        for game, make, caps in self.cases:
            for bad in ([], None, caps[:-1], caps + [60], [0] + caps[1:], caps[:-1] + [101], ["9"] + caps[1:],
                        [9.5] + caps[1:], [True] + caps[1:]):
                self.refused(make(), game, bad)

    def test_missing_or_ambiguous_signature(self):
        self.refused(bytearray(0x80000), "GOLD", CAPS2)
        self.refused(bytearray(), "EMERALD", CAPS3)
        self.refused(rom2(), "PLATINUM", CAPS2)
        self.refused(rom2(), "SILVER", CAPS2)
        for game, make, caps, at in (("GOLD", rom2, CAPS2, SITE2), ("GOLD", rom2, CAPS2, 0x3EB03),
                                     ("GOLD", rom2, CAPS2, 0x7BF03), ("EMERALD", rom3, CAPS3, CHAIN),
                                     ("EMERALD", rom3, CAPS3, CHAIN + 0x29C), ("EMERALD", rom3, CAPS3, CHAIN + 0x12E),
                                     ("EMERALD", rom3, CAPS3, 0x30000), ("EMERALD", rom3, CAPS3, 0x40004)):
            rom = make()
            rom[at] ^= 0xFF
            self.refused(rom, game, caps)
        rom = rom3()
        rom[0x50000:0x5000A] = L.G3_LOOP
        self.refused(rom, "EMERALD", CAPS3)

    def test_no_room(self):
        rom = rom2(0x40)
        self.refused(rom, "GOLD", CAPS2)
        self.refused(rom3(0x1100), "EMERALD", CAPS3)

    def test_damaged_previous_patch(self):
        for game, make, caps in self.cases:
            rom = make()
            self.assertTrue(L.patch(rom, game, caps, []))
            rom[SITE2 + 3 if game == "GOLD" else CHAIN + 0x2A0] ^= 0xFF
            self.refused(rom, game, caps)


if __name__ == "__main__":
    unittest.main()

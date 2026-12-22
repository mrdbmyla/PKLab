import os
import struct
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "app"))
import level_cap_ctr as L
import nature_ctr as N

ENTRY, DRAW, CALLS = 0x40000, 0x40218, (0x41000, 0x41100, 0x41200, 0x41300)


def words(*w):
    return struct.pack(f"<{len(w)}I", *w)


def fake(family):
    code = bytearray(N.TEXT_END[family] + 0x1000)

    def put(at, *w):
        code[at:at + 4 * len(w)] = words(*w)
    put(ENTRY, *N.ENTRY)
    put(DRAW, *N.DRAW, *N.STORE, *N.TAIL)
    for at in CALLS:
        put(at - 32, 0xE1D420B2, 0xE1D410B6, 0xE5D43000, 0xE1D400B4, N.NOP, N.NOP, N.AND_LEVEL, N.AND_FORM,
            L.branch(at, ENTRY, "bl"))
    return code


class NatureCtrTest(unittest.TestCase):
    def refused(self, code, family, text):
        log = []
        self.assertEqual(N.patch(code, family, log), [])
        self.assertEqual(len(log), 1)
        self.assertTrue(log[0].startswith("Natures et talents : NON appliqués ("), log[0])
        self.assertIn(text, log[0])

    def test_write6(self):
        entry = bytearray(range(0x10, 0x20))
        entry[8:16] = bytes((250, 0x21, 50, 0, 6, 0, 1, 0))
        before = bytes(entry)
        N.write6(entry, 8, None, None)
        self.assertEqual(entry, before)
        self.assertEqual(N.read6(entry, 8), (None, 1))
        for nature in range(25):
            for ability in range(3):
                N.write6(entry, 8, nature, ability)
                self.assertEqual(N.read6(entry, 8), (nature, ability))
                self.assertEqual(entry[9] & 0x0F, 1)
                self.assertEqual(N.level6(entry, 8), 50)
        self.assertEqual(entry[8:16], bytes((250, 0x31, 50, 25, 6, 0, 1, 0)))
        self.assertEqual(entry[:8], before[:8])

    def test_write7(self):
        entry = bytearray(0x40)
        entry[0x20:0x22] = b"\x12\x0c"
        N.write7(entry, 0x20, None, None)
        self.assertEqual(entry[0x20:0x22], b"\x12\x0c")
        N.write7(entry, 0x20, 0, 2)
        self.assertEqual(entry[0x20:0x22], b"\x32\x00")
        N.write7(entry, 0x20, 24, 0)
        self.assertEqual(entry[0x20:0x22], b"\x12\x18")
        self.assertEqual(entry[:0x20] + entry[0x22:], bytes(0x3E))

    def test_invalid_values_leave_entry(self):
        for write in (N.write6, N.write7):
            for nature, ability in ((25, 0), (-1, 0), ("3", 0), (True, 0), (3, 3), (3, -1), (3, 1.0)):
                entry = bytearray(b"\x11" * 0x20)
                with self.assertRaises(ValueError):
                    write(entry, 0, nature, ability)
                self.assertEqual(entry, b"\x11" * 0x20)

    def test_native_games_need_no_patch(self):
        for family in N.NATIVE:
            log = []
            self.assertEqual(N.patch(b"", family, log), [])
            self.assertEqual(len(log), 1)
            self.assertNotIn("NON", log[0])

    def test_refusals(self):
        self.refused(b"", "BW", "non pris en charge")
        for family in N.TEXT_END:
            self.refused(b"", family, "trop court")
            self.refused(bytes(N.TEXT_END[family]), family, "introuvable")
            for at in (ENTRY, DRAW, DRAW + 20, CALLS[0], CALLS[1] - 8, CALLS[2] - 4, CALLS[3] - 32):
                code = fake(family)
                code[at:at + 4] = words(0xE1A05005)
                self.refused(code, family, "")
            code = fake(family)
            size = 4 * len(N.DRAW + N.STORE + N.TAIL)
            code[DRAW + 0x800:DRAW + 0x800 + size] = code[DRAW:DRAW + size]
            self.refused(code, family, "ambigu")
            code = fake(family)
            code[0x50000:0x50004] = words(L.branch(0x50000, ENTRY, "bl"))
            self.refused(code, family, "équipes")

    def test_records(self):
        for family in N.TEXT_END:
            code, log = fake(family), []
            before = bytes(code)
            records = N.patch(code, family, log)
            self.assertEqual(bytes(code), before)
            self.assertEqual([at for at, _ in records], [ENTRY + 16, DRAW + 20] + [at - 8 for at in CALLS])
            self.assertEqual(records[0][1], words(0xE20270FF))
            self.assertEqual(len(records[1][1]), 4 * len(N.STORE))
            self.assertTrue(all(data == words(N.NOP) for _, data in records[2:]))
            self.assertEqual(len(log), 1)
            self.assertNotIn("NON", log[0])

    def test_rewritten_block_branches(self):
        self.assertEqual(len(N.PATCHED), len(N.STORE))
        tail = 4 * len(N.STORE)
        targets = {i: L.branch_target(4 * i, w) for i, w in enumerate(N.PATCHED) if w >> 25 & 7 == 5}
        self.assertEqual(targets, {7: tail, 9: tail, 12: tail + 12})

    def test_outside_level_cap_padding(self):
        for family in N.TEXT_END:
            self.assertEqual(N.TEXT_END[family], L.TEXT_END[family])
            for at, data in N.patch(fake(family), family, []):
                self.assertLess(at + len(data), L.TEXT_END[family] - 0x1000)


if __name__ == "__main__":
    unittest.main()

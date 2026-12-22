import os
import struct
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "app"))
import level_cap_ctr as L

SETUP_AT, EGG_AT, GROW_AT, MIN_AT, FLAG_AT, TABLE_AT = 0x20000, 0x30000, 0x31000, 0x32000, 0x33000, 0x34000


def words(*w):
    return struct.pack(f"<{len(w)}I", *w)


def fake(family, free=0x140):
    code = bytearray(L.TEXT_END[family] + 0x2000)
    end = L.TEXT_END[family]
    code[end - 0x1000:end - free] = b"\x11" * (0x1000 - free)

    def put(at, *w):
        code[at:at + 4 * len(w)] = words(*w)
    six = family in L.FLAG
    put(EGG_AT, 0xE92D4070, 0xE1A04000, 0xE590000C, 0xE1A06001, 0xEB000100, 0xE1A05000, 0xE594000C, 0xEB000200, 0xE3560000)
    put(GROW_AT, 0xE92D4070, 0xE1A02001, 0xE59F6054, 0xE1A01000, 0xE2864018 if six else 0xE2864010, 0xE8940011, 0xEB000100)
    put(MIN_AT, 0xE3500064, 0x83A00064, 0xE1A01000, 0xE59F0004, 0xE590001C if six else 0xE5900014, 0xEA000100)
    put(FLAG_AT, 0xE3510000, 0xE92D4010, 0x0A00001D, 0xE3510A03)
    put(SETUP_AT, 0xE3A010D8, 0xEB000100, 0xE3500000, 0x05C4808C, 0x0A000002)
    if six:
        put(SETUP_AT - 0xDC, 0xE584507C)
        put(SETUP_AT + 0x44, 0xE5C400A3)
        add = (0xE2805A13, 0xE2855F52) if family == "XY" else (0xE2805801, 0xE2855DC5)
        put(SETUP_AT + 0x94, 0xE5950000, 0xE59F1050, *add, 0xE1A00005, L.branch(SETUP_AT + 0xA8, FLAG_AT, "bl"))
    else:
        put(SETUP_AT + 0x50, 0xE59F1000, L.BASE + TABLE_AT, 0xE7D10000, 0xE5C60000 | L.OBEY[family])
        put(SETUP_AT + 0x50, 0xE59F1020)
        put(SETUP_AT + 0x78, L.BASE + TABLE_AT)
        code[TABLE_AT:TABLE_AT + 6] = L.OBEY_LEVELS
    return code


def caps_for(family):
    return list(range(12, 12 + 5 * len(L.STEPS[family]), 5))


class LevelCapCtrTest(unittest.TestCase):
    def refused(self, code, family, caps, text=""):
        log = []
        self.assertEqual(L.patch(code, family, caps, log), [])
        self.assertEqual(len(log), 1)
        self.assertTrue(log[0].startswith("Level cap : NON appliqué ("), log[0])
        self.assertIn(text, log[0])

    def test_steps(self):
        for family, count in (("XY", 9), ("ORAS", 9), ("SM", 5), ("USUM", 5)):
            steps = L.STEPS[family]
            ids = [i for s in steps for i in s]
            self.assertEqual(len(steps), count)
            self.assertTrue(all(steps))
            self.assertEqual(len(ids), len(set(ids)))

    def test_branch_encoding(self):
        self.assertEqual(L.branch(0, 8), 0xEA000000)
        self.assertEqual(L.branch(0x1000, 0x1000), 0xEAFFFFFE)
        self.assertEqual(L.branch(0, 0x108, "bl"), 0xEB000040)
        self.assertEqual(L.branch(0x100, 0, "bne"), 0x1AFFFFBE)
        for src, dst in ((0, 0x1FFFFFC), (0x400000, 4), (0x40, 0x44)):
            self.assertEqual(L.branch_target(src, L.branch(src, dst)), dst)
        for src, dst in ((0, 2), (1, 4), (0, 0x2000008), (0x4000000, 0)):
            with self.assertRaises(L.CapError):
                L.branch(src, dst)

    def test_assemble_literals(self):
        blob = L.assemble("ldr r3 =EA000015\nbeq end\nldreq r3 =EA000015\nadr r0 caps\nend:\nb out", 0x40, {"out": 0x40}, [1, 2, 3])
        self.assertEqual(blob, words(0xE59F300C, 0x0A000001, 0x059F3004, 0xE28F0004, 0xEAFFFFFA, 0xEA000015) + b"\1\2\3\0")

    def test_missing_signature(self):
        for family in L.STEPS:
            caps = caps_for(family)
            self.refused(b"", family, caps, "trop court")
            self.refused(bytes(L.TEXT_END[family]), family, caps, "introuvable")
            for at in (SETUP_AT, EGG_AT, GROW_AT, MIN_AT):
                code = fake(family)
                code[at:at + 4] = bytes(4)
                self.refused(code, family, caps, "introuvable")

    def test_ambiguous_signature(self):
        for family in L.STEPS:
            code = fake(family)
            code[EGG_AT + 0x100:EGG_AT + 0x124] = code[EGG_AT:EGG_AT + 0x24]
            self.refused(code, family, caps_for(family), "ambigu")

    def test_progress_checks(self):
        for family in ("XY", "ORAS"):
            for at in (SETUP_AT - 0xDC, SETUP_AT + 0x44, SETUP_AT + 0x9C, SETUP_AT + 0xA8):
                code = fake(family)
                code[at:at + 4] = words(0xEB000000)
                self.refused(code, family, caps_for(family))
        for family in ("SM", "USUM"):
            for at in (SETUP_AT + 0x5C, TABLE_AT + 1):
                code = fake(family)
                code[at] ^= 1
                self.refused(code, family, caps_for(family), "tampons")

    def test_no_room(self):
        for family in L.STEPS:
            self.refused(fake(family, 0x80), family, caps_for(family), "place")

    def test_invalid_caps(self):
        for family in L.STEPS:
            good = caps_for(family)
            for caps in (None, [], good[:-1], good + [60], [0] + good[1:], [101] + good[1:], ["12"] + good[1:],
                         [True] + good[1:], [12.0] + good[1:]):
                self.refused(fake(family), family, caps, "plafonds")
        self.refused(b"", "BW", [10], "non pris en charge")

    def test_records(self):
        for family in L.STEPS:
            code, caps, log = fake(family), caps_for(family), []
            before = bytes(code)
            records = L.patch(code, family, caps, log)
            self.assertEqual(bytes(code), before)
            self.assertEqual(len(records), 2)
            (start, blob), (egg, jump) = records
            end = L.TEXT_END[family]
            self.assertEqual(start % 16, 0)
            self.assertTrue(end - 0x140 < start and start + len(blob) <= end)
            self.assertEqual(code[start:start + len(blob)], bytes(len(blob)))
            self.assertEqual(egg, EGG_AT)
            self.assertEqual(L.branch_target(egg, struct.unpack("<I", jump)[0]), start)
            self.assertIn(bytes(caps), blob[-16:])
            targets = {L.branch_target(start + i, w) for i, w in enumerate_words(blob) if w >> 24 in (0xEA, 0xEB)}
            wanted = {EGG_AT + 4, GROW_AT, MIN_AT} | ({FLAG_AT} if family in L.FLAG else set())
            self.assertEqual({t for t in targets if t < start}, wanted)
            self.assertEqual(len(log), 1)
            self.assertNotIn("NON", log[0])
            for c in caps:
                self.assertIn(str(c), log[0])

    def test_live_exp_share_patch_still_found(self):
        from azahar_reader import EXP_CHECK
        self.assertEqual(EXP_CHECK.pattern, L.SETUP.pattern)
        for family in L.STEPS:
            code = fake(family)
            code[SETUP_AT + 12:SETUP_AT + 20] = b"\x00\xf0\x20\xe3" * 2
            for at, data in L.patch(code, family, caps_for(family), []):
                code[at:at + len(data)] = data
            self.assertEqual([m.start() for m in EXP_CHECK.finditer(code)], [SETUP_AT])


def enumerate_words(blob):
    return [(i, struct.unpack_from("<I", blob, i)[0]) for i in range(0, len(blob), 4)]


if __name__ == "__main__":
    unittest.main()

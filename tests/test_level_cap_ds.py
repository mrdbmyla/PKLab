import os
import struct
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "app"))

import level_cap_ds as L
import nds_rebuild as N

ARM9 = 0x02000000
OVERLAY = 0x02020000


def put(buf, at, *parts):
    for part in parts:
        buf[at:at + len(part)] = part
        at += len(part)
    return at


def bl(at, target):
    return L._bl(at, target)


def make_rom(key, body, a9, unit=0, compressed=False, tail=0x4000):
    number = L.OVERLAYS[key]
    data = N.blz_compress(bytes(body)) if compressed else bytes(body)
    rom = bytearray(b"\xFF" * 0x40000)
    rom[:0x400] = bytes(0x400)
    rom[:len(key)] = key.encode()
    rom[0x12] = unit
    struct.pack_into("<4I", rom, 0x20, 0x4000, ARM9, ARM9, len(a9))
    rom[0x4000:0x4000 + len(a9)] = a9
    table = 0x8000
    struct.pack_into("<II", rom, 0x50, table, 32 * (number + 1))
    for i in range(number + 1):
        struct.pack_into("<8I", rom, table + 32 * i, i, 0, 0, 0, 0, 0, 0, 0)
    flags = 0x03000000 | len(data) if compressed else 0
    struct.pack_into("<8I", rom, table + 32 * number, number, OVERLAY, len(body), 0, 0, 0, 0, flags)
    struct.pack_into("<II", rom, 0x48, 0xC000, 16)
    start = 0x10000
    after = (start + len(data) + 0x1FF) & ~0x1FF
    struct.pack_into("<4I", rom, 0xC000, start, start + len(data), after, after + 0x10)
    rom[start:start + len(data)] = data
    rom[after:after + 0x10] = bytes(range(16))
    struct.pack_into("<I", rom, 0x80, after + 0x10)
    if unit:
        struct.pack_into("<H", rom, 0x90, 1)
    return rom


def gen4(key="POKEMON PL"):
    size = 0x400
    a9 = bytearray(0x1000)
    get, base, exp, count = ARM9 + 0x100, ARM9 + 0x200, ARM9 + 0x300, ARM9 + 0x400
    put(a9, 0x200, bytes.fromhex("38b5051c05210022"), bl(base + 8, get), bytes.fromhex("041c281ca1210022"),
        bl(base + 20, get), bytes.fromhex("011c201c"), bl(base + 28, exp), bytes.fromhex("38bd"))
    put(a9, 0x400, L.COUNT4_JOHTO if key in L.JOHTO else L.COUNT4)
    put(a9, 0x480, L.CLEARED4)
    put(a9, 0x800, struct.pack("<I", OVERLAY + size))
    put(a9, 0xC1C, struct.pack("<I", 0xDEC00621))
    body = bytearray(size)
    put(body, 0x40, bytes.fromhex("301c08210022"), bl(OVERLAY + 0x46, get), bytes.fromhex("1390301c"),
        bl(OVERLAY + 0x4E, base), bytes.fromhex("1399081ae06313990e980a181392"))
    put(body, 0x1C0, bytes.fromhex("0021"), bl(OVERLAY + 0x1C2, ARM9 + 0x700), bytes.fromhex("0a908420"))
    put(body, 0x200, bl(OVERLAY + 0x200, count), bytes.fromhex("082802db0cb00020f8bd0a980a26"),
        bl(OVERLAY + 0x212, count))
    return make_rom(key, body, a9)


def gen5(key="POKEMON B2", compressed=False):
    family = "B2W2" if key.endswith("2") else "BW"
    a9 = bytearray(0x1000)
    put(a9, 0xC1C, struct.pack("<I", 0xDEC00621))
    body = bytearray(0x800)
    if compressed:
        body += bytes(0x800)
    put(body, 0x20, L.MEMBER5)
    put(body, 0x40, bytes.fromhex("0068983000787047"))
    put(body, 0x60, bytes.fromhex("6868"), bl(OVERLAY + 0x62, OVERLAY + 0x40), bytes.fromhex("061c082e10d2381c0f21"),
        bl(OVERLAY + 0x70, OVERLAY + 0x60), bytes.fromhex("0004040c711c0a204843"))
    put(body, 0xA0, bytes.fromhex("f8b588b0051c141c2a7e0e1c642a00d310e0a8683168521c471810490790"
                                  "1204a889695c120c"), bl(OVERLAY + 0xC6, ARM9 + 0x300), bytes.fromhex("8742"))
    put(body, 0xFC, struct.pack("<I", 0x141))
    put(body, 0x120, bytes.fromhex("f0b58db000904068019102921d1c"))
    put(body, 0x160, bytes.fromhex("09980024002814d90c27261c7e43a859002808d021060198090e"),
        bl(OVERLAY + 0x17A, OVERLAY + 0x20), bytes.fromhex("0299aa19"), bl(OVERLAY + 0x182, OVERLAY + 0x60),
        bytes.fromhex("601c0004040c09988442ead30db0f0bd"))
    at = 0x400
    refs = []
    for name in L.NAMES5[family]:
        refs.append(OVERLAY + at)
        at = put(body, at, L._pad(name))
    for i, ref in enumerate(refs):
        put(body, 0x200 + 2 * i, bytes((((0x300 + 4 * i) - (0x200 + 2 * i + 4 & ~3)) // 4, 0x48)))
        put(body, 0x300 + 4 * i, struct.pack("<I", ref))
    return make_rom(key, body, a9, unit=2, compressed=compressed)


CAPS = [14, 22, 26, 32, 37, 41, 44, 50, 62]


class LevelCapDsTests(unittest.TestCase):
    def apply(self, rom, key, caps=CAPS):
        log = []
        return L.patch(rom, key, caps, log), log

    def overlay(self, rom, key):
        return N.overlay_read(rom, L.OVERLAYS[key])

    def assert_untouched(self, rom, key, caps=CAPS):
        before = bytes(rom)
        ok, log = self.apply(rom, key, caps)
        self.assertFalse(ok)
        self.assertEqual(bytes(rom), before)
        self.assertEqual(len(log), 1)
        self.assertTrue(log[0].startswith("Level cap : NON appliqué ("))

    def test_steps_cover_every_ds_game(self):
        self.assertEqual(set(L.STEPS), set(L.OVERLAYS))
        for key, steps in L.STEPS.items():
            self.assertEqual(len(steps), 17 if key in L.JOHTO else 9)
            self.assertTrue(all(step and all(type(t) is int and t > 0 for t in step) for step in steps))

    def test_gen4_hooks_the_gain_and_grows_the_overlay(self):
        rom = gen4()
        ok, log = self.apply(rom, "POKEMON PL")
        self.assertTrue(ok, log)
        body = self.overlay(rom, "POKEMON PL")
        self.assertEqual(len(body), 0x500)
        self.assertEqual(L._bl_target(body[0x46:0x4A], OVERLAY + 0x46), OVERLAY + 0x400)
        self.assertEqual(L._bl_target(body[0x404:0x408], OVERLAY + 0x404), ARM9 + 0x100)
        self.assertEqual(body[0x444], 0x0E + 5)
        self.assertEqual(body[0x400 + len(L.CODE4) + 4:][:9], bytes(CAPS))
        self.assertEqual(struct.unpack_from("<I", N.arm9_read(rom)[0], 0x800)[0], OVERLAY + 0x500)
        self.assertIn("titre de Maître", log[0])

    def test_hgss_counts_sixteen_badges_and_ignores_the_champion_flag(self):
        rom = gen4("POKEMON HG")
        caps = list(range(10, 27))
        ok, log = self.apply(rom, "POKEMON HG", caps)
        self.assertTrue(ok, log)
        body = self.overlay(rom, "POKEMON HG")
        self.assertEqual((body[0x418], body[0x41C], body[0x422]), (16, 16, 0xFF))
        self.assertEqual(body[0x400 + len(L.CODE4) + 4:][:17], bytes(caps))

    def test_gen5_uses_debug_strings_and_keeps_the_size(self):
        for key in ("POKEMON B", "POKEMON W2"):
            rom = gen5(key)
            size = len(self.overlay(rom, key))
            before = N.arm9_read(rom)[0]
            ok, log = self.apply(rom, key)
            self.assertTrue(ok, log)
            body = self.overlay(rom, key)
            self.assertEqual(len(body), size)
            self.assertEqual(N.arm9_read(rom)[0], before)
            self.assertEqual(body.count(L.KEPT5 + b"\0"), 1)
            self.assertEqual(L._bl_target(body[0x192:0x196], OVERLAY + 0x192), OVERLAY + 0x400)
            kept = OVERLAY + body.find(L.KEPT5)
            for i, name in enumerate(L.NAMES5["B2W2" if key.endswith("2") else "BW"]):
                want = kept if name == L.KEPT5 else kept + 5
                self.assertEqual(struct.unpack_from("<I", body, 0x300 + 4 * i)[0], want)

    def test_second_patch_only_updates_the_table(self):
        for key, make in (("POKEMON D", gen4), ("POKEMON B", gen5), ("POKEMON B2", gen5)):
            once, twice = make(key), make(key)
            other = [c + 3 for c in CAPS]
            self.assertTrue(self.apply(once, key, other)[0])
            self.assertTrue(self.apply(twice, key)[0])
            ok, log = self.apply(twice, key, other)
            self.assertTrue(ok, log)
            self.assertIn("mis à jour", log[0])
            self.assertEqual(self.overlay(once, key), self.overlay(twice, key))

    def test_missing_signature_changes_nothing(self):
        for at in (0x40, 0x200, 0x1C0):
            rom = gen4()
            rom[0x10000 + at] ^= 0xFF
            self.assert_untouched(rom, "POKEMON PL")
        for at in (0x20, 0x40, 0x60, 0xA0, 0x124, 0x160, 0x400):
            rom = gen5()
            rom[0x10000 + at] ^= 0xFF
            self.assert_untouched(rom, "POKEMON B2")

    def test_changed_arm9_routines_change_nothing(self):
        for at in (0x200, 0x400, 0x800):
            rom = gen4()
            rom[0x4000 + at] ^= 0xFF
            self.assert_untouched(rom, "POKEMON PL")

    def test_ambiguous_signature_changes_nothing(self):
        rom = gen4()
        rom[0x10000 + 0x300:0x10000 + 0x320] = rom[0x10000 + 0x40:0x10000 + 0x60]
        self.assert_untouched(rom, "POKEMON PL")
        rom = gen4()
        struct.pack_into("<I", rom, 0x4000 + 0x900, OVERLAY + 0x400)
        self.assert_untouched(rom, "POKEMON PL")

    def test_unexpected_use_of_the_strings_changes_nothing(self):
        rom = gen5()
        struct.pack_into("<I", rom, 0x10000 + 0x380, OVERLAY + 0x404)
        rom[0x10000 + 0x200:0x10000 + 0x228] = bytes(0x28)
        self.assert_untouched(rom, "POKEMON B2")

    def test_invalid_caps_change_nothing(self):
        for caps in ([], CAPS[:-1], CAPS + [70], [0] + CAPS[1:], [101] + CAPS[1:], [True] + CAPS[1:],
                     ["14"] + CAPS[1:], [14.0] + CAPS[1:], None, "123456789"):
            self.assert_untouched(gen4(), "POKEMON PL", caps)

    def test_wrong_game_or_garbage_is_refused(self):
        self.assert_untouched(gen4(), "POKEMON D")
        self.assert_untouched(gen4(), "POKEMON E")
        self.assert_untouched(bytearray(), "POKEMON PL")
        self.assert_untouched(gen4()[:0x9000], "POKEMON PL")

    def test_no_room_in_the_rom_changes_nothing(self):
        rom = gen4()
        end = N._content_end(rom)
        rom[end + 0x800] = 0
        self.assert_untouched(rom, "POKEMON PL")

    def test_trimmed_gen4_rom_is_extended(self):
        rom = gen4()
        del rom[N._content_end(rom):]
        ok, log = self.apply(rom, "POKEMON PL")
        self.assertTrue(ok, log)
        self.assertIn(L.MAGIC, self.overlay(rom, "POKEMON PL"))

    def test_original_overlay_is_proved_or_refused(self):
        key = "POKEMON B2"
        rom = gen5(key, compressed=True)
        self.assertIsNone(L.original_overlay(rom, key))
        start, end = N._fat(rom)[1][0]
        before, entry = bytes(rom[start:end]), bytes(rom[0x8000 + 32 * 167:0x8000 + 32 * 168])
        ok, log = self.apply(rom, key)
        self.assertTrue(ok, log)
        self.assertEqual(N._fat(rom)[1][0][0], start)
        found = L.original_overlay(rom, key)
        self.assertEqual((found["number"], found["file"], found["data"], found["entry"]), (167, 0, before, entry))
        at, source = L._find_meta(self.overlay(rom, key))
        rom[source[0]] ^= 1
        self.assertIsNone(L.original_overlay(rom, key))
        rom[source[0]] ^= 1
        body = bytearray(self.overlay(rom, key))
        body[0x700] ^= 1
        entry_at, values = L._overlay_entry(rom, 167)
        L._store_overlay(rom, 167, *L._pack(rom, bytes(body), values), 0)
        self.assertIsNone(L.original_overlay(rom, key))

    def test_backup_and_moved_overlay_do_not_collide(self):
        key = "POKEMON B2"
        rom = gen5(key, compressed=True)
        start, end = N._fat(rom)[1][0]
        before = bytes(rom[start:end])
        rom[start + 0x200:end + 0x200] = rom[start:end]
        struct.pack_into("<II", rom, 0xC008, start + 0x200, end + 0x200)
        struct.pack_into("<I", rom, 0x80, end + 0x200)
        N.overlay_write_compressed(rom, 167, N.blz_decompress(before))
        for caps in (CAPS, [c + 3 for c in CAPS]):
            ok, log = self.apply(rom, key, caps)
            self.assertTrue(ok, log)
            self.assertEqual(L.original_overlay(rom, key)["data"], before)
        kept = L._find_meta(self.overlay(rom, key))[1]
        self.assertGreaterEqual(N._content_end(rom), kept[1])


if __name__ == "__main__":
    unittest.main()

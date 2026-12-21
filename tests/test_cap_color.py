import struct
import sys
import unittest
import tempfile
import zlib
from unittest.mock import patch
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


def btx(name, pair, count):
    data = bytearray(1024 + count*512 + 32)
    struct.pack_into("<4s10xHI", data, 0, b"BTX0", 1, 20)
    struct.pack_into("<4sIIHHIIIHHIIIIIII", data, 20, b"TEX0", len(data)-20, 0, count*64, 64, 0, 1004,
                     0, 0, 0, 0, 0, 0, 0, 4, 920, len(data)-52)
    struct.pack_into("<BBHHHHH", data, 84, 0, count, 12+count*24, 0, 8, 8, 0)
    for i in range(count):
        struct.pack_into("<II", data, 96+i*8, (3<<26)+(2<<23)+(2<<20)+64*i, 0)
        struct.pack_into("16s", data, 96+8*count+i*16, f"{name}.{i}".encode())
    struct.pack_into("<BBHHHHHI16s", data, 940, 0, 1, 32, 0, 8, 4, 0, 0, name.encode())
    struct.pack_into("<HH", data, len(data)-22, *pair)
    return bytes(data)


def ds_rom(code, sprites, first, path):
    from nds_rebuild import narc_pack

    members = [btx("sphero", (0x25be, 0x1cf8), 24)] + [b""]*(first-1)
    members.extend(sprites)
    archive = narc_pack(members, b"BTNF\x08\0\0\0")
    data = bytearray(1024)
    data[12:15] = code
    struct.pack_into("<IIII", data, 64, 512, 256, 768, 8)
    struct.pack_into("<II", data, 768, 1024, 1024+len(archive))
    for i, part in enumerate(path):
        struct.pack_into("<IHH", data, 512+i*8, 64+32*i, 0, 0)
        pos = 576+32*i
        data[pos] = len(part) + (128 if i < len(path)-1 else 0)
        data[pos+1:pos+1+len(part)] = part
        if i < len(path)-1:
            struct.pack_into("<H", data, pos+1+len(part), 0xf001+i)
    return bytes(data) + archive


class CapTests(unittest.TestCase):
    def test_bps_overlap_is_rejected_before_writing(self):
        rom = bytearray(32)
        with self.assertRaises(ValueError):
            cap._bps(rom, {10: 123, 9: 456})
        self.assertEqual(rom, bytes(32))

    def test_sibling_ds_archives_skip_unrelated_suffixes(self):
        names = "hero heroine cyclehero cycleheroine swimhero swimheroine".split()
        for code, male, path in [(b"APA", (0x25be, 0x1cf8), b"data/mmodel/mmodel.narc"),
                                 (b"IPK", (0x12df, 0x11d7), b"a/0/8/1")]:
            sprites = [btx(name, (male, (0x7fbd, 0x6f39))[i % 2], (24, 16, 4)[i//2])
                       for i, name in enumerate(names)]
            rom = ds_rom(code, sprites, 2, path.split(b"/"))
            changes = cap.nds(rom, "red")
            self.assertEqual(len(changes), 12)
            self.assertGreater(min(changes), rom.find(b"BTX0", rom.find(b"BTX0")+4))

    def test_black_indexed_entries_and_bike_shade(self):
        sprites = [btx(name, pair, count) for pair in ((0x35bd, 0x3573), (0x4d7d, 0x4158))
                   for name, count in zip(("t4x4hero", "t4x4cycle", "t4x4swim"), (32, 16, 4))]
        path = b"a/0/4/9".split(b"/")
        with self.assertRaises(ValueError):
            cap.nds(ds_rom(b"IRB", sprites, 6, path), "pink")
        sprites[1] = btx("t4x4cycle", (0x35bd, 0x3554), 16)
        self.assertEqual(len(cap.nds(ds_rom(b"IRB", sprites, 6, path), "pink")), 12)

    def test_mgba_patch_keeps_original_name_and_size(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root, "test.gb")
            data = bytearray(512) + gbc()[256:]
            data[0x104:0x108] = bytes.fromhex("ceed6666")
            data[0x134:0x13f] = b"POKEMON_GLD"
            path.write_bytes(data)
            with cap.prepare(path, root, "mgba", "blue") as folder:
                raw = Path(folder, "cap.bps").read_bytes()
                self.assertEqual(raw[:9], b"BPS1\x00\x85\x00\x85\x80")
                expected = bytearray(data)
                for pos in range(516, 768, 64):
                    struct.pack_into("<H", expected, pos, cap.shade("blue"))
                self.assertEqual(struct.unpack("<III", raw[-12:]),
                                 tuple(zlib.crc32(x) for x in (data, expected, raw[:-4])))
                self.assertEqual(list(Path(folder).iterdir()), [Path(folder, "cap.bps")])
            self.assertEqual(path.read_bytes(), data)

    def test_ds_copy_atomic_same_basename_and_cleanup(self):
        with tempfile.TemporaryDirectory() as root, patch.object(cap, "nds", return_value={400: 123}):
            path = Path(root, "Été.2.nds")
            data = bytearray(512)
            data[12:15] = b"ADA"
            data[0x15c:0x15e] = b"\x56\xcf"
            path.write_bytes(data)
            path.with_suffix(".sav").write_bytes(b"keep")
            with cap.prepare(path, root, "melonds", "blue") as folder:
                self.assertEqual(Path(folder, path.name).read_bytes()[400], 123)
                self.assertEqual(len(list(Path(folder).iterdir())), 1)
            with patch("os.replace", side_effect=OSError), self.assertRaises(OSError):
                cap.prepare(path, root, "melonds", "blue")
            self.assertEqual(len(list(Path(root).iterdir())), 2)
            self.assertEqual(path.read_bytes(), data)
            self.assertEqual(path.with_suffix(".sav").read_bytes(), b"keep")

    def test_ds_texture_offsets_and_shuffled_palette(self):
        data = btx("swimhero", (0x1cf8, 0x25be), 4)
        edits = cap.texture(cap.TexSet(data), "swimhero", (0x25be, 0x1cf8), "blue", 4)
        self.assertEqual(edits, {3082: cap.shade("blue", .66), 3084: cap.shade("blue")})
        for raw, name in ((data[:-2], "swimhero"), (data, "heroine")):
            with self.assertRaises(ValueError):
                cap.texture(cap.TexSet(raw), name, (0x25be, 0x1cf8), "blue", 4)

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

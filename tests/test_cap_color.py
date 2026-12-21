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


class CapTests(unittest.TestCase):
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
        data = bytearray(4096)
        struct.pack_into("<4s10xHI", data, 0, b"BTX0", 1, 20)
        struct.pack_into("<4sIIHHIIIHHIIIIIII", data, 20, b"TEX0", 4076, 0, 256, 64, 0, 256,
                         0, 0, 0, 0, 0, 0, 0, 4, 192, 4044)
        struct.pack_into("<BBHHHHH", data, 84, 0, 4, 108, 0, 8, 8, 0)
        for i in range(4):
            struct.pack_into("<II", data, 96+i*8, (3<<26)+(2<<23)+(2<<20)+64*i, 0)
            struct.pack_into("16s", data, 128+i*16, f"swimhero.{i}".encode())
        struct.pack_into("<BBHHHHHI16s", data, 212, 0, 1, 32, 0, 8, 4, 0, 0, b"swimhero")
        struct.pack_into("<HH", data, 4074, 0x1cf8, 0x25be)
        edits = cap.texture(bytes(data), "swimhero", (0x25be, 0x1cf8), "blue", 4)
        self.assertEqual(edits, {4074: cap.shade("blue", .66), 4076: cap.shade("blue")})
        for raw, name in ((data[:-2], "swimhero"), (data, "heroine")):
            with self.assertRaises(ValueError):
                cap.texture(bytes(raw), name, (0x25be, 0x1cf8), "blue", 4)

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

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import shiny_patch as shiny


class ShinyCtr(unittest.TestCase):
    def test_existing_hooks_survive_the_shiny_copy(self):
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp, "cap.cxi")
            dst = Path(tmp, "shiny.cxi")
            code = b"\0\0\0\x0a" + bytes(20) + shiny.CTR_ROLL + shiny.CTR_LOOP + shiny.CTR_TEST
            cart = bytearray(0x800)
            cart[0x100:0x104] = b"NCCH"
            cart[0x18f] = 4
            cart[0x1a0] = 2
            cart[0x400:0x405] = b".code"
            cart[0x40c] = 128
            cart[0x600:0x600 + len(code)] = code
            src.write_bytes(cart)
            old = Path(tmp, "cap.cxi.exefsdir", "code.ips")
            old.parent.mkdir()
            hooks = b"PATCH\0\0\x50\0\x04hookEOF"
            old.write_bytes(hooks)
            shiny.make_shiny_rom(str(src), str(dst), "512", tmp)
            patch = shiny.ctr_patch(code, "512")[0]
            made = Path(tmp, "shiny.cxi.exefsdir", "code.ips")
            self.assertEqual(made.read_bytes(), hooks[:-3] + patch[5:])
            self.assertEqual(old.read_bytes(), hooks)
            another = Path(tmp, "another.cxi")
            for value in ("256", "4096"):
                with self.assertRaises(ValueError):
                    shiny.make_shiny_rom(str(dst), str(another), value, tmp)
            old.write_bytes(b"PATCH")
            with self.assertRaisesRegex(ValueError, "code.ips"):
                shiny.make_shiny_rom(str(src), str(another), "512", tmp)
            self.assertFalse(another.exists())

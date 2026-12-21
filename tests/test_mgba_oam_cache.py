import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class MgbaOamCacheTests(unittest.TestCase):
    def test_gen3_mask_reads_oam_once_per_frame(self):
        text = (ROOT / "mgba_gen3_bridge.lua").read_text(encoding="utf-8")
        mask = text.split("local function coopMask(", 1)[1].split("\nend", 1)[0]
        self.assertNotIn("oam:read16", mask)
        self.assertIn("coopOamSprites(", mask)
        cache = text.split("local function coopOamSprites(", 1)[1].split("\nend", 1)[0]
        self.assertIn("emu:currentFrame()", cache)
        self.assertEqual(text.count("oam:read16(8 * i)"), 1)


if __name__ == "__main__":
    unittest.main()

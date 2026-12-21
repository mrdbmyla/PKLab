import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class LayerImageTests(unittest.TestCase):
    def test_layer_image_is_read_once_per_layer(self):
        for name in ("mgba_gen3_bridge.lua", "mgba_gen2_bridge.lua"):
            text = (ROOT / name).read_text(encoding="utf-8")
            with self.subTest(name=name):
                self.assertIsNone(re.search(r"layer\.image\s*:", text))
                self.assertEqual(len(re.findall(r"\blayer\.image\b", text)), 2)
                self.assertIn("p.layerImage = p.layer.image", text)


if __name__ == "__main__":
    unittest.main()

import re
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "app"))
import cap_color


class CapSettings(unittest.TestCase):
    def test_select_matches_launch_palette(self):
        html = (ROOT / "pklab.html").read_text(encoding="utf-8")
        self.assertIn('for="capColor"', html)
        self.assertIn('aria-describedby="capHelp"', html)
        keys = re.search(r"const capKeys = \[(.*?)\]", html).group(1)
        self.assertEqual(re.findall(r'"([^"]*)"', keys), ["", *cap_color.COLORS])
        self.assertIn('localStorage.getItem("pklab.cap")', html)
        self.assertIn('localStorage.setItem("pklab.cap"', html)

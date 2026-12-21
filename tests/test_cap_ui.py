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

    def test_ignored_message_and_accent_help_in_every_language(self):
        html = (ROOT / "pklab.html").read_text(encoding="utf-8")
        block = html[html.index("if (data.capIgnored)"):]
        block = block[:block.index("[PKLAB_LANG]")]
        for text in ("Couleur non appliquée pour ce lancement.", "Color not applied for this launch.",
                     "Color no aplicado en este inicio."):
            self.assertIn(text, block)
        self.assertNotIn("indisponible pour cette ROM", html)
        for text in ("seul l’accent du couvre-chef change", "only the headwear accent changes",
                     "solo cambia el detalle del sombrero"):
            self.assertIn(text, html)

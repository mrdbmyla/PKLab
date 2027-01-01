import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class DpmTheme(unittest.TestCase):
    def setUp(self):
        self.html = (ROOT / "pklab.html").read_text(encoding="utf-8")
        self.social = (ROOT / "data" / "social.css").read_text(encoding="utf-8")

    def css(self):
        return (ROOT / "data" / "dpm.css").read_text(encoding="utf-8")

    def test_page_does_not_need_remote_fonts(self):
        for text in (self.html, self.social, self.css()):
            self.assertNotIn("fonts.googleapis.com", text)
            self.assertIsNone(re.search(r"Space Grotesk|IBM Plex Mono|Barlow Condensed", text))

    def test_theme_is_loaded_after_every_other_style(self):
        link = self.html.index('href="/data/dpm.css?v=2"')
        self.assertGreater(link, self.html.index('href="/data/social.css?v=2"'))
        self.assertGreater(link, self.html[:self.html.index("<body>")].rindex("</style>"))

    def test_theme_files_are_shipped(self):
        files = re.findall(r"url\([\"']?/(data/[^\"')]+)", self.css())
        self.assertIn("data/fonts/HankenGrotesk-Variable.ttf", files)
        outside_git = () if (ROOT / "data/snaps").is_dir() else ("data/snaps/",)
        for name in files:
            if name.startswith(outside_git):
                continue
            self.assertTrue((ROOT / name).is_file(), name)
        self.assertIn("SIL Open Font License", (ROOT / "data/fonts/HankenGrotesk-OFL.txt").read_text(encoding="utf-8"))

    def test_each_background_choice_has_its_own_colours(self):
        found = {m[1]: m[2] for m in re.finditer(r"html(\S*):root \{([^}]*--bg:[^}]*)\}", self.css())}
        self.assertEqual({"", '[data-fond="noir"]', '[data-fond="clair"]'}, set(found))
        self.assertEqual(3, len({re.search(r"--bg: ([^;]+)", v)[1] for v in found.values()}))
        for selector, block in found.items():
            for name in ("--window", "--text", "--accent", "--accent-tx", "--bleu", "--rouge", "--ok", "--bad", "color-scheme"):
                self.assertIn(name + ":", block, selector)


if __name__ == "__main__":
    unittest.main()

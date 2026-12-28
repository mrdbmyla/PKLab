import colorsys
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def rgb(code):
    return [int(code[i:i + 2], 16) / 255 for i in (1, 3, 5)]


def light(code):
    return sum(k * (v / 12.92 if v <= .04045 else ((v + .055) / 1.055) ** 2.4)
               for k, v in zip((.2126, .7152, .0722), rgb(code)))


def contrast(a, b):
    a, b = sorted((light(a), light(b)))
    return (b + .05) / (a + .05)


class Teintes(unittest.TestCase):
    def setUp(self):
        self.html = (ROOT / "pklab.html").read_text(encoding="utf-8")
        self.games = self.table("TEINTES_JEU")
        self.fixed = self.table("TEINTES")

    def table(self, name):
        body = re.search(r"const " + name + r" = \{(.*?)\};", self.html, re.S)[1]
        return {k: (a, b) for k, a, b in re.findall(r'"([^"]+)": \["(#\w{6})", "(#\w{6})"\]', body)}

    def test_every_game_has_a_colour(self):
        games = re.search(r"const GAMES = \[(.*?)\];", self.html, re.S)[1]
        self.assertEqual(set(re.findall(r'value: "([^"]+)"', games)), set(self.games))

    def test_colours_stay_readable_on_the_three_backgrounds(self):
        for name, (dark, clear) in {**self.games, **self.fixed}.items():
            for plate in ("#252937", "#242428"):
                self.assertGreaterEqual(contrast(dark, plate), 4.5, name)
            for plate in ("#ffffff", "#dfe2ea"):
                self.assertGreaterEqual(contrast(clear, plate), 4.5, name)

    def test_no_colour_is_yellow(self):
        for name, (dark, _) in {**self.games, **self.fixed}.items():
            hue = colorsys.rgb_to_hls(*rgb(dark))[0] * 360
            self.assertFalse(36 <= hue <= 75, name)

    def test_theme_is_randomized_once_per_page_session(self):
        self.assertRegex(self.html, r'(?s)function initialiserThemeAleatoire\(\).*?sessionStorage\.getItem\("pklab\.themeSession"\)')
        self.assertRegex(self.html, r'(?s)function initialiserThemeAleatoire\(\).*?sessionStorage\.setItem\("pklab\.themeSession", "1"\)')
        self.assertRegex(self.html, r'(?s)function initialiserThemeAleatoire\(\).*?localStorage\.setItem\("pklab\.fond"')
        self.assertRegex(self.html, r'(?s)function initialiserThemeAleatoire\(\).*?localStorage\.setItem\("pklab\.teinte"')

    def test_settings_name_every_colour_in_each_language(self):
        lists = re.findall(r"teintes: \{([^}]*)\}", self.html)
        self.assertEqual(3, len(lists))
        for body in lists:
            self.assertEqual({"jeu", *self.fixed}, set(re.findall(r'(\w+): "', body)))


if __name__ == "__main__":
    unittest.main()

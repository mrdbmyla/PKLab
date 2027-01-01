import json
import re
import unittest
from pathlib import Path

DATA = Path(__file__).resolve().parents[1] / "data"
NO_PICTURE = {"Crok’Argenta"}


class HeldItems(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = json.loads((DATA / "held_items.json").read_text("utf-8"))
        cls.games = {int(path.stem[3:]): set(json.loads(path.read_text("utf-8"))["items"].values()) for path in DATA.glob("fiche/vg_*.json")}

    def text(self, name, lang, group):
        return [text for start, text in self.data["items"][name][lang] if start <= group][-1]

    def test_every_item_of_every_game_has_a_picture_and_three_texts(self):
        self.assertEqual(len(self.games), 14)
        cells = self.data["columns"] * self.data["rows"]
        for group, names in self.games.items():
            for name in names:
                with self.subTest(group=group, name=name):
                    picture = self.data["items"][name]["pic"]
                    self.assertTrue(name in NO_PICTURE if picture is None else 0 <= picture < cells)
                    for lang in ("fr", "en", "es"):
                        self.assertTrue(self.text(name, lang, group).strip())

    def test_texts_are_clean_and_never_repeated(self):
        for name, item in self.data["items"].items():
            for lang in ("fr", "en", "es"):
                texts = [text for _, text in item[lang]]
                starts = [start for start, _ in item[lang]]
                self.assertEqual(starts, sorted(set(starts)))
                self.assertFalse([a for a, b in zip(texts, texts[1:]) if a == b], name)
                for text in texts:
                    self.assertNotRegex(text, r"[\u00ad\u200b\r\n\t\[\]<>]|  |^ | $|\w- (?!(and|or)\b)", name)

    def test_effects_follow_the_generation(self):
        self.assertNotIn("Attaque", self.text("Balle Lumière", "fr", 6))
        self.assertIn("Attaque", self.text("Balle Lumière", "fr", 9))
        self.assertIn("without battling", self.text("Multi Exp", "en", 14))
        self.assertIn("all the Pokémon", self.text("Multi Exp", "en", 15))
        self.assertIn("Aucun effet", self.text("Croc Dragon", "fr", 4))
        self.assertIn("DRAGON", self.text("Croc Dragon", "fr", 5))
        self.assertIn("Ataque Especial", self.text("Rosée Âme", "es", 16))
        self.assertIn("Psíquico", self.text("Rosée Âme", "es", 17))

    def test_texts_borrowed_from_another_generation_are_listed(self):
        ours = {"Croc Dragon", "Écaille Draco"}
        for name in self.games[4]:
            with self.subTest(name=name):
                other = self.data["items"][name].get("other", {})
                mine = name in ours or re.match(r"C[TS]\d", name)
                for lang in ("fr", "en", "es"):
                    self.assertEqual([group for group in other.get(lang, []) if group < 5], [] if mine else [group for group in (3, 4) if name in self.games[group]])

    def test_page_reads_the_generated_files(self):
        page = (DATA.parent / "pklab.html").read_text("utf-8")
        self.assertIn('fetch("/data/held_items.json")', page)
        self.assertEqual(len(re.findall("/data/ui/held_items.png", page)), 2)


if __name__ == "__main__":
    unittest.main()

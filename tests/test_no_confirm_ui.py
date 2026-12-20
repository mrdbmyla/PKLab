import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class NoConfirmTests(unittest.TestCase):
    def test_reversible_actions_do_not_ask_the_browser(self):
        html = (ROOT / "pklab.html").read_text(encoding="utf-8")
        social = (ROOT / "data" / "social.js").read_text(encoding="utf-8")
        for text in ("à la corbeille ?", "Supprimer le préréglage", "Effacer tout le Pokédex", "Retirer ce Pokémon de"):
            self.assertNotIn(text, html)
        for text in ("Le groupe sera perdu et les Pokémon liés", "Effacer ta capture pour cette zone"):
            self.assertNotIn(text, social)


if __name__ == "__main__":
    unittest.main()

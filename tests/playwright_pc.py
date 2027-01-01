import json
import os
import unittest
from pathlib import Path
from urllib.parse import urlsplit

import playwright_library
from playwright.sync_api import sync_playwright
from playwright_cards import PARTY, SCENES

if os.environ.get("PKLAB_TEST_HTML"):
    playwright_library.HTML = Path(os.environ["PKLAB_TEST_HTML"])

INIT = "for (const [k,v] of Object.entries({welcomed:1,langChosen:1,seenVersion:'1.0.7',lang:'%s'})) localStorage.setItem('pklab.'+k,v)"
BUSY = "Le jeu est occupé : finis ton pas, ferme le menu ou le dialogue, puis réessaie"
WORDS = {
    "fr": ("Accéder au PC", "Boîtes Pokémon du jeu", "Impossible en ce moment", "PC ouvert !", BUSY),
    "en": ("Open the PC", "In-game Pokémon Boxes", "Not available right now", "PC opened!", "The game is busy: finish your step, close the menu or dialogue, then try again"),
    "es": ("Acceder al PC", "Cajas Pokémon del juego", "No disponible ahora mismo", "¡PC abierto!", "El juego está ocupado: termina el paso, cierra el menú o el diálogo y vuelve a intentarlo"),
}


class PcButton(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(cls.browser.close)

    def open(self, pc, lang="fr", width=1920):
        self.pc, self.given = pc, []
        self.answer = {"ok": True, "error": None}
        page = self.browser.new_page(viewport={"width": width, "height": 1009}, locale="fr-FR", service_workers="block")
        self.addCleanup(page.close)

        def answer(route):
            path = urlsplit(route.request.url).path
            if path == "/pokemon_battle_data.json":
                return route.fulfill(json={"game": "POKEMON B2", "romFiche": None, "updated": 1, "tick": 1, "playerMons": PARTY, "gameRatio": 2 / 3, **SCENES["repos"]})
            if path == "/api/cheats":
                cheats = [{"key": k, "label": label} for k, label in (("master_ball", "Master Ball"), ("rare_candy", "Super Bonbon"), ("money", "Argent"), ("heal", "Soigner l'équipe"), ("repel", "Repousse"))]
                return route.fulfill(json={"cheats": cheats + [{"key": "exp_share", "label": "Multi Exp", "on": False}] + ([self.pc] if self.pc else [])})
            if path == "/api/give-cheat":
                self.given.append(json.loads(route.request.post_data))
                return route.fulfill(json=self.answer)
            return playwright_library.respond(route)

        page.context.route("**/*", answer)
        page.add_init_script(INIT % lang)
        page.goto(playwright_library.ORIGIN + "/pklab.html")
        page.evaluate("hideLibraryScreen()")
        page.wait_for_selector("[data-cheat=exp_share]", state="attached")
        page.evaluate("document.getElementById('cheatPanel').classList.remove('collapsed')")
        page.wait_for_timeout(600)
        return page

    def test_the_button_is_right_under_exp_share_in_each_language(self):
        for lang, (label, boxes, _, opened, busy) in WORDS.items():
            with self.subTest(lang=lang):
                page = self.open({"key": "pc", "label": "Accéder au PC"}, lang)
                button = page.locator("[data-cheat=pc]")
                self.assertEqual(button.locator("b").inner_text(), label)
                self.assertEqual(button.locator("small").inner_text(), boxes)
                self.assertEqual(button.get_attribute("aria-label"), label)
                keys = page.evaluate("[...document.querySelectorAll('[data-cheat]')].map(b => b.dataset.cheat)")
                self.assertEqual(keys[:3], ["exp_share", "pc", "heal"])
                above, here = page.locator("[data-cheat=exp_share]").bounding_box(), button.bounding_box()
                self.assertGreaterEqual(here["y"], above["y"] + above["height"])
                self.assertAlmostEqual(here["x"], above["x"], delta=1)
                self.assertTrue(page.evaluate("document.querySelector('[data-cheat=pc] img').naturalWidth > 0"))
                shots = os.environ.get("PKLAB_SHOTS")
                if shots:
                    page.locator("#cheatPanel").screenshot(path=os.path.join(shots, f"bouton_{lang}.png"))
                button.click()
                page.wait_for_function("document.getElementById('cheatMsg').textContent")
                self.assertEqual(page.locator("#cheatMsg").inner_text(), opened)
                self.assertEqual(self.given, [{"cheat": "pc"}])
                page.wait_for_timeout(1700)
                self.answer = {"ok": False, "error": BUSY}
                button.click()
                page.wait_for_function("document.getElementById('cheatMsg').textContent")
                self.assertEqual(page.locator("#cheatMsg").inner_text(), busy)
                page.close()

    def test_a_busy_game_disables_the_button_and_an_unknown_one_hides_it(self):
        page = self.open({"key": "pc", "label": "Accéder au PC", "off": True})
        button = page.locator("[data-cheat=pc]")
        self.assertTrue(button.is_disabled())
        self.assertEqual(button.locator("small").inner_text(), WORDS["fr"][2])
        self.pc = {"key": "pc", "label": "Accéder au PC"}
        page.wait_for_function("!document.querySelector('[data-cheat=pc]').disabled", timeout=8000)
        self.pc = None
        page.wait_for_function("!document.querySelector('[data-cheat=pc]')", timeout=8000)
        self.assertEqual(page.locator("[data-cheat=exp_share]").count(), 1)


if __name__ == "__main__":
    unittest.main()

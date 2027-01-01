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
    "fr": ("Accéder au PC", "Boîtes Pokémon du jeu", "Impossible en ce moment", "PC ouvert. Pense à sauvegarder dans le jeu après.", BUSY),
    "en": ("Open the PC", "In-game Pokémon Boxes", "Not available right now", "PC opened. Remember to save in the game afterwards.", "The game is busy: finish your step, close the menu or dialogue, then try again"),
    "es": ("Acceder al PC", "Cajas Pokémon del juego", "No disponible ahora mismo", "PC abierto. Acuérdate de guardar en el juego después.", "El juego está ocupado: termina el paso, cierra el menú o el diálogo y vuelve a intentarlo"),
}


OLD = {
    "fr": "PC ouvert. Sauvegarde dans le jeu juste après, sinon un Pokémon déplacé peut être perdu ou doublé.",
    "en": "PC opened. Save in the game right afterwards, or a Pokémon you move may be lost or duplicated.",
    "es": "PC abierto. Guarda en el juego justo después: si no, un Pokémon que muevas puede perderse o duplicarse.",
}
CTR = ("POKEMON Y", "POKEMON OR", "POKEMON M", "POKEMON US")
SIZES = [(1280, 720), (1366, 768), (1440, 900), (1920, 1009), (2560, 1440)]


class PcButton(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(cls.browser.close)

    def open(self, pc, lang="fr", width=1920, height=1009, game="POKEMON B2"):
        self.pc, self.given, self.game = pc, [], game
        self.answer = {"ok": True, "error": None}
        page = self.browser.new_page(viewport={"width": width, "height": height}, locale="fr-FR", service_workers="block")
        self.addCleanup(page.close)

        def answer(route):
            path = urlsplit(route.request.url).path
            if path == "/pokemon_battle_data.json":
                return route.fulfill(json={"game": self.game, "romFiche": None, "updated": 1, "tick": 1, "playerMons": PARTY, "gameRatio": 5 / 6 if game in CTR else 2 / 3, **SCENES["repos"]})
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

    def test_the_reminder_is_stronger_in_the_old_games_and_stays_readable(self):
        for lang, wanted in OLD.items():
            for game in ("GOLD", "SILVER", "CRYSTAL"):
                with self.subTest(lang=lang, game=game):
                    page = self.open({"key": "pc", "label": "Accéder au PC"}, lang, game=game)
                    page.locator("[data-cheat=pc]").click()
                    page.wait_for_function("document.getElementById('cheatMsg').textContent")
                    message = page.locator("#cheatMsg")
                    self.assertEqual(message.inner_text(), wanted)
                    self.assertEqual(message.get_attribute("aria-live"), "polite")
                    page.wait_for_timeout(3000)
                    self.assertEqual(message.inner_text(), wanted)
                    self.assertFalse(page.locator("[data-cheat=pc]").is_disabled())
                    page.locator("[data-cheat=heal]").click()
                    page.wait_for_function("old => ![old, ''].includes(document.getElementById('cheatMsg').innerText)", arg=wanted)
                    page.wait_for_function("!document.getElementById('cheatMsg').textContent", timeout=4000)
                    page.close()

    def test_the_card_with_its_message_fits_every_size(self):
        for width, height in SIZES:
            for lang in OLD:
                with self.subTest(size=f"{width}x{height}", lang=lang):
                    page = self.open({"key": "pc", "label": "Accéder au PC"}, lang, width, height, "CRYSTAL")
                    page.locator("[data-cheat=pc]").click()
                    page.wait_for_function("document.getElementById('cheatMsg').textContent")
                    message = page.locator("#cheatMsg")
                    message.scroll_into_view_if_needed()
                    wrong = page.evaluate("""() => {
                        const card = document.getElementById('cheatPanel'), box = card.getBoundingClientRect(), wrong = [];
                        for (const el of card.querySelectorAll('.cheat-btn, .cheat-btn b, .cheat-btn small, #cheatMsg')) {
                            const r = el.getBoundingClientRect();
                            if (r.left < box.left - 1 || r.right > box.right + 1 || r.bottom > box.bottom + 1 || !el.matches('button') && el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).display !== 'inline') wrong.push([el.className || el.id || el.tagName, el.innerText, el.scrollWidth, el.clientWidth]);
                        }
                        if (box.right > innerWidth + 1 || document.documentElement.scrollWidth > innerWidth) wrong.push(['page', box.right, innerWidth]);
                        return wrong;
                    }""")
                    self.assertEqual(wrong, [])
                    seen = message.bounding_box()
                    self.assertTrue(0 <= seen["y"] and seen["y"] + seen["height"] <= height, seen)
                    shots = os.environ.get("PKLAB_SHOTS")
                    if shots and lang == "fr":
                        page.screenshot(path=os.path.join(shots, f"carte_{width}x{height}.png"))
                    page.close()

    def test_a_3ds_game_has_the_same_button_and_fits(self):
        for game, (width, height) in zip(CTR, SIZES):
            for lang, (label, _, off, opened, busy) in WORDS.items():
                with self.subTest(game=game, lang=lang):
                    page = self.open({"key": "pc", "label": "Accéder au PC"}, lang, width, height, game)
                    button = page.locator("[data-cheat=pc]")
                    self.assertEqual(button.locator("b").inner_text(), label)
                    self.assertEqual(button.get_attribute("aria-label"), label)
                    button.click()
                    page.wait_for_function("document.getElementById('cheatMsg').textContent")
                    self.assertEqual(page.locator("#cheatMsg").inner_text(), opened)
                    self.assertEqual(self.given, [{"cheat": "pc"}])
                    card, inside = page.locator("#cheatPanel").bounding_box(), button.bounding_box()
                    self.assertGreaterEqual(inside["x"], card["x"])
                    self.assertLessEqual(inside["x"] + inside["width"], card["x"] + card["width"])
                    self.assertFalse(page.evaluate("document.documentElement.scrollWidth > innerWidth"))
                    shots = os.environ.get("PKLAB_SHOTS")
                    if shots and lang == "fr":
                        page.screenshot(path=os.path.join(shots, f"ctr_{width}x{height}.png"))
                    page.wait_for_timeout(1700)
                    self.answer = {"ok": False, "error": BUSY}
                    button.click()
                    page.wait_for_function("document.getElementById('cheatMsg').textContent")
                    self.assertEqual(page.locator("#cheatMsg").inner_text(), busy)
                    self.pc = {"key": "pc", "label": "Accéder au PC", "off": True}
                    page.wait_for_function("document.querySelector('[data-cheat=pc].off')", timeout=8000)
                    self.assertEqual(button.locator("small").inner_text(), off)
                    page.close()

    def test_a_busy_game_disables_the_button_and_an_unknown_one_hides_it(self):
        page = self.open({"key": "pc", "label": "Accéder au PC", "off": True})
        button = page.locator("[data-cheat=pc]")
        self.assertTrue(button.is_disabled())
        self.assertEqual(button.locator("small").inner_text(), WORDS["fr"][2])
        self.pc = {"key": "pc", "label": "Accéder au PC"}
        page.wait_for_function("!document.querySelector('[data-cheat=pc].off')", timeout=8000)
        self.pc = None
        page.wait_for_function("!document.querySelector('[data-cheat=pc]')", timeout=8000)
        self.assertEqual(page.locator("[data-cheat=exp_share]").count(), 1)


if __name__ == "__main__":
    unittest.main()

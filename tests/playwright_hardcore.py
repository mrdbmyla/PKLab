import unittest

from playwright.sync_api import sync_playwright

from playwright_library import respond


class Hardcore(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(cls.browser.close)

    def page(self, lang="fr", width=1280):
        context = self.browser.new_context(viewport={"width": width, "height": 900}, service_workers="block", offline=True)
        self.addCleanup(context.close)
        context.route("**/*", respond)
        page = context.new_page()
        page.add_init_script(f"for (const [k,v] of Object.entries({{welcomed:1,langChosen:1,lang:'{lang}',seenVersion:'1.0.7'}}))"
                             "if (!localStorage.getItem('pklab.'+k)) localStorage.setItem('pklab.'+k,v)")
        self.errors = []
        page.on("pageerror", lambda e: self.errors.append(str(e)))
        page.goto("http://127.0.0.1:8732/pklab.html")
        return page

    def sent(self, page):
        return page.evaluate("() => { if (randoSimple.mode === 'simple') applySimple(); return Object.fromEntries("
                             "['hardcore','levelCap'].map(k => [k, document.querySelector(`#randoPanel [data-opt=\"${k}\"]`).checked])) }")

    def change(self, page, selector, value):
        page.eval_on_selector(selector, "(e, v) => { e.checked = v; e.dispatchEvent(new Event('change', {bubbles: true})) }", value)

    def test_simple_mode_links_both_and_remembers(self):
        page = self.page()
        self.assertEqual(self.sent(page), {"hardcore": False, "levelCap": False})
        self.change(page, "#simpleHardcore", True)
        self.assertEqual(self.sent(page), {"hardcore": True, "levelCap": True})
        self.change(page, "#simpleLevelCap", False)
        self.assertEqual(self.sent(page), {"hardcore": True, "levelCap": False})
        page.reload()
        self.assertEqual(self.sent(page), {"hardcore": True, "levelCap": False})
        self.assertEqual(self.errors, [])

    def test_detailed_mode_links_both(self):
        page = self.page()
        page.eval_on_selector('.rando-mode button[data-mode="detailed"]', "e => e.click()")
        self.change(page, '[data-opt="hardcore"]', True)
        self.assertEqual(self.sent(page), {"hardcore": True, "levelCap": True})

    def test_normal_game_changes_only_the_difficulty(self):
        page = self.page()
        for key in ("#simpleTotal", "#simpleEvo", "#simpleLeague", "#simpleShops"):
            self.change(page, key, True)
        page.eval_on_selector('.rando-level[data-level="normal"]', "e => e.click()")
        opts = page.evaluate("() => { applySimple(); return randoOptions() }")
        self.assertEqual((opts["hardcore"], opts["levelCap"], opts["noLegendaries"], opts["e4Unique"]), (True, True, True, False))
        self.assertEqual({k: v for k, v in opts.items() if isinstance(v, str) and k not in ("seed", "minCatchRate")
                          and v != "off"}, {})
        shown = "e => e.closest('label').style.display !== 'none'"
        self.assertFalse(page.eval_on_selector("#simpleTotal", shown))
        self.assertTrue(page.eval_on_selector("#simpleHardcore", shown))
        self.assertEqual(page.text_content("#randoGo"), "Créer ma partie")
        page.eval_on_selector('.rando-level[data-level="aventure"]', "e => e.click()")
        self.assertTrue(page.eval_on_selector("#simpleTotal", shown))
        self.assertEqual(self.errors, [])

    def test_created_hardcore_rom_is_not_labelled_randomizer(self):
        page = self.page()
        page.evaluate("""() => { createdRoms = ["Platine (Hardcore 5)", "Platine (Aleatoire 5)"].map((name, i) =>
            ({name, path: "C:/r" + i + ".nds", game: "POKEMON PL", engine: "melonds", kind: "rando", odds: "1 / 8192", seed: 5, date: 1}));
            createdFilter = "all"; renderCreatedRoms(); }""")
        self.assertEqual(page.eval_on_selector_all("#sideRoms .sr-t i", "l => l.map(e => e.textContent)"), ["Hardcore", "Randomizer"])
        cards = page.eval_on_selector_all(".lx-rom", "l => l.map(e => e.textContent)")
        self.assertIn("Hardcore · ", cards[0])
        self.assertIn("Randomizer · ", cards[1])
        self.assertEqual(self.errors, [])

    def test_labels_are_translated(self):
        for lang, words in (("en", ("Hardcore mode", "Level cap")), ("es", ("Modo Hardcore", "Nivel máximo"))):
            page = self.page(lang)
            page.wait_for_function("w => document.getElementById('simpleHardcore').closest('label').textContent.includes(w)",
                                   arg=words[0], timeout=5000)
            self.assertIn(words[1], page.eval_on_selector("#simpleLevelCap", "e => e.closest('label').textContent"))


if __name__ == "__main__":
    unittest.main()

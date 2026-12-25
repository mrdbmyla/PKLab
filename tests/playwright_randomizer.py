import unittest

from playwright.sync_api import sync_playwright

from playwright_library import respond

ROMS = [{"path": f"C:/r/{game}.rom", "name": game, "game": game} for game in
        ("GOLD", "EMERALD", "RUBY", "POKEMON D", "POKEMON B2", "POKEMON Y", "POKEMON US")]
CLICK = "e => e.click()"


class Randomizer(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(cls.browser.close)

    def page(self, lang="fr", mode="detailed"):
        context = self.browser.new_context(viewport={"width": 1280, "height": 900}, service_workers="block", offline=True)
        self.addCleanup(context.close)
        context.route("**/*", respond)
        context.route("**/api/rando-roms", lambda r: r.fulfill(json={"roms": ROMS}))
        context.route("**/api/randomize", self.create)
        page = context.new_page()
        page.set_default_timeout(8000)
        page.add_init_script(f"for (const [k,v] of Object.entries({{welcomed:1,langChosen:1,lang:'{lang}',seenVersion:'1.0.7'}}))"
                             "if (!localStorage.getItem('pklab.'+k)) localStorage.setItem('pklab.'+k,v)")
        self.errors, self.asked = [], []
        page.on("pageerror", lambda e: self.errors.append(str(e)))
        self.start(page)
        if mode == "detailed":
            page.eval_on_selector('.rando-mode button[data-mode="detailed"]', CLICK)
        return page

    def create(self, route):
        self.asked.append(route.request.post_data_json["options"])
        route.fulfill(json={"ok": True, "out": "C:/r/new.rom", "seed": 5, "saveCopied": False, "starters": None, "changes": []})

    def start(self, page):
        page.goto("http://127.0.0.1:8732/pklab.html")
        page.evaluate("() => loadRandoRoms()")

    def choose(self, page, game):
        page.eval_on_selector("#randoRom", "(e, v) => { e.value = v; e.dispatchEvent(new Event('change', {bubbles: true})) }", f"C:/r/{game}.rom")

    def set(self, page, key, value):
        page.eval_on_selector(f'#randoPanel [data-opt="{key}"]', "(e, v) => { if (e.type === 'checkbox') e.checked = v; else e.value = v;"
                              " e.dispatchEvent(new Event('change', {bubbles: true})) }", value)

    def off(self, page):
        return set(page.eval_on_selector_all("#randoPanel [data-opt]:disabled", "l => l.map(e => e.dataset.opt)"))

    def get(self, page, key):
        return page.eval_on_selector(f'#randoPanel [data-opt="{key}"]', "e => e.type === 'checkbox' ? e.checked : e.value")

    def go(self, page):
        page.eval_on_selector("#randoGo", CLICK)
        page.wait_for_function("() => !randoGo.disabled")
        return page.eval_on_selector("#randoHint", "e => [e.className, e.textContent]")

    def test_each_text_acts_on_its_own_box(self):
        page = self.page()
        self.assertEqual(page.eval_on_selector_all("#randoPanel label", "l => l.filter(e => e.querySelectorAll('input, select').length !== 1).length"), 0)
        page.eval_on_selector('[data-opt="itemsRegular"]', "e => e.closest('label').click()")
        self.assertEqual([self.get(page, k) for k in ("itemsBoss", "itemsImportant", "itemsRegular")], [False, False, True])

    def test_impossible_options_are_greyed_for_each_game(self):
        page = self.page()
        for key in ("types", "abilities", "fossils", "tmMoves", "starters"):
            self.set(page, key, "random")
        no_run = {"runIndoors", "startShoes", "fastText"}
        expected = {"GOLD": {"abilities", "twoAbilities", "tutorMoves", "doubleBattles", "moveCategory", "fossils", "runIndoors", "startShoes"},
                    "EMERALD": {"moveCategory", "startShoes", "starterText"},
                    "RUBY": {"moveCategory", "startShoes", "starterText", "tutorMoves", "fastText"},
                    "POKEMON D": no_run | {"tutorMoves", "starterText"},
                    "POKEMON B2": no_run,
                    "POKEMON Y": no_run | {"tutorMoves", "eggs"},
                    "POKEMON US": no_run | {"doubleBattles", "fullHM", "keepFieldTMs"}}
        watched = set().union(*expected.values())
        for game, options in expected.items():
            self.choose(page, game)
            self.assertEqual(self.off(page) & watched, options, game)
        self.assertEqual(page.eval_on_selector('[data-opt="fullHM"]', "e => e.closest('label').title"), "Sans effet dans ce jeu")
        self.assertTrue(page.eval_on_selector("#simpleHM", "e => e.disabled"))

    def test_an_option_without_its_parent_is_greyed(self):
        page = self.page()
        self.choose(page, "POKEMON B2")
        self.set(page, "trainers", "off")
        children = {"trainerSimilar", "bossTheme", "e4Unique", "itemsConsumable"}
        self.assertLessEqual(children, self.off(page))
        self.assertNotIn("evolveByLevel", self.off(page))
        self.set(page, "trainers", "random")
        self.set(page, "itemsBoss", True)
        self.assertFalse(children & self.off(page))
        self.set(page, "hardcore", True)
        self.assertLessEqual({"itemsConsumable", "itemsHighestOnly", "betterMovesets"}, self.off(page))

    def test_kept_starters_are_not_an_error(self):
        page = self.page()
        self.choose(page, "POKEMON B2")
        self.set(page, "starters", "off")
        kind, text = self.go(page)
        self.assertEqual((kind, "starters inchang" in text), ("saved", False))
        self.set(page, "starters", "random")
        kind, text = self.go(page)
        self.assertEqual((kind, "starters inchang" in text), ("error", True))

    def test_chosen_starters_follow_the_game_and_are_remembered(self):
        page = self.page()
        names = "[...document.querySelectorAll('.rando-starter')].map(e => e.value).join() === 'Pikachu,Évoli,Mew'"
        self.choose(page, "EMERALD")
        self.set(page, "starters", "custom")
        page.wait_for_function("() => document.querySelector('.rando-starter').placeholder.includes('Arcko')")
        self.assertEqual(page.eval_on_selector("#randoSpecies", "e => e.children.length"), 386)
        page.evaluate("() => ['Pikachu', 'Évoli', 'Mew'].forEach((n, i) => { document.querySelectorAll('.rando-starter')[i].value = n; })")
        page.eval_on_selector("#randoPresetName", "e => { e.value = 'Test'; }")
        page.eval_on_selector("#randoPresetSave", CLICK)
        self.go(page)
        self.assertEqual(self.asked[-1]["starterList"], [25, 133, 151])
        self.start(page)
        page.wait_for_function(f"() => {names}")
        page.evaluate("() => document.querySelectorAll('.rando-starter').forEach(e => { e.value = ''; })")
        page.eval_on_selector("#randoPresetLoad", CLICK)
        page.wait_for_function(f"() => {names}")
        self.go(page)
        self.assertEqual(self.asked[-1]["starterList"], [25, 133, 151])
        self.assertEqual(self.errors, [])

    def test_detailed_choices_survive_a_look_at_the_simple_mode(self):
        page = self.page()
        self.set(page, "stats", "shuffle")
        page.eval_on_selector('.rando-mode button[data-mode="simple"]', CLICK)
        page.eval_on_selector('.rando-mode button[data-mode="detailed"]', CLICK)
        self.assertEqual(self.get(page, "stats"), "shuffle")
        page.eval_on_selector('.rando-mode button[data-mode="simple"]', CLICK)
        page.eval_on_selector('.rando-level[data-level="nuzlocke"]', CLICK)
        page.eval_on_selector('.rando-mode button[data-mode="detailed"]', CLICK)
        self.assertEqual((self.get(page, "stats"), self.get(page, "catchEmAll")), ("off", True))

    def test_levels_do_not_promise_what_total_cancels(self):
        page = self.page(mode="simple")
        fair = "l => l.map(e => !e.hidden)"
        self.assertEqual(page.eval_on_selector_all(".rando-fair", fair), [False, False])
        page.eval_on_selector("#simpleTotal", "e => { e.checked = false; e.dispatchEvent(new Event('change', {bubbles: true})) }")
        self.assertEqual(page.eval_on_selector_all(".rando-fair", fair), [True, True])
        page.eval_on_selector('.rando-level[data-level="chaos"]', CLICK)
        self.assertEqual(page.eval_on_selector("#simpleEvo", "e => e.closest('label').style.display"), "none")
        self.assertEqual(self.errors, [])

    def test_new_texts_are_translated(self):
        for lang, words in (("en", ("No effect in this game", "Fossils: similar strength", "Balanced strength")),
                            ("es", ("Sin efecto en este juego", "Fósiles: fuerza similar", "Fuerza equilibrada"))):
            page = self.page(lang)
            self.choose(page, "POKEMON US")
            self.assertEqual(page.eval_on_selector('[data-opt="fullHM"]', "e => e.closest('label').title"), words[0])
            self.assertIn(words[1], page.eval_on_selector('[data-opt="fossilSimilar"]', "e => e.closest('label').textContent"))
            self.assertIn(words[2], page.eval_on_selector(".rando-fair", "e => e.textContent"))


if __name__ == "__main__":
    unittest.main()

import os
import unittest
from pathlib import Path
from urllib.parse import urlsplit

import playwright_library
from playwright.sync_api import sync_playwright
from playwright_cards import MAP, PARTY, SCENES

if os.environ.get("PKLAB_TEST_HTML"):
    playwright_library.HTML = Path(os.environ["PKLAB_TEST_HTML"])

INIT = """for (const [k,v] of Object.entries({welcomed:1,langChosen:1,seenVersion:'1.0.7',lang:'%s'})) localStorage.setItem('pklab.'+k,v);
window.calls = []; const send = window.fetch; window.fetch = (u, o) => { calls.push(String(u).split('?')[0]); return send(u, o); };"""
WATCH = """() => { window.seen = []; new MutationObserver(list => list.forEach(m => seen.push((m.target.id || m.target.className || m.target.nodeName) + ' ' + (m.attributeName || m.type))))
    .observe(document.body, {subtree: true, childList: true, attributes: true, characterData: true}); calls.length = 0; }"""


class Idle(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(cls.browser.close)

    def open(self, scene=None, lang="fr"):
        self.state = {"game": None, "tick": 1, "mons": [], "playerMons": []}
        if scene:
            self.state = {"game": "POKEMON B2", "romFiche": None, "updated": 1, "tick": 1, "playerMons": PARTY, "gameRatio": 2 / 3, **SCENES[scene]}
        self.partners = []
        page = self.browser.new_page(viewport={"width": 1920, "height": 1009}, locale="fr-FR", service_workers="block")
        self.addCleanup(page.close)

        def answer(route):
            path = urlsplit(route.request.url).path
            if path == "/pokemon_battle_data.json":
                self.state["tick"] += 1
                return route.fulfill(json=self.state)
            if path == "/api/cheats":
                return route.fulfill(json={"cheats": [{"key": "heal", "label": "Soin", "off": bool(self.state["battleType"])}]})
            if path == "/api/fast-forward":
                return route.fulfill(json={"available": True, "speed": 1, "fps": 60})
            if path == "/api/minimap":
                return route.fulfill(json={**MAP, "playerX": 4, "playerY": 5, "partners": self.partners})
            return playwright_library.respond(route)

        page.context.route("**/*", answer)
        page.add_init_script(INIT % lang)
        page.goto(playwright_library.ORIGIN + "/pklab.html")
        if scene:
            page.evaluate("hideLibraryScreen()")
            page.wait_for_function("document.querySelectorAll('#teamMe .tb-card').length === 6")
        page.wait_for_timeout(3500)
        return page

    def test_nothing_is_rewritten_when_nothing_changes(self):
        for lang in ("fr", "en"):
            for scene in ("sauvage", "repos"):
                with self.subTest(lang=lang, scene=scene):
                    page = self.open(scene, lang)
                    page.evaluate(WATCH)
                    page.wait_for_timeout(4500)
                    self.assertEqual(page.evaluate("seen"), [])
                    self.assertGreaterEqual(page.evaluate("calls.filter(c => c === 'pokemon_battle_data.json').length"), 4)
                    page.close()

    def test_battle_slows_the_map_but_refreshes_the_buttons_at_once(self):
        page = self.open("sauvage")
        count = "name => calls.filter(c => c === '/api/' + name).length"
        page.evaluate(WATCH)
        page.wait_for_timeout(4500)
        self.assertLessEqual(page.evaluate(count, "minimap"), 1)
        self.assertLessEqual(page.evaluate(count, "cheats"), 2)
        self.assertTrue(page.locator("[data-cheat=heal]").is_disabled())
        self.partners = [{"nickname": "Ami", "here": True, "x": 2, "y": 2}]
        self.state.update(SCENES["repos"])
        page.wait_for_function("!document.querySelector('[data-cheat=heal]').disabled", timeout=2500)
        page.wait_for_function("document.querySelectorAll('.minimap-partner-dot').length === 1")
        self.partners = []
        page.wait_for_function("document.querySelectorAll('.minimap-partner-dot').length === 0")

    def test_library_backgrounds_keep_moving_without_running_at_full_rate(self):
        page = self.open()
        pans = """() => document.getAnimations().filter(a => ['bar-run', 'roms-pan', 'shot-pan'].includes(a.animationName)).map(a => [a.playState, a.currentTime])"""
        before = page.evaluate(pans)
        page.wait_for_timeout(1500)
        after = page.evaluate(pans)
        self.assertGreaterEqual(len(before), 3)
        self.assertEqual({state for state, _ in before + after}, {"paused"})
        for (_, a), (_, b) in zip(before, after):
            self.assertTrue(1000 < b - a < 2600, (a, b))
        page.evaluate("hideLibraryScreen()")
        page.wait_for_timeout(300)
        page.evaluate("showLibraryScreen()")
        page.wait_for_timeout(500)
        self.assertEqual({state for state, _ in page.evaluate(pans)}, {"paused"})


if __name__ == "__main__":
    unittest.main()

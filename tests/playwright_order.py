import unittest
from urllib.parse import urlsplit
import playwright_cards
from playwright_cards import MAP, OUT, PARTY, SCENES
from playwright_library import ORIGIN, respond

KEYS = [f"{i + 1:016x}" for i in range(6)]
TEAM = [{**m, "active": False, "key": k, "label": str(i + 1)} for i, (m, k) in enumerate(zip(PARTY, KEYS))]
NAMES = "[...document.querySelectorAll('#teamMe .tb-card .tb-n')].map(e => e.textContent)"
START = [m["name"] for m in TEAM]


class Order(unittest.TestCase):
    setUpClass = classmethod(playwright_cards.Cards.setUpClass.__func__)

    def open(self, size=(1536, 816), scene="repos", lang="fr", theme=None, touch=False, game="POKEMON B2"):
        self.state = {"game": game, "romFiche": None, "updated": 1, "tick": 1, "gameRatio": 2 / 3, **SCENES[scene], "playerMons": TEAM}
        self.asked, self.errors, self.answer, self.apply = [], [], {"ok": True, "error": None}, True
        context = self.browser.new_context(viewport={"width": size[0], "height": size[1]}, locale="fr-FR", service_workers="block", has_touch=touch)
        self.addCleanup(context.close)

        def reply(route):
            path = urlsplit(route.request.url).path
            if path == "/pokemon_battle_data.json":
                self.state["tick"] += 1
                return route.fulfill(json=self.state)
            if path == "/api/party-order":
                body = route.request.post_data_json
                self.asked.append(body)
                if self.answer["ok"] and self.apply:
                    mons = {m["key"]: m for m in self.state["playerMons"]}
                    self.state["playerMons"] = [mons[k] for k in body["wanted"]]
                return route.fulfill(json=self.answer)
            if path == "/api/cheats":
                return route.fulfill(json={"cheats": []})
            if path == "/api/shiny4-status":
                return route.fulfill(json={"active": False, "slots": []})
            if path == "/api/minimap":
                return route.fulfill(json=MAP)
            return respond(route)

        context.route("**/*", reply)
        page = context.new_page()
        page.on("pageerror", lambda e: self.errors.append(str(e)))
        extra = f",fond:'{theme}'" if theme else ""
        page.add_init_script("sessionStorage.setItem('pklab.themeSession','1'); for (const [k,v] of Object.entries({welcomed:1,langChosen:1,seenVersion:'1.0.7',lang:'%s'%s})) localStorage.setItem('pklab.'+k,v)" % (lang, extra))
        page.goto(ORIGIN + "/pklab.html")
        page.evaluate("hideLibraryScreen()")
        page.wait_for_function("document.querySelectorAll('#teamMe .tb-card').length === 6")
        page.wait_for_timeout(900)
        return page

    def tearDown(self):
        self.assertEqual(self.errors, [])

    def middle(self, page, i):
        box = page.locator("#teamMe .tb-card").nth(i).bounding_box()
        return box["x"] + box["width"] * .3, box["y"] + box["height"] / 2, box["height"]

    def grab(self, page, i, j):
        for _ in range(3):
            x, y, _ = self.middle(page, i)
            page.mouse.move(x, y)
            page.wait_for_timeout(60)
        _, end, height = self.middle(page, j)
        page.mouse.down()
        page.mouse.move(x, y + (12 if j > i else -12))
        page.mouse.move(x, end + (height * .2 if j > i else -height * .2), steps=6)

    def moved(self, i, j):
        names = START[:]
        names.insert(j, names.pop(i))
        return names

    def test_mouse_moves_a_card_and_sends_the_order(self):
        for i, j in ((0, 2), (4, 1), (0, 5), (5, 0)):
            with self.subTest(i=i, j=j):
                page = self.open()
                self.grab(page, i, j)
                self.assertEqual(page.locator(".tb-card.lift").count(), 1)
                mark = page.locator("#teamMe .to-up, #teamMe .to-down")
                self.assertEqual(mark.count(), 1)
                self.assertEqual(mark.get_attribute("data-i"), str(j))
                page.mouse.up()
                self.assertEqual(page.evaluate(NAMES), self.moved(i, j))
                page.wait_for_timeout(700)
                self.assertEqual(page.evaluate(NAMES), self.moved(i, j))
                self.assertEqual(len(self.asked), 1)
                self.assertEqual(self.asked[0]["seen"], KEYS)
                self.assertEqual([START[KEYS.index(k)] for k in self.asked[0]["wanted"]], self.moved(i, j))
                self.assertEqual(page.locator("#teamMe .sel, #teamMe .lift, #teamMe .to-up, #teamMe .to-down").count(), 0 if not page.evaluate("!!bandHover") else 1)
                self.assertFalse(page.evaluate("!!bandPin"))

    def test_touch_moves_a_card(self):
        page = self.open(touch=True)
        x, y, height = self.middle(page, 0)
        _, end, _ = self.middle(page, 2)
        cdp = page.context.new_cdp_session(page)
        send = lambda kind, at=None: cdp.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": [{"x": x, "y": at}] if at else []})
        send("touchStart", y)
        for step in range(1, 9):
            send("touchMove", y + (end + height * .2 - y) * step / 8)
        send("touchEnd")
        page.wait_for_timeout(600)
        self.assertEqual(page.evaluate(NAMES), self.moved(0, 2))
        self.assertEqual(len(self.asked), 1)

    def test_a_refresh_does_not_break_the_drag(self):
        page = self.open()
        self.grab(page, 0, 3)
        self.state["playerMons"] = [{**m, "hpCur": max(0, m["hpCur"] - 5)} for m in TEAM]
        page.wait_for_timeout(1500)
        self.assertEqual(page.locator(".tb-card.lift").count(), 1)
        page.mouse.up()
        page.wait_for_timeout(700)
        self.assertEqual(page.evaluate(NAMES), self.moved(0, 3))
        self.assertIn("153 / 158", page.locator("#teamMe").inner_text())

    def test_a_battle_during_the_drag_cancels_it(self):
        page = self.open()
        self.grab(page, 0, 3)
        self.state["battleType"] = "wild"
        page.wait_for_timeout(1500)
        self.assertEqual(page.locator(".tb-card.lift").count(), 0)
        page.mouse.up()
        page.wait_for_timeout(300)
        self.assertEqual(self.asked, [])
        self.assertEqual(page.evaluate(NAMES), START)

    def test_escape_cancels(self):
        page = self.open()
        self.grab(page, 0, 3)
        page.keyboard.press("Escape")
        self.assertEqual(page.locator(".tb-card.lift, .to-up, .to-down").count(), 0)
        page.mouse.up()
        page.wait_for_timeout(300)
        self.assertEqual((self.asked, page.evaluate(NAMES)), ([], START))

    def test_a_refusal_gives_the_real_order_back(self):
        for lang, text in (("fr", "ferme le menu"), ("en", "close the menu"), ("es", "cierra el menú")):
            page = self.open(lang=lang)
            before = page.evaluate(NAMES)
            self.answer = {"ok": False, "error": "Le jeu est occupé : ferme le menu ou finis le dialogue, puis réessaie"}
            self.grab(page, 0, 2)
            page.mouse.up()
            page.wait_for_function("t => document.getElementById('teamSay').textContent.includes(t)", arg=text)
            self.assertEqual(page.evaluate(NAMES), before)
            self.assertTrue(page.locator("#teamSay").is_visible())
            page.locator("#teamMe").screenshot(path=str(OUT / f"ordre_refus_{lang}.png"))

    def test_an_order_never_seen_in_the_game_is_not_kept(self):
        page = self.open()
        self.apply = False
        self.grab(page, 0, 2)
        page.mouse.up()
        self.assertEqual(page.evaluate(NAMES), self.moved(0, 2))
        page.wait_for_timeout(4000)
        self.assertEqual(page.evaluate(NAMES), START)

    def test_keyboard_moves_and_keeps_the_focus(self):
        page = self.open()
        page.locator("#teamMe .tb-hit").nth(1).focus()
        page.keyboard.press("Alt+ArrowUp")
        page.wait_for_timeout(100)
        self.assertEqual(page.locator("#teamSay").text_content(), "Reshiram : place 1 sur 6")
        page.wait_for_timeout(600)
        self.assertEqual(page.evaluate(NAMES), self.moved(1, 0))
        self.assertEqual(page.evaluate("document.activeElement.closest('.tb-card').dataset.i"), "0")
        page.keyboard.press("Alt+ArrowUp")
        page.wait_for_timeout(300)
        self.assertEqual(len(self.asked), 1)
        page.keyboard.press("Alt+ArrowDown")
        page.wait_for_timeout(700)
        self.assertEqual(page.evaluate(NAMES), START)

    def test_click_still_pins_and_the_pin_follows(self):
        page = self.open()
        page.locator("#teamMe .tb-hit").nth(3).click()
        self.assertEqual(page.evaluate("bandPin"), ["player", 3])
        self.grab(page, 0, 5)
        page.mouse.up()
        page.wait_for_timeout(700)
        self.assertEqual(page.evaluate("bandPin"), ["player", 2])
        self.assertEqual(page.locator("#teamMe .sel .tb-n").text_content(), "Nidoking")
        page.mouse.move(700, 400)
        page.locator("#teamMe .tb-more").nth(0).click()
        page.wait_for_timeout(300)
        self.assertEqual(len(self.asked), 1)

    def test_no_change_in_battle_for_the_foe_or_without_keys(self):
        page = self.open(scene="dresseur")
        self.grab(page, 0, 3)
        self.assertEqual(page.locator(".tb-card.lift").count(), 0)
        page.mouse.up()
        self.state.update(SCENES["repos"], playerMons=PARTY)
        page.wait_for_timeout(1500)
        self.grab(page, 0, 3)
        page.mouse.up()
        page.wait_for_timeout(300)
        self.assertEqual(self.asked, [])

    def test_the_following_pokemon_is_explained(self):
        page = self.open(game="POKEMON SS")
        self.grab(page, 0, 2)
        page.mouse.up()
        page.wait_for_function("document.getElementById('teamSay').textContent.includes('te suit')")

    def test_looks_in_both_themes_and_narrow_windows(self):
        for theme in ("noir", "clair"):
            for size in ((1920, 1009), (1280, 720), (1000, 720)):
                with self.subTest(theme=theme, size=size):
                    page = self.open(size, theme=theme)
                    self.grab(page, 4, 1)
                    self.assertEqual(page.evaluate("document.documentElement.dataset.fond"), theme)
                    page.locator("#teamMe").screenshot(path=str(OUT / f"ordre_{theme}_{size[0]}.png"))
                    page.mouse.up()
                    page.wait_for_timeout(600)
                    self.assertEqual(page.evaluate(NAMES), self.moved(4, 1))


if __name__ == "__main__":
    unittest.main()

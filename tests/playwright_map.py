import unittest

from playwright.sync_api import expect
import playwright_cards as cards

SVG = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='{0}' height='{1}'><rect width='{0}' height='{1}' fill='green'/></svg>"
LAND = [{"species": s, "name": n, "rate": r, "minLevel": 5, "maxLevel": 7} for s, n, r in ((263, "Zigzaton", 60), (43, "Mystherbe", 30), (357, "Tropius", 10))]
SIZES = ((1920, 1009), (1366, 768), (1166, 783), (1000, 720))
DOT = """id => { const v = document.getElementById(id).getBoundingClientRect(), d = document.querySelector('#' + id + ' .minimap-dot').getBoundingClientRect();
    return [(d.x + d.width / 2 - v.x) / v.width, (d.y + d.height / 2 - v.y) / v.height]; }"""


def area(width, height, x, y, **more):
    return {"name": f"M{width}x{height}", "displayName": "Route 119", "width": width, "height": height, "playerX": x, "playerY": y,
            "image": SVG.format(width * 16, height * 16), "encounters": {"land": LAND}, "owned": [263], "ownedTotal": 3, **more}


class Map(unittest.TestCase):
    setUpClass = classmethod(cards.Cards.setUpClass.__func__)
    launch = cards.Cards.open

    def show(self, data, size=(1366, 768), lang="fr"):
        saved = cards.MAP
        self.addCleanup(setattr, cards, "MAP", saved)
        cards.MAP = data
        page = self.launch(size, "repos", lang=lang)
        page.wait_for_function("minimapImg.complete && !minimapPanel.hidden")
        return page

    def test_small_map_follows_the_player_at_a_readable_size(self):
        for size in SIZES:
            for w, h, x, y in ((40, 140, 18, 62), (40, 140, 0, 0), (40, 140, 39, 139), (120, 30, 60, 15), (13, 13, 6, 8), (3, 4, 1, 1)):
                with self.subTest(size=size, map=(w, h), player=(x, y)):
                    page = self.show(area(w, h, x, y), size)
                    left, top = page.evaluate(DOT, "minimapWrap")
                    self.assertTrue(0 < left < 1 and 0 < top < 1, (left, top))
                    if (x, y) == (18, 62):
                        self.assertAlmostEqual(left, .5, delta=.12)
                        self.assertAlmostEqual(top, .5, delta=.05)
                    self.assertGreaterEqual(page.evaluate("minimapImg.getBoundingClientRect().width") / w, 15.9)
                    self.assertLessEqual(page.evaluate("columns.scrollHeight - columns.clientHeight"), 1)
                    page.close()

    def test_big_map_is_a_window_over_the_game(self):
        for size in SIZES:
            with self.subTest(size=size):
                page = self.show(area(40, 140, 18, 62), size)
                page.locator("#minimapWrap").click()
                box = page.locator(".mp-win").bounding_box()
                self.assertLessEqual(box["width"], 980)
                self.assertLessEqual(box["height"], 640)
                self.assertAlmostEqual(box["x"] + box["width"] / 2, size[0] / 2, delta=1)
                self.assertAlmostEqual(box["y"] + box["height"] / 2, size[1] / 2, delta=1)
                self.assertGreater(box["x"], 20)
                left, top = page.evaluate(DOT, "mapModalWrap")
                self.assertAlmostEqual(left, .5, delta=.15)
                self.assertAlmostEqual(top, .5, delta=.05)
                expect(page.get_by_text("Tropius")).to_be_in_viewport()
                self.assertEqual(page.evaluate("[...mapModal.querySelectorAll('*')].filter(e => e.scrollWidth > e.clientWidth + 1 && e.clientWidth && e.id !== 'mapModalWrap').map(e => e.className)"), [])
                self.assertEqual(page.locator("#mapModalEncounters .enc-owned").count(), 1)
                page.mouse.click(8, 8)
                expect(page.locator("#mapModal")).to_be_hidden()
                self.assertEqual(self.errors, [])
                page.close()

    def test_big_map_zooms_and_drags(self):
        page = self.show(area(40, 140, 18, 62))
        page.locator("#minimapWrap").click()
        width = "mapModalImg.getBoundingClientRect().width"
        start = page.evaluate(width)
        page.locator("#mapZoomIn").click()
        self.assertGreater(page.evaluate(width), start)
        self.assertAlmostEqual(page.evaluate(DOT, "mapModalWrap")[1], .5, delta=.05)
        page.locator("#mapZoomOut").click()
        self.assertAlmostEqual(page.evaluate(width), start, delta=2)
        view = page.locator("#mapModalWrap").bounding_box()
        x, y = view["x"] + view["width"] / 2, view["y"] + view["height"] / 2
        before = page.evaluate("mapModalWrap.scrollTop")
        page.mouse.move(x, y)
        page.mouse.down()
        page.mouse.move(x, y - 120, steps=4)
        page.mouse.up()
        self.assertAlmostEqual(page.evaluate("mapModalWrap.scrollTop") - before, 120, delta=3)
        page.locator("#mapZoomMe").click()
        self.assertAlmostEqual(page.evaluate(DOT, "mapModalWrap")[1], .5, delta=.05)
        page.locator("#mapZoomAll").click()
        self.assertLessEqual(page.evaluate("mapModalImg.getBoundingClientRect().height - mapModalWrap.clientHeight"), 0)
        page.mouse.move(x, y)
        small = page.evaluate(width)
        page.mouse.wheel(0, -100)
        page.wait_for_function(f"{width} > {small}")

    def test_keyboard_languages_and_missing_picture(self):
        for lang, text, sheet in (("fr", "Retour au jeu", "Fiche"), ("en", "Back to game", "Info"), ("es", "Volver al juego", "Ficha")):
            page = self.show(area(20, 20, 5, 5), lang=lang)
            page.locator("#minimapWrap").press("Enter")
            expect(page.locator("#mapModalClose")).to_have_attribute("aria-label", text)
            expect(page.locator(".enc-stats-btn").first).to_have_text(sheet)
            page.keyboard.press("Escape")
            expect(page.locator("#mapModal")).to_be_hidden()
        page = self.show({**area(20, 20, 5, 5), "image": None})
        page.locator("#minimapWrap").click()
        expect(page.locator("#mapModalWrap")).to_be_hidden()
        expect(page.get_by_text("Tropius")).to_be_in_viewport()
        self.assertEqual(self.errors, [])


if __name__ == "__main__":
    unittest.main()

import unittest

from playwright.sync_api import expect, sync_playwright
from playwright_library import ORIGIN, respond
from playwright_save_repair import OUT, SAVE, loaded

SIZES = ((2560, 1369), (1920, 1080), (1920, 1009), (1600, 900), (1536, 816), (1366, 768), (1280, 720), (1000, 720))
OVERFLOW = """() => {
    const bad = [];
    const over = e => e.scrollHeight > e.clientHeight + 1;
    for (const id of ['libSide', 'libMain', 'libraryHeader']) if (over(document.getElementById(id))) bad.push(id);
    if (document.scrollingElement.scrollHeight > innerHeight) bad.push('page');
    for (const c of document.querySelectorAll('#libraryGrid .lib-card:not([hidden])')) {
        const box = c.getBoundingClientRect(), title = c.querySelector('.lib-title'), info = c.querySelector('.lib-info').getBoundingClientRect();
        if (over(title) || info.bottom > box.bottom + 1 || box.bottom > innerHeight || c.scrollWidth > c.clientWidth + 1) bad.push(title.textContent);
        if (c.querySelector('.lib-art').getBoundingClientRect().height < 24) bad.push('image ' + title.textContent);
    }
    for (const c of document.querySelectorAll('#libSide .tool-toggle')) {
        const box = c.getBoundingClientRect(), text = c.querySelector('.tool-toggle-title').getBoundingClientRect();
        if (text.bottom > box.bottom || text.right > box.right || box.bottom > innerHeight) bad.push(c.id);
    }
    return bad;
}"""


class FitsScreen(unittest.TestCase):
    def setUp(self):
        self.pw = sync_playwright().start()
        self.addCleanup(self.pw.stop)
        self.browser = self.pw.chromium.launch(headless=True)
        self.addCleanup(self.browser.close)

    def respond(self, route):
        path = route.request.url.split("127.0.0.1:8732", 1)[-1].split("?")[0]
        if path == "/api/saves":
            return route.fulfill(json={"saves": [{"path": SAVE, "name": "test.sav", "game": "W2"}]})
        if path == "/api/save-load":
            return route.fulfill(json=loaded(False))
        return respond(route)

    def open_page(self, lang="fr", size=(1920, 1009)):
        page = self.browser.new_page(viewport={"width": size[0], "height": size[1]}, service_workers="block")
        page.context.route("**/*", self.respond)
        page.add_init_script("for (const [k,v] of Object.entries({welcomed:1,langChosen:1,lang:'%s',seenVersion:'1.0.7'}))"
                             " localStorage.setItem('pklab.'+k,v)" % lang)
        page.goto(ORIGIN + "/pklab.html")
        expect(page.locator("#libraryScreen")).to_be_visible()
        expect(page.locator("#majGate")).to_be_hidden(timeout=15000)
        page.wait_for_timeout(2300)
        return page

    def test_library_fits_without_scrolling(self):
        for lang in ("fr", "en", "es"):
            page = self.open_page(lang)
            for view in ("grid", "list"):
                page.click(f'#libBar [data-view="{view}"]')
                for width, height in SIZES:
                    with self.subTest(lang=lang, view=view, size=(width, height)):
                        page.set_viewport_size({"width": width, "height": height})
                        page.wait_for_timeout(500)
                        if lang == "fr":
                            page.screenshot(path=str(OUT / f"fit_{view}_{width}x{height}.png"))
                        self.assertEqual(page.evaluate(OVERFLOW), [])
            page.close()

    def test_layout_grows_back_and_filter_keeps_large_cards(self):
        page = self.open_page()
        page.click('#libBar [data-view="grid"]')
        width = page.locator("#libraryGrid .lib-card").first.bounding_box()["width"]
        page.set_viewport_size({"width": 1000, "height": 720})
        page.wait_for_timeout(500)
        self.assertLess(page.locator("#libraryGrid .lib-card").first.bounding_box()["width"], width - 20)
        page.set_viewport_size({"width": 1920, "height": 1009})
        page.wait_for_timeout(500)
        self.assertAlmostEqual(page.locator("#libraryGrid .lib-card").first.bounding_box()["width"], width, delta=1)
        page.fill("#libSearch", "cristal")
        page.wait_for_timeout(500)
        self.assertEqual(page.get_attribute("#libMain", "data-fit"), "0")

    def test_save_editor_fits_without_scrolling(self):
        for size in ((1920, 1080), (1920, 1009)):
            with self.subTest(size=size):
                page = self.open_page(size=size)
                page.click("#saveToggle")
                page.select_option("#saveFile", SAVE)
                page.locator('#seParty .se-slot[data-where="party:0"]').click()
                page.wait_for_timeout(500)
                page.screenshot(path=str(OUT / f"fit_editor_{size[1]}.png"))
                self.assertTrue(page.evaluate("(b => b.scrollHeight <= b.clientHeight + 1)(document.querySelector('#toolModal .tm-body'))"))
                box = page.locator("#seSave").bounding_box()
                self.assertLessEqual(box["y"] + box["height"], size[1])
                page.close()


if __name__ == "__main__":
    unittest.main()

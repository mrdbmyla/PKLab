import unittest

from playwright.sync_api import expect, sync_playwright
from playwright_library import ORIGIN, respond

MODULES = ("randoToggle", "shinyToggle", "saveToggle", "repairToggle")
SIZES = ((1920, 1009), (1366, 768), (1000, 720))


class Modules(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(cls.browser.close)

    def open_page(self, size=(1366, 768), lang="fr"):
        page = self.browser.new_page(viewport={"width": size[0], "height": size[1]}, service_workers="block")
        self.addCleanup(page.close)
        page.context.route("**/*", respond)
        page.add_init_script("for (const [k,v] of Object.entries({welcomed:1,langChosen:1,lang:'%s',seenVersion:'1.0.7'}))"
                             " localStorage.setItem('pklab.'+k,v)" % lang)
        page.goto(ORIGIN + "/pklab.html")
        expect(page.locator("#majGate")).to_be_hidden(timeout=15000)
        return page

    def test_each_tool_opens_as_a_full_page_and_comes_back(self):
        for size in SIZES:
            page = self.open_page(size)
            for name in MODULES:
                with self.subTest(size=size, module=name):
                    page.locator("#" + name).click()
                    page.wait_for_timeout(400)
                    box = page.locator("#toolModal .tm-card").bounding_box()
                    self.assertEqual([round(box[k]) for k in ("x", "y", "width", "height")], [0, 0, *size])
                    self.assertEqual(page.evaluate("getComputedStyle(document.getElementById('toolModal')).backgroundColor.includes('0.')"), False)
                    self.assertLessEqual(page.evaluate("(b => b.scrollWidth - b.clientWidth)(document.querySelector('#toolModal .tm-body'))"), 0)
                    back = page.locator("#toolModal .tm-close")
                    expect(back).to_contain_text("Retour aux jeux")
                    back.click()
                    expect(page.locator("#toolModal")).to_be_hidden()
                    expect(page.locator("#libraryGrid")).to_be_visible()

    def test_back_button_is_translated(self):
        for lang, text in (("en", "Back to games"), ("es", "Volver a los juegos")):
            page = self.open_page(lang=lang)
            page.locator("#repairToggle").click()
            expect(page.locator("#toolModal .tm-close")).to_contain_text(text)

    def test_created_roms_take_the_whole_page(self):
        page = self.open_page()
        page.evaluate("setLibView('roms')")
        expect(page.locator("#libSide")).to_be_hidden()
        self.assertGreater(page.locator("#createdPanel").bounding_box()["width"], 1250)
        page.locator("#romsBack").click()
        expect(page.locator("#libSide")).to_be_visible()

    def test_repair_has_its_own_picture_and_friends_a_backdrop(self):
        page = self.open_page()
        scene = "id => getComputedStyle(document.querySelector('#' + id + ' .lab-scene')).backgroundImage"
        self.assertIn("/data/ui/repair.png", page.evaluate(scene, "repairToggle"))
        self.assertIn("/data/ui/save.png", page.evaluate(scene, "saveToggle"))
        shot = page.evaluate("(s => [s.opacity, s.backgroundImage])(getComputedStyle(document.getElementById('socialLibrary'), '::before'))")
        self.assertEqual(shot[0], "1")
        self.assertIn("/data/snaps/", shot[1])


if __name__ == "__main__":
    unittest.main()

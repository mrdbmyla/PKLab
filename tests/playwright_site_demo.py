import json
import mimetypes
import os
import unittest
from pathlib import Path
from urllib.parse import unquote, urlsplit

from playwright.sync_api import expect, sync_playwright

ROOT = Path(__file__).resolve().parents[1]
SITE = ROOT / "site_pklab"
OUT = Path(os.environ.get("PKLAB_DEMO_OUT", ROOT / "_3dstest" / "site_demo" / "vues"))
ORIGIN = "https://pklab.test"
PAGES = {"fr": "/base/fr/index.html", "en": "/base/index.html", "es": "/base/es/index.html"}


@unittest.skipUnless((SITE / "app" / "pklab.html").is_file(), "lancer site_demo.py")
class SiteDemo(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        OUT.mkdir(parents=True, exist_ok=True)
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(cls.browser.close)

    def open(self, lang, size=(1440, 1000)):
        self.missing, self.outside, self.errors = [], [], []
        page = self.browser.new_page(viewport={"width": size[0], "height": size[1]}, locale="fr-FR", service_workers="block")
        self.addCleanup(page.close)

        def answer(route):
            url = urlsplit(route.request.url)
            if url.netloc != "pklab.test":
                self.outside.append(route.request.url)
                return route.abort()
            path = (SITE / unquote(url.path).removeprefix("/base/")).resolve()
            if not url.path.startswith("/base/") or not path.is_relative_to(SITE) or not path.is_file():
                self.missing.append(url.path)
                return route.fulfill(status=404, body="")
            return route.fulfill(body=path.read_bytes(), content_type=mimetypes.guess_type(path.name)[0] or "application/octet-stream")

        page.context.route("**/*", answer)
        page.on("pageerror", lambda error: self.errors.append(str(error)))
        page.on("console", lambda line: self.errors.append(line.text) if line.type == "error" and "ERR_FAILED" not in line.text else None)
        page.goto(ORIGIN + PAGES[lang])
        page.locator("#demo").scroll_into_view_if_needed()
        app = page.frame_locator("#d-cadre")
        expect(page.locator("#d-btn")).to_be_enabled(timeout=20000)
        expect(app.locator("#majGate")).to_be_hidden(timeout=10000)
        expect(app.locator("#teamMe .tb-card")).to_have_count(1)
        return page, app

    def clean(self):
        self.assertEqual((self.missing, self.errors), ([], []))
        self.assertEqual([url for url in self.outside if "fonts.g" not in url], [])

    def shot(self, page, name):
        page.locator("#d-appli").screenshot(path=str(OUT / f"{name}.png"))

    def test_story_runs_in_the_real_interface(self):
        for lang in PAGES:
            with self.subTest(lang=lang):
                page, app = self.open(lang)
                said = json.loads(page.locator("#d-data").text_content() or "{}")["s"]
                button, status = page.locator("#d-btn"), page.locator("#d-statut")
                shift = page.evaluate("scrollY")
                expect(app.locator('#cheatButtons [data-cheat="exp_share"]')).to_have_attribute("aria-pressed", "false")
                page.wait_for_timeout(800)
                self.shot(page, f"{lang}_0_route")
                button.click()
                expect(app.locator("#teamFoe .tb-sheet")).to_have_count(1, timeout=9000)
                expect(status).to_have_text(said[1], timeout=9000)
                expect(app.locator("#teamFoe .tb-cap")).to_have_count(0)
                app.locator('[data-cheat="master_ball"]').click()
                expect(status).to_have_text(said[2])
                expect(app.locator("#teamFoe .tb-ball b")).to_have_text("100 %")
                self.shot(page, f"{lang}_2_ball")
                me, foe, picture = (app.locator(name).bounding_box() or {} for name in ("#teamMe", "#teamFoe", "#demoJeu"))
                self.assertGreaterEqual(picture["x"], me["x"] + me["width"] - 1)
                self.assertLessEqual(picture["x"] + picture["width"], foe["x"] + 1)
                button.click()
                page.wait_for_timeout(300)
                button.click()
                expect(status).to_have_text(said[3])
                button.click()
                expect(status).to_have_text(said[4], timeout=5000)
                expect(app.locator("#teamMe .tb-card")).to_have_count(2)
                expect(app.locator('#cheatButtons [data-cheat="exp_share"]')).to_have_attribute("aria-pressed", "true", timeout=5000)
                self.shot(page, f"{lang}_4_exp")
                for step, foe in ((5, "14 / 14"), (6, "9 / 14"), (7, "4 / 14")):
                    button.click()
                    page.wait_for_timeout(200)
                    button.click()
                    expect(status).to_have_text(said[step])
                    expect(app.locator("#teamFoe .tb-pv")).to_have_text(foe)
                self.shot(page, f"{lang}_7_combat")
                button.click()
                page.wait_for_timeout(200)
                button.click()
                expect(status).to_have_text(said[8])
                expect(app.locator("#teamFoe")).to_be_hidden()
                expect(page.locator("#d-fin")).to_be_visible()
                self.assertGreater(page.locator("#d-fin").evaluate("e => +getComputedStyle(e).opacity"), 0.9)
                page.locator("#demo").screenshot(path=str(OUT / f"{lang}_8_fin.png"))
                button.click()
                expect(status).to_have_text(said[0])
                expect(app.locator("#teamMe .tb-card")).to_have_count(1)
                self.assertLess(abs(page.evaluate("scrollY") - shift), 400)
                self.clean()

    def test_real_menus_work(self):
        page, app = self.open("fr")
        app.locator("#teamMe .tb-more").click()
        expect(app.locator("#ficheModal")).to_be_visible()
        expect(app.locator("#ficheBody")).to_contain_text("Arcko", timeout=8000)
        page.wait_for_timeout(600)
        self.shot(page, "fr_fiche")
        page.keyboard.press("Escape")
        expect(app.locator("#ficheModal")).to_be_hidden()
        app.locator("#minimapWrap").click()
        expect(app.locator("#mapModalEncounters .enc-row")).to_have_count(3)
        page.wait_for_timeout(600)
        self.shot(page, "fr_carte")
        app.locator("#mapModalClose").click()
        app.locator('[data-cheat="repel"]').click()
        expect(page.locator("#d-statut")).to_contain_text("a besoin de l'application")
        app.locator("#reopenLibraryBtn").click()
        expect(app.locator("#libraryScreen")).to_be_visible()
        expect(page.locator("#d-btn")).to_have_text("Relancer la partie")
        page.wait_for_timeout(1200)
        self.shot(page, "fr_bibliotheque")
        page.locator("#d-btn").click()
        expect(app.locator("#libraryScreen")).to_be_hidden()
        expect(app.locator("#teamMe .tb-card")).to_have_count(1, timeout=5000)
        self.clean()

    def test_never_talks_to_a_local_pklab(self):
        page, _ = self.open("fr")
        page.wait_for_timeout(4000)
        self.assertFalse([url for url in self.outside if "localhost" in url or "127.0.0.1" in url])
        blocked = page.frames[1].evaluate("fetch('http://127.0.0.1:8731/pklab.html').then(() => 'ouvert', () => 'bloque')")
        self.assertEqual(blocked, "bloque")

    def test_works_when_the_file_is_opened_directly(self):
        for lang, path in PAGES.items():
            with self.subTest(lang=lang):
                page = self.browser.new_page(viewport={"width": 1440, "height": 1000}, locale="fr-FR")
                self.addCleanup(page.close)
                page.goto((SITE / path.removeprefix("/base/")).as_uri())
                page.locator("#demo").scroll_into_view_if_needed()
                app, button, status = page.frame_locator("#d-cadre"), page.locator("#d-btn"), page.locator("#d-statut")
                said = json.loads(page.locator("#d-data").text_content() or "{}")["s"]
                expect(button).to_be_enabled(timeout=20000)
                expect(app.locator("#majGate")).to_be_hidden(timeout=10000)
                expect(app.locator("#cheatButtons .cheat-btn")).to_have_count(6)
                button.click()
                expect(status).to_have_text(said[1], timeout=9000)
                expect(app.locator("#teamFoe .tb-sheet")).to_have_count(1)
                button.click()
                expect(status).to_have_text(said[2])
                expect(app.locator("#teamFoe .tb-ball b")).to_have_text("100 %")
                me, foe, picture = (app.locator(name).bounding_box() or {} for name in ("#teamMe", "#teamFoe", "#demoJeu"))
                self.assertGreaterEqual(picture["x"], me["x"] + me["width"] - 1)
                self.assertLessEqual(picture["x"] + picture["width"], foe["x"] + 1)
                self.shot(page, f"{lang}_fichier")
                button.click()
                expect(status).to_have_text(said[3], timeout=9000)
                app.locator("#teamMe .tb-more").first.click()
                expect(app.locator("#ficheBody .fiche-sec").nth(3)).to_be_visible(timeout=8000)

    def test_page_never_overflows(self):
        for size in ((1920, 1080), (1024, 768), (768, 1024), (390, 844), (320, 640)):
            with self.subTest(size=size):
                page, _ = self.open("fr", size)
                page.wait_for_timeout(500)
                page.locator("#demo").screenshot(path=str(OUT / f"taille_{size[0]}.png"))
                self.assertLessEqual(page.evaluate("document.documentElement.scrollWidth - innerWidth"), 0)
                self.clean()


if __name__ == "__main__":
    unittest.main()

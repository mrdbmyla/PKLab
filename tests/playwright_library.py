import mimetypes
from pathlib import Path
import sys
import time
import unittest
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright


ROOT = Path(__file__).resolve().parents[1]
HTML = ROOT / "pklab.html"
ORIGIN = "http://127.0.0.1:8732"


def respond(route):
    url = urlsplit(route.request.url)
    if url.netloc != "127.0.0.1:8732":
        return route.abort()
    if url.path == "/api/created-roms":
        return route.fulfill(json={"roms": [dict(path="C:/r/game.nds", name="Test", kind="shiny",
                                                 game="W2", engine="melonds", date=int(time.time()*1000),
                                                 odds="1 / 100", seed=1, report=True)]})
    if url.path.startswith("/api/"):
        return route.fulfill(json={})
    if url.path == "/pklab.html":
        return route.fulfill(body=HTML.read_bytes(), content_type="text/html; charset=utf-8")
    asset = (ROOT / url.path.lstrip("/")).resolve()
    if not asset.is_relative_to(ROOT / "data") or not asset.is_file():
        return route.fulfill(status=404, body="")
    return route.fulfill(body=asset.read_bytes(), content_type=mimetypes.guess_type(asset.name)[0] or "application/octet-stream")


class Library(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        browser = pw.chromium.launch(headless=True)
        cls.browser = browser
        cls.addClassCleanup(browser.close)
        page = cls.page = browser.new_page(viewport={"width": 1920, "height": 1009}, locale="fr-FR",
                                           service_workers="block", offline=True)
        page.context.route("**/*", respond)
        page.add_init_script("""for (const [k,v] of Object.entries({welcomed:1,langChosen:1, lang:'fr',seenVersion:'1.0.7'}))
                                  localStorage.setItem('pklab.'+k,v)""")
        page.goto(ORIGIN + "/pklab.html")
        expect(page.locator("#libraryScreen")).to_be_visible()

    def test_created_action_is_not_a_library_grid(self):
        self.page.evaluate("setLibView('roms')")
        self.page.evaluate("loadCreatedRoms()")
        button = self.page.locator("#createdList .lx-rom .lx-btn").first
        expect(button).to_be_visible()
        self.assertNotEqual(button.evaluate("e => getComputedStyle(e).display"), "grid")
        self.assertLess(button.bounding_box()["width"], 360)
        expect(self.page.locator("#libraryScreen")).to_have_css("display", "grid")

    def test_friends_precedes_tools_in_both_tab_directions(self):
        self.page.evaluate("setLibView('lib')")
        friends = self.page.locator("#socialLibrary")
        tools = self.page.locator("#randoToggle")
        tools.focus()
        self.page.keyboard.press("Shift+Tab")
        expect(friends).to_be_focused()
        self.page.keyboard.press("Tab")
        expect(tools).to_be_focused()

    def test_embedded_game_menu_control_is_visible_and_contrasting(self):
        self.page.evaluate("""() => {
            const menu = document.querySelector('#embeddedMenuBar');
            menu.replaceChildren(Object.assign(document.createElement('button'), {
                className: 'dsm-menu-label', textContent: 'Controls and screens'
            }));
            menu.classList.add('shown');
        }""")
        control = self.page.locator("#embeddedMenuBar .dsm-menu-label")
        expect(control).to_be_visible()
        def style():
            return control.evaluate("""e => {
            const s = getComputedStyle(e);
            const rgb = s.color.match(/[\\d.]+/g).slice(0, 3).map(Number);
            const bg = s.backgroundColor.match(/[\\d.]+/g).map(Number);
            const linear = n => (n /= 255) <= .04045 ? n / 12.92 : ((n + .055) / 1.055) ** 2.4;
            const lum = rgb => .2126 * linear(rgb[0]) + .7152 * linear(rgb[1]) + .0722 * linear(rgb[2]);
            const l1 = lum(rgb), l2 = lum(bg);
            return {color:s.color, background:s.backgroundColor, weight:Number(s.fontWeight),
                border:s.borderColor, contrast:(Math.max(l1,l2)+.05)/(Math.min(l1,l2)+.05)};
        }""")
        original = self.page.evaluate("document.documentElement.dataset.fond || ''")
        try:
            for fond in ("bleu", "noir", "clair"):
                self.page.evaluate("(fond) => document.documentElement.dataset.fond = fond", fond)
                current = style()
                self.assertNotEqual(current["background"], "rgba(0, 0, 0, 0)")
                self.assertGreaterEqual(current["weight"], 600)
                self.assertGreaterEqual(current["contrast"], 4.5, (fond, current))
            control.evaluate("(e) => e.classList.add('active-trigger')")
            active = style()
            self.assertNotEqual(active["background"], current["background"])
        finally:
            self.page.evaluate("""fond => {
                if (fond) document.documentElement.dataset.fond = fond;
                else delete document.documentElement.dataset.fond;
            }""", original)

    def test_about_updates_and_settings_are_full_pages(self):
        for button, page in (("#aboutBtn", "#aboutModal"), ("#majBtn", "#majModal"), ("#setBtn", "#setModal")):
            for leave in ("Escape", "back"):
                self.page.evaluate("setLibView('lib')")
                self.page.locator(button).click()
                back = self.page.locator(page + " .pk-back")
                expect(back).to_be_focused()
                box = self.page.locator(page + " .tm-card").bounding_box()
                self.assertEqual([round(box[k]) for k in ("x", "y", "width", "height")], [0, 0, 1920, 1009])
                if leave == "back":
                    back.click()
                else:
                    self.page.keyboard.press(leave)
                expect(self.page.locator(page)).to_be_hidden()
                expect(self.page.locator(button)).to_be_focused()

    def test_about_fits_without_scrolling_and_its_links_are_known(self):
        self.addCleanup(self.page.set_viewport_size, {"width": 1920, "height": 1009})
        known = (ROOT / "rust/crates/pklab-app/src/routes.rs").read_text("utf-8")
        for width, height in ((1920, 1009), (1180, 820), (1280, 720)):
            self.page.set_viewport_size({"width": width, "height": height})
            self.page.locator("#aboutBtn").click()
            body = self.page.locator("#aboutModal .ab-body")
            self.assertLessEqual(body.evaluate("e => e.scrollHeight - e.clientHeight"), 0, (width, height))
            for key in body.locator("[data-link]").evaluate_all("a => a.map(e => e.dataset.link)"):
                self.assertIn(f'("{key}", "https://', known)
            self.page.keyboard.press("Escape")

    def fresh_theme_page(self, storage_state=None):
        context = self.browser.new_context(locale="fr-FR", service_workers="block", storage_state=storage_state)
        self.addCleanup(context.close)
        context.route("**/*", respond)
        context.add_init_script("""Math.random = () => 0.999;
            localStorage.setItem('pklab.welcomed', '1');""")
        page = context.new_page()
        page.goto(ORIGIN + "/pklab.html")
        expect(page.locator("#majGate")).to_be_hidden(timeout=15000)
        return page

    def test_fresh_profile_defaults_to_blue(self):
        page = self.fresh_theme_page()
        page.locator("#setBtn").click()
        expect(page.locator("#setModal button[data-fond=bleu]")).to_have_attribute("aria-pressed", "true")

    def test_manual_background_and_accent_survive_a_new_session(self):
        page = self.fresh_theme_page()
        page.locator("#setBtn").click()
        page.locator("#setModal button[data-fond=noir]").click()
        page.locator("#setModal button[data-teinte=menthe]").click()
        state = page.context.storage_state()
        for current in (page, self.fresh_theme_page(state)):
            if current is page:
                page.reload()
                expect(page.locator("#majGate")).to_be_hidden(timeout=15000)
            expect(current.locator("html")).to_have_attribute("data-fond", "noir")
            current.locator("#setBtn").click()
            expect(current.locator("#setModal button[data-fond=noir]")).to_have_attribute("aria-pressed", "true")
            expect(current.locator("#setModal button[data-teinte=menthe]")).to_have_attribute("aria-pressed", "true")


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1].endswith(".html"):
        HTML = Path(sys.argv.pop(1))
    unittest.main()

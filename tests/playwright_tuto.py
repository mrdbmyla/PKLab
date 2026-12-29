import unittest
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright
from playwright_library import ORIGIN, ROOT, respond

OUT = Path(__file__).resolve().parents[1] / "_3dstest" / "tuto" / "vues"
PANEL = ROOT / "rust/crates/pklab-app/src/panel.js"
SIZES = ((1920, 1009), (1366, 768), (1280, 720), (1000, 720), (700, 720))
CHECK = """() => {
    const bad = [], box = document.getElementById('tuto'), R = e => e.getBoundingClientRect(), b = R(box);
    if (b.left < -1 || b.right > innerWidth + 1 || b.top < -1 || b.bottom > innerHeight + 1) bad.push('fenetre');
    const stage = R(box.querySelector('.tu-stage')), spot = R(box.querySelector('#tutoSpot')), tip = R(box.querySelector('.tu-tip'));
    if (spot.left < stage.left - 1 || spot.right > stage.right + 1 || spot.top < stage.top - 1 || spot.bottom > stage.bottom + 1) bad.push('projecteur');
    if (tip.left < stage.left - 1 || tip.right > stage.right + 1 || tip.top < stage.top - 1 || tip.bottom > stage.bottom + 1) bad.push('bulle');
    const task = box.querySelector('.tu-todo'), label = R(task.querySelector('b')), detail = R(task.querySelector('span'));
    if (!task.hidden && label.right > detail.left + 1) bad.push('consigne');
    const dots = box.querySelector('.tu-dots');
    if (dots.scrollWidth > dots.clientWidth + 1) bad.push('compteur');
    for (const i of box.querySelectorAll('img')) if (i.complete && !i.naturalWidth) bad.push('image ' + i.src);
    if (/undefined|POKEMON/.test(box.textContent)) bad.push('undefined');
    return [...new Set(bad)];
}"""


def answer(route):
    path = urlsplit(route.request.url).path.lstrip("/")
    asset = ROOT / path
    if path == "favicon.png" or path.startswith("boxart/"):
        if asset.is_file():
            return route.fulfill(body=asset.read_bytes(), content_type="image/png")
    return respond(route)


class Tuto(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        OUT.mkdir(parents=True, exist_ok=True)
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(cls.browser.close)

    def start(self, size=(1366, 768), lang="fr", fond="bleu", welcomed=False, game=None, pads=()):
        context = self.browser.new_context(viewport={"width": size[0], "height": size[1]}, locale="fr-FR", service_workers="block")
        self.addCleanup(context.close)
        context.route("**/*", answer)
        if game is not None:
            context.add_init_script(path=PANEL)
            context.route("**/api/game-settings", lambda route: route.fulfill(json=game))
            context.route("**/api/game-pads", lambda route: route.fulfill(json={"held": [], "pads": list(pads)}))
        page = context.new_page()
        self.errors = []
        page.on("pageerror", lambda e: self.errors.append(str(e)))
        seen = "localStorage.setItem('pklab.welcomed',1);" if welcomed else ""
        page.add_init_script(seen
                             + f"for (const [k,v] of Object.entries({{langChosen:1,lang:'{lang}',fond:'{fond}',teinte:'violet'}})) localStorage.setItem('pklab.'+k,v)")
        page.goto(ORIGIN + "/pklab.html")
        expect(page.locator("#majGate")).to_be_hidden(timeout=15000)
        return page

    def finish_tour(self, page):
        page.locator("#welcomeTutoBtn").click()
        for _ in range(12):
            page.keyboard.press("ArrowRight")
        expect(page.locator("#tuto .tu-todo")).to_be_visible(timeout=1000)
        page.keyboard.press("ArrowRight")

    def test_last_step_hides_the_task_but_previous_step_keeps_it(self):
        for lang in ("fr", "en", "es"):
            with self.subTest(lang=lang):
                page = self.start(lang=lang)
                self.finish_tour(page)
                expect(page.locator("#tuto .tu-todo")).to_be_hidden(timeout=1000)
                page.keyboard.press("ArrowLeft")
                expect(page.locator("#tuto .tu-todo")).to_be_visible(timeout=1000)

    def test_last_step_explains_how_to_open_controls_without_a_game(self):
        for lang, label, advice in (("fr", "Touches et écrans", "Lance un jeu"),
                                    ("en", "Controls and screens", "Start a game"),
                                    ("es", "Controles y pantallas", "Inicia un juego")):
            with self.subTest(lang=lang):
                page = self.start(size=(700, 720), lang=lang, game={"model": None})
                self.finish_tour(page)
                button = page.get_by_role("button", name=label, exact=True)
                expect(button).to_be_visible(timeout=1000)
                button.focus()
                page.keyboard.press("Enter")
                expect(page.locator("#tuto").get_by_role("status").filter(has_text=advice)).to_be_visible(timeout=1000)
                expect(page.locator("#tuto")).to_be_visible()
                expect(button).to_be_focused()
                self.assertEqual(page.evaluate(CHECK), [])
                self.assertEqual(self.errors, [])

    def test_last_step_opens_the_real_controls_panel_in_three_languages(self):
        game = {"model": "ds", "settings": {"ds": {"A": 65}, "pad": {"A": ["South"]}, "shortcuts": {}}}
        for lang, label in (("fr", "Touches et écrans"), ("en", "Controls and screens"), ("es", "Controles y pantallas")):
            with self.subTest(lang=lang):
                page = self.start(lang=lang, game=game)
                self.finish_tour(page)
                page.get_by_role("button", name=label, exact=True).click(timeout=1000)
                panel = page.get_by_role("dialog", name=label)
                expect(panel).to_be_visible(timeout=1000)
                expect(panel.locator("#gp-pad")).to_be_focused()
                expect(page.locator("#tuto")).to_be_hidden()
                page.keyboard.press("Escape")
                expect(panel).to_be_hidden()
                expect(page.locator("#helpBtn")).to_be_focused()
                self.assertEqual(self.errors, [])

    def test_panel_shows_controller_symbols_and_accessible_binding_names(self):
        bindings = {"Up": ["DPadUp", "StickUp"], "A": ["South"], "B": ["East"], "X": ["West"], "Y": ["North"]}
        game = {"model": "ds", "settings": {"ds": dict.fromkeys(bindings, 65), "pad": bindings, "shortcuts": {}}}
        for pad, names in (("Xbox Controller", ("A", "B", "X", "Y")),
                           ("DualSense Wireless Controller", ("Cross", "Circle", "Square", "Triangle")),
                           ("", ("A / Cross", "B / Circle", "X / Square", "Y / Triangle"))):
            with self.subTest(pad=pad):
                page = self.start(lang="en", welcomed=True, game=game, pads=(pad,) if pad else ())
                page.route("**/api/embedded-menu", lambda route: route.fulfill(json={"menu": [{"label": "Controls and screens", "items": []}]}))
                page.evaluate("loadEmbeddedMenu()")
                page.locator("#embeddedMenuBar .dsm-menu-label").evaluate("button => button.click()")
                panel = page.get_by_role("dialog", name="Controls and screens")
                expect(panel).to_be_visible(timeout=1000)
                device = f"Connected: {pad}" if pad else "Controller disconnected"
                expect(panel.get_by_role("status").filter(has_text=device)).to_be_visible(timeout=1000)
                expect(panel.get_by_role("button", name="Up, Controller : D-pad Up", exact=True).locator("svg")).to_be_visible(timeout=1000)
                expect(panel.get_by_role("button", name="Up, Controller : Left stick Up", exact=True).locator("svg")).to_be_visible(timeout=1000)
                for command, label in zip("ABXY", names):
                    binding = panel.get_by_role("button", name=f"{command}, Controller : {label}", exact=True)
                    glyphs = binding.locator("svg")
                    expect(glyphs).to_have_count(2 if not pad else 1, timeout=1000)
                    for glyph in glyphs.all():
                        expect(glyph).to_be_visible()
                        expect(glyph).to_have_attribute("aria-hidden", "true")
                    if not pad.startswith("DualSense"):
                        expect(glyphs.first).to_have_text(command)
                    if not pad.startswith("Xbox"):
                        expect(glyphs.last.locator("g")).to_be_visible()
                self.assertEqual(self.errors, [])

    def test_first_launch_offers_the_tour_and_it_can_be_skipped(self):
        page = self.start()
        expect(page.locator("#welcomeTutoBtn")).to_be_focused()
        page.screenshot(path=OUT / "accueil.png")
        page.locator("#welcomeOkBtn").click()
        expect(page.locator("#welcomeScreen")).to_be_hidden()
        expect(page.locator("#tuto")).to_be_hidden()
        self.assertEqual(page.evaluate("localStorage.getItem('pklab.welcomed')"), "1")
        for leave in ("button", "Escape", "gamepad"):
            page.locator("#helpBtn").click()
            page.locator("#welcomeTutoBtn").click()
            expect(page.locator("#tuto")).to_be_visible()
            page.locator("#tutoNext").click()
            if leave == "button":
                page.locator("#tutoSkip").click()
            elif leave == "Escape":
                page.keyboard.press("Escape")
            else:
                page.evaluate("document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true}))")
            expect(page.locator("#tuto")).to_be_hidden()
            expect(page.locator("#helpBtn")).to_be_focused()
        self.assertEqual(self.errors, [])

    def test_tour_uses_the_selected_full_screen_spotlight(self):
        page = self.start()
        page.locator("#welcomeTutoBtn").click()
        expect(page.locator("#tuto .tu-stage")).to_be_visible()
        expect(page.locator("#tuto .tu-tip")).to_be_visible()
        expect(page.locator("#tutoSpot")).to_be_visible()
        expect(page.locator("#tuto .tu-stage img")).to_have_attribute("src", "/data/tuto/biblio.png")
        expect(page.locator("#tuCount")).to_have_text("Étape 1 / 14")
        self.assertEqual(page.locator("#tuto .tu-scene").count(), 0)
        self.assertTrue(page.evaluate("document.querySelector('#tuto').getBoundingClientRect().width >= innerWidth - 1"))
        page.locator("#tutoSpot").click()
        expect(page.locator("#tuto h2")).to_have_text("Ton rival sort Gobou")
        expect(page.locator("#tuto .tu-stage img")).to_have_attribute("src", "/data/tuto/jeu.png")

    def test_cheat_and_keyboard_spotlights_cover_the_requested_controls(self):
        page = self.start()
        page.locator("#welcomeTutoBtn").click()
        for _ in range(10):
            page.locator("#tutoNext").click()
        expect(page.locator("#tuto h2")).to_have_text("Utilise une triche")
        cheat = page.locator("#tutoSpot").evaluate("(e) => [e.style.left,e.style.top,e.style.width,e.style.height]")
        self.assertEqual(cheat, ["12px", "103px", "294px", "311px"])
        for _ in range(2):
            page.locator("#tutoNext").click()
        expect(page.locator("#tuto h2")).to_have_text("Touches et manette")
        expect(page.locator("#tuto .tu-stage img")).to_have_attribute("src", "/data/tuto/jeu.png")
        keys = page.locator("#tutoSpot").evaluate("(e) => [e.style.left,e.style.top,e.style.width,e.style.height]")
        self.assertEqual(keys, ["375px", "28px", "245px", "14px"])

    def test_quick_state_buttons_show_their_keyboard_shortcuts(self):
        page = self.start(size=(1600, 900))
        page.locator("#welcomeOkBtn").click()
        expect(page.locator("#ndsStateSave")).to_be_hidden()
        page.evaluate("document.querySelectorAll('#ndsStateSave, #ndsStateLoad').forEach(button => button.hidden = false)")
        expect(page.locator("#ndsStateSave")).to_be_visible()
        expect(page.locator("#ndsStateSave span")).to_have_text("Créer un état rapide")
        expect(page.locator("#ndsStateLoad span")).to_have_text("Charger l’état rapide")
        expect(page.locator("#ndsStateSave kbd")).to_have_text("Maj + F1")
        expect(page.locator("#ndsStateSave")).to_have_attribute("aria-keyshortcuts", "Shift+F1")
        expect(page.locator("#ndsStateLoad kbd")).to_have_text("F1")
        expect(page.locator("#ndsStateLoad")).to_have_attribute("aria-keyshortcuts", "F1")
        for button_id in ("ndsStateSave", "ndsStateLoad"):
            layout = page.locator(f"#{button_id}").evaluate("(e) => { const r = e.getBoundingClientRect(), s = e.querySelector('span').getBoundingClientRect(), k = e.querySelector('kbd').getBoundingClientRect(); return {top: r.top, bottom: r.bottom, labelBottom: s.bottom, keyTop: k.top, keyBottom: k.bottom}; }")
            self.assertLessEqual(layout["labelBottom"] + 1, layout["keyTop"], f"{button_id}: {layout}")
            self.assertGreaterEqual(layout["top"], 0, f"{button_id}: {layout}")
            self.assertLessEqual(layout["keyBottom"], 48, f"{button_id}: {layout}")
        self.assertEqual(self.errors, [])
        for lang, shortcut, save, load in (("en", "Shift + F1", "Save state", "Load state"),
                                            ("es", "Mayús + F1", "Guardar estado", "Cargar estado")):
            localized = self.start(size=(1600, 900), lang=lang)
            localized.locator("#welcomeOkBtn").click()
            localized.evaluate("document.querySelector('#ndsStateSave').hidden = false")
            localized.evaluate("document.querySelector('#ndsStateLoad').hidden = false")
            expect(localized.locator("#ndsStateSave span")).to_have_text(save)
            expect(localized.locator("#ndsStateLoad span")).to_have_text(load)
            expect(localized.locator("#ndsStateSave kbd")).to_have_text(shortcut)
            for button_id in ("ndsStateSave", "ndsStateLoad"):
                layout = localized.locator(f"#{button_id}").evaluate("(e) => { const r = e.getBoundingClientRect(), s = e.querySelector('span').getBoundingClientRect(), k = e.querySelector('kbd').getBoundingClientRect(); return {height: r.height, labelRight: s.right, keyLeft: k.left, keyRight: k.right, width: r.width, labelScroll: e.querySelector('span').scrollWidth, labelWidth: s.width, labelBottom: s.bottom, keyTop: k.top}; }")
                self.assertEqual(layout["height"], 36, f"{button_id}: {layout}")
                self.assertLessEqual(layout["labelBottom"] + 1, layout["keyTop"], f"{button_id}: {layout}")
                self.assertLessEqual(layout["labelScroll"], layout["labelWidth"] + 1, f"{button_id}: {layout}")
            for width in (900, 1024, 1600, 1701, 1920):
                localized.set_viewport_size({"width": width, "height": 900})
                for button_id in ("ndsStateSave", "ndsStateLoad"):
                    fits = localized.locator(f"#{button_id} span").evaluate("(e) => e.scrollWidth <= e.clientWidth + 1")
                    self.assertTrue(fits, f"{lang} {width}px {button_id} label overflows")

    def test_next_is_never_blocked_and_arrows_work(self):
        page = self.start()
        page.locator("#welcomeTutoBtn").click()
        for _ in range(13):
            page.locator("#tutoNext").click()
        expect(page.locator("#tuto h2")).to_have_text("À toi de jouer !")
        page.keyboard.press("ArrowLeft")
        expect(page.locator("#tuto h2")).to_have_text("Touches et manette")
        page.locator("#tutoPrev").click()
        expect(page.locator("#tuto h2")).to_have_text("Règle la vitesse")
        for _ in range(3):
            page.locator("#tutoNext").click()
        expect(page.locator("#tuto")).to_be_hidden()

    def test_new_topics_are_playable_in_three_languages(self):
        for lang, labels in (("fr", ("Réorganise ton équipe", "Ouvre la fiche technique", "Utilise une triche", "Règle la vitesse", "Touches et manette")),
                             ("en", ("Reorder your team", "Open the info sheet", "Use a cheat", "Set the speed", "Keyboard and gamepad")),
                             ("es", ("Reordena tu equipo", "Abre la ficha técnica", "Usa un truco", "Ajusta la velocidad", "Teclado y mando"))):
            page = self.start(lang=lang)
            page.locator("#welcomeTutoBtn").click()
            for _ in range(8):
                page.locator("#tutoNext").click()
            for title in labels:
                expect(page.locator("#tuto h2")).to_have_text(title)
                expect(page.locator("#tutoSpot")).to_be_visible()
                page.locator("#tutoSpot").click()
            self.assertEqual(self.errors, [])

    def test_spotlight_guides_through_all_five_added_topics(self):
        page = self.start()
        page.locator("#welcomeTutoBtn").click()
        for _ in range(8):
            page.locator("#tutoSpot").click()
        for title in ("Réorganise ton équipe", "Ouvre la fiche technique", "Utilise une triche", "Règle la vitesse", "Touches et manette"):
            expect(page.locator("#tuto h2")).to_have_text(title)
            page.locator("#tutoNext").click()
        expect(page.locator("#tuto h2")).to_have_text("À toi de jouer !")

    def test_every_situation_can_be_played_with_the_keyboard(self):
        page = self.start()
        page.keyboard.press("Enter")
        for _ in range(13):
            page.keyboard.press("ArrowRight")
            self.assertTrue(page.evaluate("document.activeElement.closest('#tuto') !== null"))
        expect(page.locator("#tutoNext")).to_have_text("Commencer à jouer")
        page.keyboard.press("Enter")
        expect(page.locator("#tuto")).to_be_hidden()
        self.assertEqual(self.errors, [])

    def test_every_state_fits_in_every_size_language_and_background(self):
        cases = [(size, "fr", "bleu") for size in SIZES] + [((1280, 720), lang, "bleu") for lang in ("en", "es")] + [((1366, 768), "fr", f) for f in ("noir", "clair")]
        for size, lang, fond in cases:
            page = self.start(size, lang, fond)
            page.locator("#welcomeTutoBtn").click()
            for step in range(14):
                page.wait_for_function("[...document.querySelectorAll('#tuto img')].every(i => i.complete)")
                with self.subTest(size=size, lang=lang, fond=fond, step=step):
                    self.assertEqual(page.evaluate(CHECK), [])
                if size == (1366, 768) and lang == "fr" and fond == "bleu" and step in (0, 3, 8, 10, 11, 12, 13):
                    page.screenshot(path=OUT / f"spot_{step}.png")
                if step < 13:
                    page.locator("#tutoNext").click()
            self.assertEqual(self.errors, [])


if __name__ == "__main__":
    unittest.main()

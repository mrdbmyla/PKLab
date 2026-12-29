import unittest
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright
from playwright_library import ORIGIN, ROOT, respond

OUT = Path(__file__).resolve().parents[1] / "_3dstest" / "tuto" / "vues"
SIZES = ((1920, 1009), (1366, 768), (1280, 720), (1000, 720), (700, 720))
PLAY = (("choix", "ok"), ("zi", "ch", "ok"), ("deja", "ok"), ("cree", "ko", "ok"), ("un", "ok"), ("shiny", "edit", "fix", "ok"), ("non", "ok"), ("order",), ("fiche",), ("rare_candy",), ("speed",), ("pad",), ())
CHECK = """() => {
    const bad = [], box = document.getElementById('tuto'), R = e => e.getBoundingClientRect(), b = R(box);
    if (b.left < 0 || b.right > innerWidth + 1 || b.top < 0 || b.bottom > innerHeight + 1) bad.push('fenetre');
    if (innerWidth > 760 && box.scrollHeight > box.clientHeight + 1) bad.push('defile ' + (box.scrollHeight - box.clientHeight));
    if (box.scrollWidth > box.clientWidth + 1) bad.push('large');
    const scene = box.querySelector('.tu-scene'), s = R(scene);
    if (scene.scrollHeight > scene.clientHeight + 1 || scene.scrollWidth > scene.clientWidth + 1) bad.push('scene');
    for (const e of scene.querySelectorAll('*')) { const r = R(e); if (r.width && !e.closest('svg') && !e.closest('.ko') && (r.bottom > s.bottom + 1 || r.right > s.right + 1 || r.top < s.top - 1)) bad.push('dehors ' + e.className); }
    for (const e of box.querySelectorAll('b, span, button, h2')) if (e.clientWidth && e.scrollWidth > e.clientWidth + 1) bad.push('coupe ' + e.textContent.trim());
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

    def start(self, size=(1366, 768), lang="fr", fond="bleu", welcomed=False):
        context = self.browser.new_context(viewport={"width": size[0], "height": size[1]}, locale="fr-FR", service_workers="block")
        self.addCleanup(context.close)
        context.route("**/*", answer)
        page = context.new_page()
        self.errors = []
        page.on("pageerror", lambda e: self.errors.append(str(e)))
        seen = "localStorage.setItem('pklab.welcomed',1);" if welcomed else ""
        page.add_init_script("sessionStorage.setItem('pklab.themeSession','1');" + seen
                             + f"for (const [k,v] of Object.entries({{langChosen:1,lang:'{lang}',fond:'{fond}',teinte:'violet'}})) localStorage.setItem('pklab.'+k,v)")
        page.goto(ORIGIN + "/pklab.html")
        expect(page.locator("#majGate")).to_be_hidden(timeout=15000)
        return page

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

    def test_next_is_never_blocked_and_arrows_work(self):
        page = self.start()
        page.locator("#welcomeTutoBtn").click()
        for _ in range(len(PLAY) - 1):
            page.locator("#tutoNext").click()
        expect(page.locator("#tuto h2")).to_have_text("À toi de jouer !")
        page.keyboard.press("ArrowLeft")
        expect(page.locator("#tuto h2")).to_have_text("Touches et manette")
        page.locator("#tuto [data-step='1']").click()
        expect(page.locator("#tuto h2")).to_have_text("Ton rival sort Gobou")
        page.locator(f"#tuto [data-step='{len(PLAY) - 1}']").click()
        page.locator("#tutoNext").click()
        expect(page.locator("#tuto")).to_be_hidden()

    def test_new_topics_are_playable_in_three_languages(self):
        for lang, labels in (("fr", ("Réorganise ton équipe", "Ouvre la fiche technique", "Utilise une triche", "Règle la vitesse", "Touches et manette")),
                             ("en", ("Reorder your team", "Open the info sheet", "Use a cheat", "Set the speed", "Keyboard and gamepad")),
                             ("es", ("Reordena tu equipo", "Abre la ficha técnica", "Usa un truco", "Ajusta la velocidad", "Teclado y mando"))):
            page = self.start(lang=lang)
            page.locator("#welcomeTutoBtn").click()
            for step, move in enumerate(("order", "fiche", "rare_candy", "speed", "pad"), 7):
                page.locator(f"#tuto [data-step='{step}']").click()
                expect(page.locator("#tuto h2")).to_have_text(labels[step - 7])
                page.locator(f"#tuto [data-do='{move}']").click()
                expect(page.locator("#tuto .tu-say")).not_to_be_empty()
                page.locator("#tutoNext").click()
            self.assertEqual(self.errors, [])

    def test_team_banner_can_be_dragged_to_reorder(self):
        page = self.start()
        page.locator("#welcomeTutoBtn").click()
        page.locator("#tuto [data-step='7']").click()
        page.locator("#tuto .tu-banner").nth(2).drag_to(page.locator("#tuto .tu-banner").nth(0))
        expect(page.locator("#tuto .tu-banner").first).to_contain_text("Gobou")
        expect(page.locator("#tuto .tu-say")).to_contain_text("C'est fait")

    def test_every_situation_can_be_played_with_the_keyboard(self):
        page = self.start()
        page.keyboard.press("Enter")
        for moves in PLAY:
            for move in moves:
                target = page.locator(f"#tuto [data-do='{move}']:not(:disabled)").first
                target.focus()
                page.keyboard.press("Enter")
                self.assertTrue(page.locator("#tuto .tu-say").inner_text())
                self.assertTrue(page.evaluate("document.activeElement.closest('#tuto') !== null"))
            expect(page.locator("#tutoNext")).to_be_focused()
            expect(page.locator("#tutoNext")).to_have_class("tu-main")
            page.keyboard.press("Enter")
        expect(page.locator("#tuto")).to_be_hidden()
        self.assertEqual(self.errors, [])

    def test_every_state_fits_in_every_size_language_and_background(self):
        cases = [(size, "fr", "bleu") for size in SIZES] + [((1280, 720), lang, "bleu") for lang in ("en", "es")] + [((1366, 768), "fr", f) for f in ("noir", "clair")]
        for size, lang, fond in cases:
            page = self.start(size, lang, fond)
            page.locator("#welcomeTutoBtn").click()
            for step, moves in enumerate(PLAY):
                for move in (None, *moves):
                    if move:
                        page.locator(f"#tuto [data-do='{move}']:not(:disabled)").first.click()
                    page.wait_for_function("[...document.querySelectorAll('#tuto img')].every(i => i.complete)")
                    page.wait_for_timeout(520 if move in ("ko", "ok") else 30)
                    with self.subTest(size=size, lang=lang, fond=fond, step=step, move=move):
                        self.assertEqual(page.evaluate(CHECK), [])
                    if move in (None, "choix", "ok", "ko"):
                        page.screenshot(path=OUT / f"{lang}_{fond}_{size[0]}_{step}_{move or 'debut'}.png")
                page.locator("#tutoNext").click()
            self.assertEqual(self.errors, [])


if __name__ == "__main__":
    unittest.main()

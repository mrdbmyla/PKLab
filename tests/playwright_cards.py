import unittest
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import sync_playwright
from playwright_library import ORIGIN, respond

OUT = Path(__file__).resolve().parents[1] / "_3dstest" / "cartes"
SIZES = ((2560, 1369), (1920, 1009), (1536, 816), (1366, 768), (1280, 960), (1280, 720), (1000, 720))
RATIOS = {"ds": 2 / 3, "gba": 1.5, "gb": 10 / 9, "3ds": 5 / 6}
KEYS = ("hp", "atk", "def", "spa", "spd", "spe")


def mon(n, name, types, hp, top, **extra):
    return {"label": "1", "id": n, "name": name, "type1": types[0], "type2": types[1] if len(types) > 1 else None, "level": 55,
            "ability": "Régé-Force", "nature": "Modeste", "hpCur": hp, "hpMax": top, "ivs": dict(zip(KEYS, (31, 30, 2, 31, 20, 31))),
            "evs": dict(zip(KEYS, (252, 0, 4, 252, 0, 0))), "hiddenPower": {"type": "Glace", "power": 70}, "pid": n, "shiny": False, "status": None,
            "weak4": [], "weak2": ["Feu", "Glace", "Vol", "Psy"], "resist": ["Eau", "Electrik", "Combat", "Plante", "Fee"], "immune": [], **extra}


MAP = {"name": "X", "displayName": "Volucité", "width": 16, "height": 12, "x": 4, "y": 5, "originX": 0, "originY": 0, "owned": [1, 2], "ownedTotal": 9,
       "image": "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='256' height='300'><rect width='256' height='300' fill='green'/></svg>"}
PARTY = [mon(3, "Florizarre", ("Plante", "Poison"), 158, 158, active=True, shiny=True), mon(643, "Reshiram", ("Dragon", "Feu"), 80, 200),
         mon(608, "Mélancolux", ("Spectre", "Feu"), 0, 144), mon(34, "Nidoking", ("Poison", "Sol"), 30, 181, status="par"),
         mon(127, "Scarabrute", ("Insecte",), 140, 150), mon(596, "Mygavolt", ("Insecte", "Electrik"), 67, 67)]
BALLS = {"gen": 5, "status": None, "balls": [{"item": i, "pct": p, "qty": 3} for i, p in ((4, 21.7), (3, 32.5), (2, 43.4), (1, 100))]}
FOES = [mon(248, "Tyranocif", ("Roche", "Tenebres"), 120, 201, active=True, weak4=["Combat"], immune=["Psy"], threat2=["Reshiram"]),
        mon(94, "Ectoplasma", ("Spectre", "Poison"), 90, 138, active=True)]
SCENES = {
    "sauvage": dict(battleType="wild", mons=[{**FOES[0], "catch": BALLS}], foeBench=[], foeUnseen=0),
    "dresseur": dict(battleType="trainer", mons=FOES[:1], foeBench=[mon(25, "Pikachu", ("Electrik",), 0, 90)], foeUnseen=4),
    "double": dict(battleType="trainer", mons=FOES, foeBench=[], foeUnseen=4, playerMons=[{**m, "active": i < 2} for i, m in enumerate(PARTY)]),
    "repos": dict(battleType=None, mons=[], foeBench=[], foeUnseen=0, playerMons=[{**m, "active": False} for m in PARTY]),
}
CHECK = """ratio => {
    const bad = [], R = e => e.getBoundingClientRect(), ph = R(document.getElementById('gameViewPlaceholder'));
    const a = R(document.getElementById('teamMe')), b = document.getElementById('teamFoe'), right = b.hidden ? ph.right : R(b).left;
    for (const band of document.querySelectorAll('.tb-band:not([hidden])')) {
        const z = R(band);
        for (const e of band.querySelectorAll('.tb-card, .tb-sheet')) { const r = R(e); if (r.width && (r.left < z.left - 1 || r.right > z.right + 1 || r.top < z.top || r.bottom > z.bottom + 1)) bad.push('dehors ' + e.className + ' ' + Math.round(r.bottom - z.bottom)); }
        for (const e of band.querySelectorAll('.tb-n, .tb-r, .type-badge, .tb-types, .tb-more, .section-title, .tb-two b, .tb-st b, .tb-sheet h3 span')) if (e.scrollWidth > e.clientWidth + 1 && e.clientWidth) bad.push('coupe ' + e.textContent);
        const s = band.querySelector('.tb-sheet'); if (s) { const k = R(s).width / s.offsetWidth; if (13 * k < 9) bad.push('petit ' + (13 * k).toFixed(1)); }
    }
    if (document.scrollingElement.scrollHeight > innerHeight || document.scrollingElement.scrollWidth > innerWidth) bad.push('page');
    const c = document.getElementById('columns'); if (c.scrollHeight > c.clientHeight + 1) bad.push('colonne ' + (c.scrollHeight - c.clientHeight));
    for (const i of ['cheatPanel', 'minimapPanel']) if (document.getElementById(i).classList.contains('collapsed') || document.getElementById(i).hidden) bad.push('replie ' + i);
    return [...new Set(bad)];
}"""


class Cards(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        OUT.mkdir(parents=True, exist_ok=True)
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(browser.close)
        cls.browser = browser

    def open(self, size, scene, ratio=2 / 3, lang="fr", fond=None):
        self.state = {"game": "POKEMON B2", "romFiche": None, "updated": 1, "tick": 1, "playerMons": PARTY, "gameRatio": ratio, **SCENES[scene]}
        self.hunt = False
        self.sent, self.covers, self.errors = [], [], []
        page = self.browser.new_page(viewport={"width": size[0], "height": size[1]}, locale="fr-FR", service_workers="block")
        self.addCleanup(page.close)

        def answer(route):
            path = urlsplit(route.request.url).path
            if path == "/pokemon_battle_data.json":
                self.state["tick"] += 1
                return route.fulfill(json=self.state)
            if path == "/api/sidebar":
                self.sent.append(route.request.post_data_json)
            if path == "/api/embed-visibility" and "overlay" in route.request.post_data_json:
                self.covers.append(route.request.post_data_json["overlay"])
            if path == "/api/cheats":
                return route.fulfill(json={"cheats": [{"key": k, "label": k} for k in ("exp_share", "heal", "repel", "master_ball", "rare_candy", "money")]})
            if path == "/api/shiny4-status":
                return route.fulfill(json={"active": self.hunt, "slots": []})
            if path == "/api/minimap":
                return route.fulfill(json=MAP)
            return respond(route)

        page.context.route("**/*", answer)
        page.on("pageerror", lambda e: self.errors.append(str(e)))
        page.add_init_script("for (const [k,v] of Object.entries({welcomed:1,langChosen:1,seenVersion:'1.0.7',lang:'%s'%s})) localStorage.setItem('pklab.'+k,v); localStorage.setItem('pklab_collapsed_sections','[\"cheatPanel\",\"minimapPanel\"]')" % (lang, f",fond:'{fond}'" if fond else ""))
        page.goto(ORIGIN + "/pklab.html")
        page.evaluate("hideLibraryScreen()")
        page.wait_for_function("document.querySelectorAll('#teamMe .tb-card').length === 6")
        page.wait_for_timeout(1500)
        return page

    def test_everything_fits(self):
        for size in SIZES:
            for name, ratio in RATIOS.items():
                for scene in SCENES:
                    if scene == "repos" and name != "ds":
                        continue
                    with self.subTest(size=size, game=name, scene=scene):
                        page = self.open(size, scene, ratio)
                        page.screenshot(path=str(OUT / f"{scene}_{name}_{size[0]}x{size[1]}.png"))
                        self.assertEqual(page.evaluate(CHECK, ratio), [])
                        self.assertEqual(self.errors, [])
                        self.assertFalse(self.covers[-1])
                        page.close()

    def test_sheet_content_stays_inside_its_card(self):
        for size in ((1366, 900), (1165, 782), (1280, 960), (1920, 1009)):
            for scene in ("sauvage", "dresseur"):
                with self.subTest(size=size, scene=scene):
                    page = self.open(size, scene)
                    self.state["mons"] = [{**self.state["mons"][0], "id": 616, "name": "Escargaume", "type1": "Insecte", "type2": None}]
                    page.wait_for_function("document.querySelector('#teamFoe .tb-sheet h3 span').textContent === 'Escargaume'")
                    self.assertEqual(page.evaluate("""() => [...document.querySelectorAll('.tb-sheet')].flatMap(s => {
                        const right = s.getBoundingClientRect().right;
                        return [...s.querySelectorAll('*')].filter(e => e.getBoundingClientRect().right > right + 1 || e.matches('h3 span') && e.scrollWidth > e.clientWidth + 1).map(e => e.className || e.tagName);
                    })"""), [])
                    page.close()

    def test_top_bar_stays_inside_the_window(self):
        for lang in ("fr", "en", "es"):
            page = self.open((1920, 1009), "sauvage", lang=lang)
            page.evaluate("ndsStateSave.hidden = ndsStateLoad.hidden = shiny4Btn.hidden = false")
            for width in (1920, 1536, 1465, 1366, 1280, 1165, 1000):
                with self.subTest(lang=lang, width=width):
                    page.set_viewport_size({"width": width, "height": 782})
                    page.wait_for_timeout(200)
                    self.assertEqual(page.evaluate("""() => [...document.querySelectorAll('#topbar > *')].filter(e => e.offsetWidth && (e.getBoundingClientRect().right > innerWidth || e.getBoundingClientRect().left < 0)).map(e => e.id)"""), [])
                    if lang == "fr":
                        page.screenshot(path=str(OUT / f"barre_{width}.png"), clip={"x": 0, "y": 0, "width": width, "height": 60})
            page.close()

    def names(self, page, side):
        return page.locator(f"#{side} .tb-sheet h3 span").all_text_contents()

    def test_sheets_open_by_themselves_and_follow_the_battle(self):
        page = self.open((1920, 1009), "double")
        self.assertEqual((self.names(page, "teamMe"), self.names(page, "teamFoe")), (["Florizarre", "Reshiram"], ["Tyranocif", "Ectoplasma"]))
        self.state.update(playerMons=[{**m, "active": i == 4} for i, m in enumerate(PARTY)], mons=FOES[1:])
        page.wait_for_function("document.querySelector('#teamMe .tb-sheet h3 span').textContent === 'Scarabrute'")
        self.assertEqual(self.names(page, "teamFoe"), ["Ectoplasma"])
        self.state.update(SCENES["repos"])
        page.wait_for_function("document.getElementById('teamFoe').hidden")
        self.assertEqual((page.locator("#teamMe .tb-card").count(), self.names(page, "teamMe")), (6, []))

    def test_hover_click_and_escape(self):
        page = self.open((1920, 1009), "sauvage")
        card = page.locator("#teamMe .tb-hit").nth(3)
        card.hover()
        self.assertEqual(self.names(page, "teamMe"), ["Nidoking"])
        page.mouse.move(960, 500)
        self.assertEqual(self.names(page, "teamMe"), ["Florizarre"])
        card.focus()
        page.keyboard.press("Enter")
        page.wait_for_timeout(1200)
        self.assertEqual((self.names(page, "teamMe"), card.get_attribute("aria-pressed")), (["Nidoking"], "true"))
        self.assertTrue(card.evaluate("e => e === document.activeElement"))
        page.keyboard.press("Escape")
        self.assertEqual(self.names(page, "teamMe"), ["Florizarre"])

    def test_game_area_is_sent_and_released(self):
        page = self.open((1920, 1009), "sauvage")
        self.assertEqual(self.sent[-1], {"collapsed": False, "band": 479})
        box = page.locator("#teamMe").bounding_box()
        self.assertEqual((box["x"], box["width"]), (320, 479))
        page.evaluate("sidebarToggle.click()")
        page.wait_for_timeout(300)
        self.assertEqual(self.sent[-1], {"collapsed": True, "band": 639})
        self.hunt = True
        page.evaluate("shiny4Refresh()")
        page.wait_for_function("shiny4Active")
        page.wait_for_timeout(200)
        self.assertEqual(self.sent[-1]["band"], 0)
        self.hunt = False
        page.evaluate("shiny4Refresh()")
        page.wait_for_function("bandSide > 0")
        self.state["game"] = None
        page.wait_for_function("document.getElementById('teamMe').hidden")
        page.wait_for_timeout(300)
        self.assertEqual(self.sent[-1]["band"], 0)

    def test_capture_and_unseen_pokemon(self):
        page = self.open((1920, 1009), "sauvage")
        self.assertEqual(page.locator("#teamFoe .tb-ball b").all_text_contents(), ["100 %", "43 %", "33 %", "22 %"])
        self.assertEqual(page.locator("#teamMe .tb-ball").count(), 0)
        self.assertIn("Taux de capture", page.locator("#teamFoe .tb-cap").inner_text())
        self.assertTrue(page.evaluate("document.querySelector('#teamFoe .tb-sheet header').nextElementSibling.matches('.tb-cap')"))
        page.screenshot(path=str(OUT / "capture.png"))
        self.state["mons"] = [{**FOES[0], "catch": {"gen": 5, "status": None, "noBall": "none", "balls": [{"item": 4, "pct": 21.7, "qty": 1}]}}]
        page.wait_for_function("document.querySelector('#teamFoe .tb-cap').textContent.includes('Aucune Ball dans le sac')")
        self.assertEqual(page.locator("#teamFoe .tb-ball b").all_text_contents(), ["22 %"])
        self.state.update(SCENES["dresseur"])
        page.wait_for_function("document.querySelectorAll('#teamFoe .tb-card.un').length === 4")
        self.assertEqual(page.locator("#teamFoe .tb-card.ko").count(), 1)

    def test_shiny_sprite_and_halo_on_a_normal_card(self):
        for fond in (None, "clair"):
            page = self.open((1920, 1009), "sauvage", fond=fond)
            self.state["mons"] = [{**FOES[0], "shiny": True, "catch": BALLS}]
            page.wait_for_function("document.querySelector('#teamFoe .tb-sheet.shiny')")
            page.wait_for_timeout(600)
            page.screenshot(path=str(OUT / f"shiny_{fond or 'sombre'}.png"))
            for side, sid in (("teamFoe", 248), ("teamMe", 3)):
                for part in (".tb-card.shiny", ".tb-sheet.shiny"):
                    image = page.locator(f"#{side} {part} .tb-spr").first
                    self.assertTrue(image.get_attribute("src").endswith(f"/data/sprites/shiny/{sid}.png"))
                    self.assertTrue(image.evaluate("e => e.naturalWidth > 0"))
            self.assertEqual(page.locator("#teamMe .tb-card.shiny").count(), 1)
            self.assertTrue(page.locator("#teamMe .tb-card:not(.shiny) .tb-spr").first.get_attribute("src").endswith("/sprites/643.png"))
            golden = "e => getComputedStyle(e).backgroundImage"
            self.assertIn("radial-gradient", page.locator("#teamFoe .tb-card.shiny .tb-im").evaluate(golden))
            plate = "e => { const look = () => [getComputedStyle(e).background, getComputedStyle(e).border].join(), had = look(); e.classList.remove('shiny'); const plain = look(); e.classList.add('shiny'); return had === plain; }"
            for part in ("#teamMe .tb-card.shiny", "#teamFoe .tb-card.shiny", "#teamMe .tb-sheet.shiny", "#teamFoe .tb-sheet.shiny"):
                self.assertTrue(page.locator(part).first.evaluate(plate), part)
            self.assertIn("/data/sprites/shiny/", page.locator("#shinyAlert img").get_attribute("src"))
            self.assertEqual(page.evaluate(CHECK), [])
            page.close()

    def test_languages_and_light_theme(self):
        for lang, weak in (("en", "Weaknesses"), ("es", "Debilidades")):
            page = self.open((1366, 768), "double", lang=lang, fond="clair")
            page.screenshot(path=str(OUT / f"clair_{lang}.png"))
            self.assertIn(weak, page.locator("#teamFoe .tb-sheet").first.text_content())
            self.assertNotIn("Faiblesses", page.locator("#gameViewPlaceholder").text_content())
            self.assertEqual(page.evaluate(CHECK), [])
            page.close()

    def test_types_sections_and_sheet_button(self):
        page = self.open((1920, 1009), "sauvage")
        cards = page.locator("#teamMe .tb-card")
        self.assertEqual(cards.first.locator(".type-badge").all_text_contents(), ["PLANTE", "POISON"])
        self.assertEqual(page.locator("#teamFoe .section-title").all_text_contents(),
                         ["⚠ Faiblesses (subit plus de dégâts)", "🛡 Résistances (subit moins de dégâts)", "⊘ Immunisé (ne subit aucun dégât)"])
        self.assertEqual(page.locator("#teamFoe .weak-section .matchup-label").all_text_contents(), ["×4", "×2"])
        page.evaluate("window.openFiche = id => { window.asked = id; }")
        self.assertEqual(cards.nth(3).locator(".tb-more").inner_text(), "Fiche technique")
        cards.nth(3).locator(".tb-more").click()
        self.assertEqual((page.evaluate("window.asked"), page.locator("#teamMe [aria-pressed=true]").count()), (34, 0))

    def test_second_generation(self):
        page = self.open((1920, 1009), "sauvage", 10 / 9)
        self.state["playerMons"] = [mon(25, "Pikachu", ("Electrik",), 20, 30, active=True, ability=None, nature=None, evs=None, hiddenPower=None, pid=None,
                                        ivs={**dict.fromkeys(KEYS, 15), "atk": 3, "dv": True})]
        page.wait_for_function("document.querySelectorAll('#teamMe .tb-card').length === 1")
        text = page.locator("#teamMe .tb-sheet").inner_text()
        self.assertIn("DV", text)
        self.assertNotRegex(text, r"\bEV\b|Talent|null|undefined|NaN")


if __name__ == "__main__":
    unittest.main()

import json
import unittest
from itertools import cycle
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


def longest_items(lang, count=6):
    data = Path(__file__).resolve().parents[1] / "data"
    names = {n for f in data.glob("fiche/vg_*.json") for n in json.loads(f.read_text("utf-8"))["items"].values()}
    if lang != "fr":
        text = (data / f"i18n_{lang}.js").read_text("utf-8")
        known = json.loads(text[text.index("{"):text.rindex("}") + 1])["exact"]
        return sorted(names, key=lambda n: (len(known[n]), n))[-count:]
    return sorted(names, key=lambda n: (len(n), n))[-count:]


def holding(mons, names):
    return [m and {**m, "item": {"id": 1, "name": n}} for m, n in zip(mons, cycle(names))]


OUTSIDE = """() => [...document.querySelectorAll('.tb-card .tb-it, .tb-sheet .tb-nm')].filter(e => e.offsetWidth).flatMap(e => {
    const r = e.getBoundingClientRect(), box = e.closest('.tb-card, .tb-sheet'), b = box.getBoundingClientRect();
    const near = [...box.querySelectorAll('.type-badge, .tb-n, .tb-lv, .tb-pv, .tb-more, .tb-hp, .tb-k, .tb-im')].filter(o => o.offsetWidth).map(o => o.getBoundingClientRect());
    const over = near.some(o => Math.min(o.right, r.right) - Math.max(o.left, r.left) > .5 && Math.min(o.bottom, r.bottom) - Math.max(o.top, r.top) > .5);
    return r.left < b.left || r.right > b.right || r.top < b.top || r.bottom > b.bottom || over ? [e.ariaLabel + (over ? ' chevauche' : ' sort')] : [];
})"""
LONG_TYPES = (("Spectre", "Tenebres"), ("Electrik", "Spectre"), ("Combat", "Psy"), ("Electrik", "Vol"), ("Insecte", "Electrik"), ("Dragon", "Tenebres"))
POPUP = """() => {
    const p = infoPopover.getBoundingClientRect(), el = document.querySelector('.tb-held[aria-describedby]');
    if (infoPopover.hidden) return el ? 'orpheline' : null;
    const b = el.closest('.tb-band').getBoundingClientRect(), r = el.getBoundingClientRect();
    return { name: infoPopoverTitle.textContent, text: infoPopoverText.textContent, image: !!infoPopoverTitle.querySelector('.tb-ib i'),
             inside: p.left >= b.left && p.right <= b.right && p.top >= 0 && p.bottom <= innerHeight && infoPopover.scrollWidth <= infoPopover.clientWidth,
             apart: p.top >= r.bottom || p.bottom <= r.top, on: el.closest('.tb-card')?.dataset.i ?? 'fiche' };
}"""
CHECK = """ratio => {
    const bad = [], R = e => e.getBoundingClientRect(), ph = R(document.getElementById('gameViewPlaceholder'));
    const a = R(document.getElementById('teamMe')), b = document.getElementById('teamFoe'), right = b.hidden ? ph.right : R(b).left;
    for (const band of document.querySelectorAll('.tb-band:not([hidden])')) {
        const z = R(band);
        for (const e of band.querySelectorAll('.tb-card, .tb-sheet')) { const r = R(e); if (r.width && (r.left < z.left - 1 || r.right > z.right + 1 || r.top < z.top || r.bottom > z.bottom + 1)) bad.push('dehors ' + e.className + ' ' + Math.round(r.bottom - z.bottom)); }
        for (const e of band.querySelectorAll('.tb-n, .tb-r, .type-badge, .tb-types, .tb-it, .tb-nm, .tb-nm b, .tb-more, .section-title, .tb-two b, .tb-st b, .tb-sheet h3 span')) if (e.scrollWidth > e.clientWidth + 1 && e.clientWidth) bad.push('coupe ' + e.textContent);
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

    def hold(self, page, **scene):
        self.state.update(scene)
        count = sum(bool(m.get("item")) for key in ("playerMons", "mons", "foeBench") for m in self.state[key])
        page.wait_for_function("n => document.querySelectorAll('.tb-card .tb-it').length === n", arg=count)
        page.wait_for_function("!heldData.asked || !heldData.busy")
        page.wait_for_timeout(250)
        self.covers.clear()

    def test_the_longest_held_items_fit_everywhere(self):
        for lang in ("fr", "en", "es"):
            names = longest_items(lang)
            for size in SIZES:
                for scene, ratio in (("sauvage", "ds"), ("dresseur", "gba"), ("double", "3ds"), ("double", "gba"), ("repos", "gb")):
                    with self.subTest(lang=lang, size=size, scene=scene, game=ratio):
                        page = self.open(size, scene, RATIOS[ratio], lang=lang)
                        already = any(w.startswith("petit") for w in page.evaluate(CHECK, RATIOS[ratio]))
                        self.hold(page, playerMons=holding(self.state["playerMons"], names), mons=holding(self.state["mons"], names[::-1]),
                                  foeBench=holding(self.state["foeBench"], names))
                        page.screenshot(path=str(OUT / f"objets_{lang}_{scene}_{ratio}_{size[0]}x{size[1]}.png"))
                        self.assertEqual([w for w in page.evaluate(CHECK, RATIOS[ratio]) if not (already and w.startswith("petit"))], [])
                        self.assertEqual(page.evaluate(OUTSIDE), [])
                        self.assertEqual(self.errors, [])
                        page.close()

    def test_the_longest_types_fit_beside_the_item(self):
        for lang in ("fr", "en", "es"):
            for size in SIZES:
                for scene, ratio in (("sauvage", "ds"), ("double", "gba"), ("repos", "gb")):
                    with self.subTest(lang=lang, size=size, scene=scene):
                        page = self.open(size, scene, RATIOS[ratio], lang=lang)
                        long = [{**m, "type1": a, "type2": b} for m, (a, b) in zip(self.state["playerMons"], LONG_TYPES)]
                        self.hold(page, playerMons=holding(long, ["Restes"]), mons=holding(self.state["mons"], ["Casque Brut"]))
                        self.assertEqual([w for w in page.evaluate(CHECK, RATIOS[ratio]) if not w.startswith("petit")], [])
                        self.assertEqual(page.evaluate(OUTSIDE), [])
                        page.close()

    def test_held_item_is_a_picture_explained_and_translated(self):
        for lang, label, name, text in (("fr", "Objet tenu : Restes", "Restes", "restaurer les PV du porteur"), ("en", "Held item: Leftovers", "Leftovers", "HP is gradually restored"),
                                        ("es", "Objeto equipado: Restos", "Restos", "Restaura gradualmente los PS")):
            with self.subTest(lang=lang):
                page = self.open((1920, 1009), "sauvage", lang=lang)
                self.assertEqual(page.locator(".tb-held").count(), 0)
                self.assertFalse(page.evaluate("heldData.asked"))
                self.hold(page, playerMons=holding(PARTY[:2], ["Restes"]) + PARTY[2:], mons=holding(FOES[:1], ["Restes"]))
                for side in ("teamMe", "teamFoe"):
                    card = page.locator(f"#{side} .tb-card").first
                    item = card.locator(".tb-types .tb-it")
                    self.assertEqual(item.inner_text(), "")
                    self.assertTrue(item.locator(".tb-ib i").is_visible())
                    self.assertEqual(item.get_attribute("aria-label"), label)
                    self.assertTrue(card.locator(".tb-hit").get_attribute("aria-label").endswith(", " + label))
                    sheet = page.locator(f"#{side} .tb-sheet .tb-nm")
                    self.assertEqual(sheet.inner_text(), name)
                    for target, on in ((item, "0"), (sheet, "fiche")):
                        target.hover()
                        popup = page.evaluate(POPUP)
                        self.assertIn(text, popup.pop("text"))
                        self.assertEqual(popup, {"name": name, "image": True, "inside": True, "apart": True, "on": on})
                        page.mouse.move(960, 500)
                        self.assertIsNone(page.evaluate(POPUP))
                self.assertNotIn(True, self.covers)
                self.assertEqual(self.errors, [])
                page.close()

    def test_held_item_text_follows_the_generation(self):
        page = self.open((1920, 1009), "sauvage")
        for game, wanted in (("RUBY", "Objet tenu pour monter l'ATQ. SPE. de PIKACHU."), ("POKEMON B2", "son Attaque et son Attaque Spéciale")):
            self.hold(page, game=game, playerMons=holding(PARTY, ["Balle Lumière"]))
            page.wait_for_function("g => bandData.game === g", arg=game)
            page.locator("#teamMe .tb-it").first.hover()
            self.assertIn(wanted, page.evaluate(POPUP)["text"])
            page.mouse.move(960, 500)

    def test_popup_stays_inside_its_band_at_every_size(self):
        longest = "Orbe Frousse"
        for size in SIZES:
            for scene, ratio in (("sauvage", "ds"), ("double", "gba")):
                with self.subTest(size=size, scene=scene):
                    page = self.open(size, scene, RATIOS[ratio])
                    self.hold(page, playerMons=holding(self.state["playerMons"], [longest]), mons=holding(self.state["mons"], [longest]))
                    for item in page.locator(".tb-held").all():
                        if not item.is_visible():
                            continue
                        item.hover()
                        popup = page.evaluate(POPUP)
                        self.assertTrue(popup["inside"] and popup["apart"], popup)
                    page.wait_for_timeout(700)
                    self.assertNotIn(True, self.covers)
                    page.close()

    def test_popup_survives_redraws_and_leaves_with_its_item(self):
        page = self.open((1920, 1009), "sauvage")
        team = holding(PARTY, ["Restes", "Orbe Vie"])
        self.hold(page, playerMons=team)
        page.locator("#teamMe .tb-it").nth(1).hover()
        page.evaluate("window.blinks = 0; new MutationObserver(() => window.blinks++).observe(infoPopover, { attributes: true, attributeFilter: ['hidden'] })")
        for hp in (70, 60, 50):
            self.state["playerMons"] = [team[0], {**team[1], "hpCur": hp}, *team[2:]]
            page.wait_for_function("hp => document.querySelectorAll('#teamMe .tb-pv')[1].textContent.startsWith(hp + ' ')", arg=str(hp))
            page.wait_for_timeout(120)
            self.assertEqual((page.evaluate(POPUP)["name"], page.evaluate("blinks")), ("Orbe Vie", 0))
        self.state["playerMons"] = [team[0], PARTY[1], *team[2:]]
        page.wait_for_function("document.querySelectorAll('#teamMe .tb-it').length === 5")
        self.assertIsNone(page.evaluate(POPUP))
        page.locator("#teamMe .tb-it").first.hover()
        self.assertEqual(page.evaluate(POPUP)["name"], "Restes")
        self.state["playerMons"] = []
        page.wait_for_function("teamMe.hidden")
        self.assertIsNone(page.evaluate(POPUP))
        self.assertEqual(self.errors, [])

    def test_popup_closes_with_escape_and_resize(self):
        page = self.open((1920, 1009), "sauvage")
        self.hold(page, playerMons=holding(PARTY, ["Restes"]))
        items = page.locator("#teamMe .tb-it")
        items.first.hover()
        page.keyboard.press("Escape")
        page.wait_for_timeout(900)
        self.assertIsNone(page.evaluate(POPUP))
        items.nth(1).hover()
        self.assertEqual(page.evaluate(POPUP)["on"], "1")
        items.first.hover()
        self.assertEqual(page.evaluate(POPUP)["on"], "0")
        page.set_viewport_size({"width": 1900, "height": 1009})
        page.wait_for_timeout(200)
        self.assertIsNone(page.evaluate(POPUP))

    def test_popup_opens_with_the_keyboard(self):
        page = self.open((1920, 1009), "sauvage")
        team = holding(PARTY, ["Restes"])
        self.hold(page, playerMons=team)
        page.locator("#teamMe .tb-hit").first.focus()
        page.keyboard.press("Tab")
        self.assertEqual(page.evaluate(POPUP)["on"], "0")
        self.assertEqual(page.evaluate("document.activeElement.getAttribute('aria-describedby')"), "infoPopoverText")
        self.state["playerMons"] = [{**team[0], "hpCur": 99}, *team[1:]]
        page.wait_for_function("document.querySelector('#teamMe .tb-pv').textContent.startsWith('99 ')")
        self.assertEqual(page.evaluate(POPUP)["on"], "0")
        self.assertTrue(page.evaluate("document.activeElement.matches('.tb-it')"))
        page.keyboard.press("Escape")
        self.assertIsNone(page.evaluate(POPUP))
        page.keyboard.press("Enter")
        self.assertEqual(page.evaluate(POPUP)["on"], "0")
        self.assertIsNone(page.evaluate("bandPin"))
        page.keyboard.press("Escape")
        page.keyboard.press("Shift+Tab")
        page.keyboard.press("Tab")
        self.assertEqual(page.evaluate(POPUP)["on"], "0")
        page.keyboard.press("Tab")
        self.assertIsNone(page.evaluate(POPUP))

    def test_popup_opens_with_a_finger(self):
        page = self.open((1920, 1009), "sauvage")
        self.hold(page, playerMons=holding(PARTY, ["Restes"]))
        tap = """([x, y]) => { const el = document.elementFromPoint(x, y), o = { bubbles: true, cancelable: true, pointerType: 'touch', pointerId: 7, isPrimary: true, clientX: x, clientY: y, detail: 1 };
            for (const k of ['pointerover', 'pointerdown', 'pointerup', 'pointerout']) el.dispatchEvent(new PointerEvent(k, o)); el.dispatchEvent(new PointerEvent('click', o)); }"""
        box = page.locator("#teamMe .tb-it").nth(3).bounding_box()
        page.evaluate(tap, [box["x"] + box["width"] / 2, box["y"] + box["height"] / 2])
        page.wait_for_timeout(900)
        self.assertEqual(page.evaluate(POPUP)["on"], "3")
        self.assertEqual(self.names(page, "teamMe"), ["Nidoking"])
        page.evaluate(tap, [960, 600])
        self.assertIsNone(page.evaluate(POPUP))

    def test_popup_leaves_ability_nature_and_dragging_alone(self):
        page = self.open((1920, 1009), "repos")
        self.hold(page, playerMons=[{**m, "key": f"k{i}"} for i, m in enumerate(holding(self.state["playerMons"], ["Restes"]))])
        items = page.locator("#teamMe .tb-it")
        items.first.click()
        self.assertEqual(page.evaluate(POPUP)["on"], "0")
        page.locator("#teamMe .tb-sheet [data-info-kind=ability]").click()
        self.assertEqual(page.evaluate("[infoPopover.hidden, 'held' in infoPopover.dataset, infoPopoverTitle.textContent]"), [False, False, "Talent : Régé-Force"])
        page.locator("#teamMe .tb-sheet [data-info-kind=nature]").click()
        self.assertEqual(page.evaluate("infoPopoverTitle.textContent"), "Nature : Modeste")
        items.nth(1).hover()
        self.assertEqual(page.evaluate(POPUP)["on"], "1")
        box = items.nth(1).bounding_box()
        page.mouse.down()
        page.mouse.move(box["x"] + 5, box["y"] + 130, steps=6)
        self.assertEqual(page.evaluate("[infoPopover.hidden, bandEls.player.classList.contains('dragging')]"), [True, True])
        page.wait_for_timeout(700)
        self.assertTrue(page.evaluate("infoPopover.hidden"))
        page.keyboard.press("Escape")
        page.mouse.up()
        self.assertEqual(self.errors, [])

    def test_held_item_follows_the_game_and_stays_clickable(self):
        page = self.open((1920, 1009), "sauvage")
        self.hold(page, playerMons=PARTY[:3] + holding(PARTY[3:4], ["Baie Oran"]) + PARTY[4:])
        page.locator("#teamMe .tb-card .tb-it").click()
        self.assertEqual(self.names(page, "teamMe"), ["Nidoking"])
        self.hold(page, playerMons=PARTY)
        self.assertEqual(page.locator(".tb-held").count(), 0)
        self.assertEqual(self.errors, [])

    def test_held_item_picture_fallback_and_hostile_name(self):
        hostile = '"><img src=x onerror="window.hacked=1">'
        drawn = "e => getComputedStyle(e, '::before').content !== 'none' && e.getBoundingClientRect().width > 8"
        for lost in ((), ("held_items.png",), ("held_items.png", "held_items.json")):
            with self.subTest(lost=lost):
                page = self.open((1920, 1009), "sauvage")
                for name in lost:
                    page.route(f"**/{name}", lambda route: route.abort())
                self.hold(page, playerMons=holding(PARTY[:4], ["Hyper Ball", "Restes", hostile, "constructor"]) + PARTY[4:])
                items = page.locator("#teamMe .tb-card .tb-it")
                self.assertEqual([items.nth(i).locator("i").count() for i in range(4)], [0, 0, 0, 0] if lost else [1, 1, 0, 0])
                self.assertEqual([items.nth(i).locator(".tb-ib").evaluate(drawn) for i in range(4)], [True] * 4 if lost else [False, False, True, True])
                for i, name in ((1, "Restes"), (2, hostile), (3, "constructor")):
                    items.nth(i).hover()
                    popup = page.evaluate(POPUP)
                    self.assertEqual((popup["name"], popup["inside"]), (name, True))
                    self.assertEqual(popup["text"] == "(description non trouvée)", i > 1 or len(lost) == 2)
                self.assertIsNone(page.evaluate("window.hacked || null"))
                self.assertEqual(page.evaluate(OUTSIDE), [])
                self.assertEqual(self.errors, [])
                page.close()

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
                    self.assertTrue(image.get_attribute("src").endswith(f"/data/hd/shiny/{sid}.png"))
                    self.assertTrue(image.evaluate("e => e.naturalWidth > 0"))
            self.assertEqual(page.locator("#teamMe .tb-card.shiny").count(), 1)
            self.assertTrue(page.locator("#teamMe .tb-card:not(.shiny) .tb-spr").first.get_attribute("src").endswith("/hd/643.png"))
            golden = "e => getComputedStyle(e).backgroundImage"
            self.assertIn("radial-gradient", page.locator("#teamFoe .tb-card.shiny .tb-im").evaluate(golden))
            plate = "e => { const look = () => [getComputedStyle(e).background, getComputedStyle(e).border].join(), had = look(); e.classList.remove('shiny'); const plain = look(); e.classList.add('shiny'); return had === plain; }"
            for part in ("#teamMe .tb-card.shiny", "#teamFoe .tb-card.shiny", "#teamMe .tb-sheet.shiny", "#teamFoe .tb-sheet.shiny"):
                self.assertTrue(page.locator(part).first.evaluate(plate), part)
            self.assertIn("/data/hd/shiny/", page.locator("#shinyAlert img").get_attribute("src"))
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

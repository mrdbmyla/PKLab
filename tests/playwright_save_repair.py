from pathlib import Path
import unittest

from playwright.sync_api import expect, sync_playwright
from playwright_library import ORIGIN, respond

OUT = Path(__file__).resolve().parents[1] / "_3dstest" / "ui_fix"
SAVE = "C:/s/test.sav"
REPORT = {
    "gen": 5, "family": "B2W2", "state": "reparable", "sha256": "abc",
    "structure": [
        {"id": "g5_5", "level": "error",
         "text": "Bloc boîte 5 : somme de contrôle abîmée, données intactes (confirmées par la table)."},
        {"id": "g5_3", "level": "error", "text": "Bloc boîte 3 abîmé ; sa copie de secours est saine."},
        {"id": "g5_4", "level": "error", "text": "Bloc boîte 4 abîmé, sans copie de secours saine."},
    ],
    "mons": [
        {"where": ["party", 0], "species": 25, "name": "", "issues": [
            {"level": "warning", "text": "Niveau 12 mais expérience du niveau 15."}]},
        {"where": ["box", 1, 3], "species": 0, "name": "", "issues": [
            {"level": "error", "text": "Marqué « Mauvais Œuf » par le jeu : ses données ont été altérées."}]},
    ],
    "fixes": [
        {"id": "g5_checksum_5", "label": "Bloc boîte 5 : réécrire sa somme de contrôle", "default": True, "risk": "sûr"},
        {"id": "g5_restore_3", "label": "Bloc boîte 3 : reprendre la copie de secours (la progression enregistrée depuis "
                                        "sera perdue)", "default": True, "risk": "sûr"},
        {"id": "g5_recalc_4", "label": "Bloc boîte 4 : recalculer la somme de contrôle (données acceptées telles quelles)",
         "default": False, "risk": "attention"},
        {"id": "mon:party.0:level", "label": "Recalculer niveau et stats depuis l'expérience", "default": False, "risk": "sûr",
         "where": ["party", 0]},
        {"id": "mon:party.0:item", "label": "Retirer l'objet tenu inconnu", "default": True, "risk": "sûr",
         "where": ["party", 0]},
        {"id": "mon:box.1.3:remove", "label": "Retirer ce Pokémon (il reste dans la copie faite avant réparation)",
         "default": True, "risk": "destructif", "where": ["box", 1, 3]},
        {"id": "ctr_recalc", "label": "Recalculer les sommes de contrôle (données acceptées telles quelles)",
         "default": True, "risk": "attention"},
    ],
}
FIXED = {"gen": 5, "family": "B2W2", "state": "ok", "sha256": "def", "mons": [], "fixes": [],
         "structure": [{"id": "g5_ok", "level": "info", "text": "Les 74 blocs de la sauvegarde sont valides."}]}
BACKUP = "test.sav.avant_reparation-20261221-120000"
SAVE2 = "C:/s/autre.sav"
MISMATCH = "La sauvegarde ne correspond pas au jeu de la ROM associée : rien n'est modifié."
MON = {"species": 25, "nickname": "PIKA", "level": 12, "item": 0, "moves": [84, 0, 0, 0], "ivs": [1, 2, 3, 4, 5, 6],
       "evs": [0] * 6, "nature": 3, "friendship": 70, "shiny": False, "egg": False, "exp": 1000, "warnings": []}


def loaded(read_only):
    return {"ok": True, "gen": 5, "game": "W2", "family": "B2W2", "problems": [MISMATCH] if read_only else [],
            "readOnly": MISMATCH if read_only else None,
            "bag": [{"key": "items", "label": "Objets", "code": 0, "size": 310, "items": [[1, 1]], "allowed": [1]}],
            "dex": {"seen": [25], "caught": [25], "max": 649}, "ext": "pk5", "baseStats": {}, "tradeEvolutions": {},
            "tradeRom": False, "shinyForced": False,
            "trainer": {"name": "Ash", "tid": 1, "sid": 0, "money": 500, "playtime": "1 h 00 min 00 s"},
            "party": [MON] + [None] * 5, "boxes": [[None] * 30], "boxNames": ["Boîte 1"],
            "backup": {"exists": True}}


class SaveRepairDialog(unittest.TestCase):
    def open_page(self, lang):
        self.posts = []
        browser = self.pw.chromium.launch(headless=True)
        self.addCleanup(browser.close)
        page = browser.new_page(viewport={"width": 1920, "height": 1009}, service_workers="block", offline=True)
        page.context.route("**/*", self.respond)
        page.add_init_script("""{
            for (const [k,v] of Object.entries({welcomed:1,langChosen:1,lang:'%s',seenVersion:'1.0.7'}))
                localStorage.setItem('pklab.'+k,v);
            window.pad = {mapping:'standard', connected:true, buttons:Array.from({length:17},()=>({pressed:false})), axes:[0,0,0,0]};
            Object.defineProperty(navigator, 'getGamepads', {value:()=>[window.pad]});
            document.hasFocus = () => true;
        }""" % lang)
        page.goto(ORIGIN + "/pklab.html")
        expect(page.locator("#libraryScreen")).to_be_visible()
        expect(page.locator("#majGate")).to_be_hidden(timeout=15000)
        page.evaluate("window.dispatchEvent(new Event('gamepadconnected'))")
        page.evaluate("setLibTab('tools'); document.getElementById('saveToggle').click()")
        expect(page.locator(f'#saveFile option[value="{SAVE}"]')).to_be_attached()
        page.select_option("#saveFile", SAVE)
        expect(page.locator("#seDiagnose")).to_be_visible()
        return page

    def respond(self, route):
        path = route.request.url.split("127.0.0.1:8732", 1)[-1].split("?")[0]
        body = route.request.post_data_json if route.request.method == "POST" else None
        if path == "/api/saves":
            return route.fulfill(json={"saves": getattr(self, "saves", None) or [
                {"path": SAVE, "name": "test.sav", "game": "W2"}, {"path": SAVE2, "name": "autre.sav", "game": "W2"}]})
        if path == "/api/save-load":
            if getattr(self, "loads", None):
                return route.fulfill(json=self.loads[body["path"]])
            return route.fulfill(json={"ok": False, "error": "Sauvegarde illisible"})
        if path == "/api/save-write":
            self.posts.append(("write", body))
            return route.fulfill(json={"ok": False, "error": "refus"})
        if path == "/api/save-diagnose":
            self.posts.append(("diagnose", body))
            answer = getattr(self, "reports", {}).get(body["path"])
            if answer == "attente":
                self.held.append(route)
                return
            if answer == "coupure":
                return route.fulfill(status=500, body="panne")
            if answer:
                return route.fulfill(json=answer)
            return route.fulfill(json={"ok": True, "game": "W2", "sha256": "abc", "report": REPORT})
        if path == "/api/save-size":
            self.posts.append(("size", body))
            return route.fulfill(json=self.size)
        if path == "/api/save-convert":
            self.posts.append(("convert", body))
            if self.converted["ok"]:
                self.saves = self.saves + [{"path": self.converted["path"], "name": self.converted["name"], "game": None}]
            return route.fulfill(json=self.converted)
        if path == "/api/save-restore":
            self.posts.append(("original", body))
            return route.fulfill(json=self.original)
        if path == "/api/save-copies":
            self.posts.append(("copies", body))
            return route.fulfill(json=self.copies)
        if path == "/api/save-copy-restore":
            self.posts.append(("restore", body))
            if self.restored == "attente":
                self.held.append(route)
                return
            return route.fulfill(json=self.restored)
        if path == "/api/save-repair":
            self.posts.append(("repair", body))
            return route.fulfill(json={"ok": True, "changed": True, "backup": BACKUP, "sha256": "def", "report": FIXED})
        return respond(route)

    def setUp(self):
        self.pw = sync_playwright().start()
        self.addCleanup(self.pw.stop)

    def checked(self, page):
        return page.evaluate("[...document.querySelectorAll('#srFixList input')].map(c => [c.value, c.checked])")

    def test_french_dialog_fixes_and_repair(self):
        page = self.open_page("fr")
        expect(page.locator("#seHint")).to_contain_text("Diagnostiquer")
        page.click("#seDiagnose")
        dialog = page.locator('#seRepairModal [role="dialog"][aria-modal="true"]')
        expect(dialog).to_be_visible()
        expect(page.locator("#srState")).to_have_text("Problèmes détectés : des corrections sont possibles.")
        self.assertEqual(self.checked(page), [["g5_checksum_5", True], ["g5_restore_3", False], ["g5_recalc_4", False],
                                              ["mon:party.0:level", False], ["mon:party.0:item", False],
                                              ["mon:box.1.3:remove", False],
                                              ["ctr_recalc", False]])
        self.assertEqual(page.locator("#srFixList label").count(), 7)
        expect(page.locator("#srMixed")).to_be_hidden()
        expect(page.locator("#srFix0")).to_be_focused()
        page.screenshot(path=str(OUT / "repair_fr.png"))

        page.focus("#srRepair")
        page.keyboard.press("Tab")
        expect(page.locator("#srClose")).to_be_focused()
        page.keyboard.press("Shift+Tab")
        expect(page.locator("#srRepair")).to_be_focused()
        page.keyboard.press("Escape")
        expect(page.locator("#seRepairModal")).to_be_hidden()
        expect(page.locator("#seDiagnose")).to_be_focused()

        page.click("#seDiagnose")
        expect(page.locator("#srFix0")).to_be_focused()
        page.evaluate("pad.buttons[15].pressed = true")
        page.wait_for_timeout(150)
        page.evaluate("pad.buttons[15].pressed = false")
        page.wait_for_timeout(100)
        self.assertTrue(page.evaluate("document.querySelector('#seRepairModal').contains(document.activeElement)"))
        self.assertFalse(page.evaluate("document.activeElement.id === 'srFix0'"))

        page.check("#srFix3")
        expect(page.locator("#srMixed")).to_be_visible()
        expect(page.locator("#srRepair")).to_be_disabled()
        page.uncheck("#srFix3")
        expect(page.locator("#srMixed")).to_be_hidden()
        expect(page.locator("#srRepair")).to_be_enabled()
        page.click("#srRepair")
        expect(page.locator("#srResult")).to_contain_text(BACKUP)
        expect(page.locator("#srState")).to_have_text("Aucun problème détecté.")
        expect(page.locator("#srFixes")).to_be_hidden()
        expect(page.locator("#srRepair")).to_be_disabled()
        repair = [b for kind, b in self.posts if kind == "repair"]
        self.assertEqual(repair, [{"path": SAVE, "sha256": "abc", "fixes": ["g5_checksum_5"]}])
        self.assertEqual([b for kind, b in self.posts if kind == "diagnose"], [{"path": SAVE}, {"path": SAVE}])
        page.screenshot(path=str(OUT / "repair_fr_result.png"))

    def assert_locked(self, page, selector, locked=True):
        for i in range(page.locator(selector).count()):
            el = page.locator(selector).nth(i)
            if locked:
                expect(el).to_be_disabled()
                expect(el).to_have_attribute("aria-disabled", "true")
            else:
                expect(el).to_be_enabled()
                expect(el).not_to_have_attribute("aria-disabled", "true")

    def test_read_only_save_disables_every_write_control(self):
        self.loads = {SAVE: loaded(True), SAVE2: loaded(False)}
        page = self.open_page("fr")
        expect(page.locator("#seTabs")).to_be_visible()
        expect(page.locator("#seHint")).to_contain_text("ne correspond pas")
        page.locator('#seParty .se-slot[data-where="party:0"]').click()
        expect(page.locator("#seSp")).to_be_visible()
        for sel in ("#seMoney", "#seSave", "#seCancel", "#seSp", "#seIt", "#seLv", "#seNat", "#seNickname", "#seShiny",
                    "#seFr", "#seMon .seMv", "#seMon .seIv", "#seMon .seEv", "#seIvMax", "#seEvMax", "#seImport",
                    "#seRemove"):
            self.assert_locked(page, sel)
        self.assert_locked(page, "#seExport", locked=False)
        self.assert_locked(page, "#seDiagnose", locked=False)
        self.assert_locked(page, "#seRestore", locked=False)
        page.focus("#saveFile")
        for _ in range(25):
            page.keyboard.press("Tab")
            self.assertFalse(page.evaluate("document.activeElement.disabled || "
                                           "document.activeElement.getAttribute('aria-disabled') === 'true'"))
        page.locator('#seParty .se-slot[data-where="party:0"]').click()
        page.evaluate("document.getElementById('seExport').focus()")
        for b in (13, 12, 13, 13):
            page.evaluate(f"pad.buttons[{b}].pressed = true")
            page.wait_for_timeout(150)
            page.evaluate(f"pad.buttons[{b}].pressed = false")
            page.wait_for_timeout(100)
            self.assertFalse(page.evaluate("document.activeElement.disabled === true"))
        page.screenshot(path=str(OUT / "editor_read_only.png"))
        page.click('#seTabs [data-tab="bag"]')
        self.assert_locked(page, "#seBagAdd")
        self.assert_locked(page, "#seBagList input")
        self.assert_locked(page, "#seBagList button")
        page.click('#seTabs [data-tab="dex"]')
        self.assert_locked(page, "#seDexSeeAll")
        self.assert_locked(page, "#seDexClear")
        count = page.locator("#seDexCount").inner_text()
        page.locator('#seDexGrid .se-dx[data-n="1"]').click()
        expect(page.locator("#seDexCount")).to_have_text(count)
        expect(page.locator("#seSave")).to_be_disabled()
        self.assertFalse([b for kind, b in self.posts if kind == "write"])

        page.select_option("#saveFile", SAVE2)
        expect(page.locator("#seHint")).not_to_contain_text("ne correspond pas")
        page.click('#seTabs [data-tab="mon"]')
        self.assert_locked(page, "#seMoney", locked=False)
        page.locator('#seParty .se-slot[data-where="party:0"]').click()
        self.assert_locked(page, "#seSp", locked=False)
        self.assert_locked(page, "#seRemove", locked=False)
        page.fill("#seMoney", "900")
        expect(page.locator("#seSave")).to_be_enabled()
        self.assert_locked(page, "#seSave", locked=False)

    def open_tool(self, page):
        page.locator("#toolModal .tm-close").click()
        expect(page.locator("#toolModal")).to_be_hidden()
        page.click("#repairToggle")
        expect(page.locator("#toolModal #repairPanel")).to_be_visible()
        expect(page.locator(f'#repairFile option[value="{SAVE2}"]')).to_be_attached()

    def test_repair_tool_from_tools_section(self):
        page = self.open_page("fr")
        self.open_tool(page)
        expect(page.locator("#toolModal .tm-title")).to_have_text("Réparateur de sauvegarde")
        page.select_option("#repairFile", "")
        expect(page.locator("#repairGo")).to_be_disabled()
        page.select_option("#repairFile", SAVE2)
        page.screenshot(path=str(OUT / "repair_tool_panel.png"))
        page.click("#repairGo")
        expect(page.locator("#srState")).to_have_text("Problèmes détectés : des corrections sont possibles.")
        expect(page.locator("#srMons")).to_contain_text("Pikachu")
        page.click("#srRepair")
        expect(page.locator("#srResult")).to_contain_text(BACKUP)
        self.assertEqual([b["path"] for kind, b in self.posts], [SAVE2, SAVE2])
        self.assertEqual(page.input_value("#saveFile"), SAVE)
        page.keyboard.press("Escape")
        expect(page.locator("#seRepairModal")).to_be_hidden()
        expect(page.locator("#repairGo")).to_be_focused()
        expect(page.locator("#repairPanel")).to_be_visible()
        page.keyboard.press("Escape")
        expect(page.locator("#toolModal")).to_be_hidden()
        for width, height in ((1920, 1009), (1280, 720), (1000, 720)):
            page.set_viewport_size({"width": width, "height": height})
            page.wait_for_timeout(200)
            page.locator("#repairToggle").scroll_into_view_if_needed()
            page.screenshot(path=str(OUT / f"repair_tool_{width}.png"))
            boxes = [page.locator(s).bounding_box() for s in ("#saveToggle", "#repairToggle", "#sideRoms")]
            for above, below in zip(boxes, boxes[1:]):
                self.assertLessEqual(above["y"] + above["height"], below["y"] + 1)

    def test_repair_tool_refuses_save_with_unsaved_edits(self):
        self.loads = {SAVE: loaded(False), SAVE2: loaded(False)}
        page = self.open_page("fr")
        expect(page.locator("#seTabs")).to_be_visible()
        page.fill("#seMoney", "900")
        self.open_tool(page)
        page.select_option("#repairFile", SAVE)
        page.click("#repairGo")
        expect(page.locator("#repairHint")).to_contain_text("Enregistre ou annule")
        expect(page.locator("#seRepairModal")).to_be_hidden()
        self.assertEqual(self.posts, [])
        page.select_option("#repairFile", SAVE2)
        expect(page.locator("#repairHint")).to_have_text("")
        page.click("#repairGo")
        expect(page.locator("#seRepairModal")).to_be_visible()

    def test_repair_tool_is_translated(self):
        for lang, title, button in (("en", "Save repairer", "Diagnose"), ("es", "Reparador de partidas", "Diagnosticar")):
            with self.subTest(lang=lang):
                page = self.open_page(lang)
                self.open_tool(page)
                expect(page.locator("#toolModal .tm-title")).to_have_text(title)
                expect(page.locator("#repairGo")).to_have_text(button)
                self.assertNotIn("sauvegarde", page.locator("#repairPanel").inner_text().lower())

    def batch(self):
        def answer(state, issues=0):
            return {"ok": True, "game": "W2", "sha256": "abc", "report": {
                "gen": 5, "family": "B2W2", "state": state, "sha256": "abc", "mons": [], "fixes": [],
                "structure": [{"id": f"x{i}", "level": "error", "text": "Bloc boîte 4 abîmé, sans copie de secours saine."}
                              for i in range(issues)] + [{"id": "i", "level": "info", "text": "Copie principale valide."}]}}
        self.held = []
        names = ("saine", "abimee", "vide", "panne", "perdue", "refus")
        self.saves = [{"path": f"C:/s/{n}.sav", "name": f"{n}.sav", "game": "POKEMON W2"} for n in names]
        self.saves += [{"path": SAVE, "name": "test.sav", "game": "W2"}, {"path": SAVE2, "name": "autre.sav", "game": None}]
        self.reports = {"C:/s/saine.sav": answer("ok"), "C:/s/abimee.sav": answer("reparable", 2),
                        "C:/s/vide.sav": answer("vierge"), "C:/s/panne.sav": "coupure",
                        "C:/s/perdue.sav": answer("irrecuperable", 3),
                        "C:/s/refus.sav": {"ok": False, "error": "Sauvegarde introuvable"},
                        SAVE: answer("secours"), SAVE2: answer("ok")}

    def rows(self, page):
        return page.evaluate("[...document.querySelectorAll('#repairOutList .rp-row')].map(r => r.dataset.path.slice(5, -4))")

    def test_check_all_lists_problems_first_and_opens_a_diagnosis(self):
        self.batch()
        page = self.open_page("fr")
        self.open_tool(page)
        page.click("#repairAll")
        expect(page.locator("#repairOutStatus")).to_have_text("8 sauvegardes vérifiées, 5 à regarder.")
        self.assertEqual(self.rows(page), ["perdue", "abimee", "panne", "refus", "test", "autre", "saine", "vide"])
        self.assertEqual([b for kind, b in self.posts], [{"path": s["path"]} for s in self.saves])
        row = page.locator('.rp-row[data-path="C:/s/abimee.sav"]')
        for text in ("abimee.sav", "Blanche 2", "Des corrections sont possibles", "2 problèmes"):
            expect(row).to_contain_text(text)
        expect(page.locator('.rp-row[data-path="C:/s/panne.sav"]')).to_contain_text("Lecture impossible")
        expect(page.locator("#repairAll")).to_have_text("Tout vérifier")
        expect(page.locator("#repairAll")).to_be_focused()
        page.screenshot(path=str(OUT / "repair_all.png"))
        page.locator('.rp-row[data-path="C:/s/perdue.sav"]').focus()
        page.keyboard.press("Enter")
        expect(page.locator("#seRepairModal")).to_be_visible()
        expect(page.locator("#srState")).to_have_text("Problèmes détectés, sans correction automatique possible.")
        page.keyboard.press("Escape")
        expect(page.locator("#seRepairModal")).to_be_hidden()
        expect(page.locator('.rp-row[data-path="C:/s/perdue.sav"]')).to_be_focused()
        expect(page.locator("#toolModal")).to_be_visible()

    def test_check_all_row_follows_a_repair(self):
        self.batch()
        self.reports = {SAVE: self.reports[SAVE]}
        self.saves = self.saves[-2:]
        page = self.open_page("fr")
        self.open_tool(page)
        page.click("#repairAll")
        row = page.locator(f'.rp-row[data-path="{SAVE2}"]')
        expect(row).to_contain_text("Des corrections sont possibles")
        row.click()
        page.click("#srRepair")
        expect(page.locator("#srResult")).to_contain_text(BACKUP)
        page.keyboard.press("Escape")
        expect(row).to_contain_text("Aucun problème")
        expect(row).to_be_focused()

    def test_check_all_can_be_stopped_and_stops_when_closed(self):
        self.batch()
        self.reports["C:/s/vide.sav"] = "attente"
        page = self.open_page("fr")
        self.open_tool(page)
        page.click("#repairAll")
        expect(page.locator("#repairOutStatus")).to_have_text("Vérification 3 sur 8...")
        expect(page.locator("#repairAll")).to_have_text("Arrêter")
        expect(page.locator("#repairGo")).to_be_visible()
        page.select_option("#repairFile", SAVE2)
        self.assertEqual(self.rows(page), ["abimee", "saine"])
        page.click("#repairAll")
        expect(page.locator("#repairOutStatus")).to_have_text("Vérification arrêtée : 2 sur 8.")
        expect(page.locator("#repairAll")).to_be_focused()
        page.wait_for_timeout(200)
        self.assertEqual(len(self.posts), 3)
        page.click("#repairAll")
        expect(page.locator("#repairOutStatus")).to_have_text("Vérification 3 sur 8...")
        page.keyboard.press("Escape")
        expect(page.locator("#toolModal")).to_be_hidden()
        page.wait_for_timeout(200)
        self.assertEqual(len(self.posts), 6)
        page.click("#repairToggle")
        expect(page.locator("#repairOut")).to_be_hidden()
        expect(page.locator("#repairAll")).to_have_text("Tout vérifier")

    def press(self, page, button):
        page.evaluate(f"pad.buttons[{button}].pressed = true")
        page.wait_for_timeout(150)
        page.evaluate(f"pad.buttons[{button}].pressed = false")
        page.wait_for_timeout(100)

    def test_check_all_with_the_gamepad(self):
        self.batch()
        page = self.open_page("fr")
        self.open_tool(page)
        page.focus("#repairAll")
        self.press(page, 0)
        expect(page.locator("#repairOutStatus")).to_contain_text("8 sauvegardes vérifiées")
        self.press(page, 13)
        self.assertTrue(page.evaluate("document.activeElement.matches('.rp-row')"))
        self.press(page, 0)
        expect(page.locator("#seRepairModal")).to_be_visible()
        self.press(page, 1)
        expect(page.locator("#seRepairModal")).to_be_hidden()
        self.assertTrue(page.evaluate("document.activeElement.matches('.rp-row')"))

    def assert_no_french(self, page, selector, words):
        text = page.locator(selector).inner_text().lower()
        for word in words:
            self.assertFalse(word in text, f"{word!r} non traduit : {text}")

    def test_check_all_is_translated(self):
        for lang, status, state in (("en", "8 saves checked, 5 to look at.", "No problem"),
                                    ("es", "8 partidas comprobadas, 5 por revisar.", "Sin problemas")):
            with self.subTest(lang=lang):
                self.batch()
                page = self.open_page(lang)
                self.open_tool(page)
                page.click("#repairAll")
                expect(page.locator("#repairOutStatus")).to_have_text(status)
                expect(page.locator('.rp-row[data-path="C:/s/saine.sav"]')).to_contain_text(state)
                self.assert_no_french(page, "#repairPanel", ("sauvegarde", "vérifi", "problème", "lecture", "jamais", "copie ", "ancienne"))

    def with_copies(self):
        def row(name, kind, date, **kw):
            return {"name": name, "kind": kind, "size": 524288, "date": date, "state": "ok", "problems": 0,
                    "identical": False, "refusal": None, "warnings": [], "sha256": "s-" + kind,
                    "player": {"name": "Ash", "tid": 1, "sid": 0, "playtime": [12, 5]}, **kw}
        day = 86400000
        self.held = []
        self.copies = {"ok": True, "sha256": "cur", "player": {"name": "Ash", "tid": 1, "sid": 0, "playtime": [20, 0]}, "copies": [
            row("test.sav.avant_retour-20261220-120000", "retour", 1782000000000 + 2 * day, identical=True,
                refusal="Cette copie est identique à la sauvegarde actuelle."),
            row("test.sav.avant_reparation-20261219-120000", "reparation", 1782000000000 + day, state="reparable", problems=2,
                warnings=["Des Pokémon de cette copie ont des problèmes à corriger.",
                          "Le dresseur n'est pas le même que dans la sauvegarde actuelle."]),
            row("test.sav.bak", "origine", 1782000000000),
            row("test.sav.avant_restauration", "restauration", 1781000000000, state="irrecuperable", problems=1,
                refusal="Cette copie est abîmée.", player=None)]}
        self.restored = {"ok": True, "backup": "test.sav.avant_retour-20261221-120000", "sha256": "new"}

    def open_copies(self, page):
        self.open_tool(page)
        page.select_option("#repairFile", SAVE)
        page.click("#repairCopies")
        expect(page.locator("#repairOutList .rp-row")).to_have_count(4)

    def restores(self):
        return [b for kind, b in self.posts if kind == "restore"]

    def test_copies_are_listed_and_restored_after_confirmation(self):
        self.with_copies()
        page = self.open_page("fr")
        self.open_copies(page)
        expect(page.locator("#repairOutStatus")).to_have_text("4 anciennes copies de test.sav.")
        rows = page.locator("#repairOutList .rp-row")
        for text in ("Identique à la sauvegarde actuelle", "test.sav.avant_retour-20261220-120000", "Ash", "12 h 05", "512"):
            expect(rows.nth(0)).to_contain_text(text)
        expect(rows.nth(3)).to_contain_text("Cette copie est abîmée.")
        self.assertEqual([rows.nth(i).locator("button").count() for i in range(4)], [0, 1, 1, 0])
        page.screenshot(path=str(OUT / "repair_copies.png"))
        button = rows.nth(1).locator("button")
        button.focus()
        page.keyboard.press("Enter")
        dialog = page.locator("#seAskModal")
        expect(dialog).to_be_visible()
        for text in ("sera perdu", "Des Pokémon de cette copie ont des problèmes", "Le dresseur n'est pas le même", "Ferme le jeu avant"):
            expect(dialog).to_contain_text(text)
        expect(page.locator("#seAskModal .sa-no")).to_be_focused()
        expect(page.locator("#seAskModal .sa-no")).to_have_text("Annuler")
        page.screenshot(path=str(OUT / "repair_copies_confirm.png"))
        for _ in range(4):
            page.keyboard.press("Tab")
            self.assertTrue(page.evaluate("document.getElementById('seAskModal').contains(document.activeElement)"))
        page.keyboard.press("Escape")
        expect(dialog).to_be_hidden()
        expect(page.locator("#toolModal")).to_be_visible()
        expect(button).to_be_focused()
        self.assertEqual(self.restores(), [])
        page.keyboard.press("Enter")
        page.click("#saOk")
        expect(page.locator("#repairOutStatus")).to_contain_text("test.sav.avant_retour-20261221-120000")
        expect(page.locator("#repairOutStatus")).to_contain_text("Retour effectué")
        expect(page.locator("#repairCopies")).to_be_focused()
        self.assertEqual(self.restores(), [{"path": SAVE, "name": "test.sav.avant_reparation-20261219-120000",
                                            "sha256": "cur", "copySha256": "s-reparation"}])
        self.assertEqual([k for k, _ in self.posts].count("copies"), 2)

    def test_copies_refusals_are_readable(self):
        self.with_copies()
        page = self.open_page("fr")
        self.open_copies(page)
        for error, shown in (("coop_trade_pending", "Un échange en ligne est en attente avec cette sauvegarde"),
                             ("Quitte la partie avant de modifier cette sauvegarde.", "Quitte la partie")):
            self.restored = {"ok": False, "error": error}
            page.locator("#repairOutList button").first.click()
            page.click("#saOk")
            expect(page.locator("#repairOutStatus")).to_contain_text(shown)
            expect(page.locator("#repairOutStatus")).to_have_class("error")
            expect(page.locator("#repairOutList .rp-row")).to_have_count(4)
            expect(page.locator("#repairOutList button").first).to_be_focused()
        self.copies = {"ok": True, "sha256": "cur", "player": None, "copies": []}
        page.click("#repairCopies")
        expect(page.locator("#repairOutStatus")).to_contain_text("Aucune ancienne copie")
        page.select_option("#repairFile", SAVE2)
        expect(page.locator("#repairOut")).to_be_hidden()
        page.select_option("#repairFile", "")
        expect(page.locator("#repairCopies")).to_be_disabled()

    def test_copies_lock_the_panel_while_writing(self):
        self.with_copies()
        self.restored = "attente"
        page = self.open_page("fr")
        self.open_copies(page)
        page.locator("#repairOutList button").first.click()
        page.click("#saOk")
        expect(page.locator("#repairCopies")).to_be_disabled()
        for sel in ("#repairGo", "#repairAll", "#repairFile", "#repairPick"):
            expect(page.locator(sel)).to_be_disabled()
        self.assertEqual(page.locator("#repairOutList button:not(:disabled)").count(), 0)
        page.keyboard.press("Escape")
        expect(page.locator("#toolModal")).to_be_hidden()
        self.held.pop().fulfill(json={"ok": True, "backup": "b", "sha256": "new"})
        page.wait_for_timeout(200)
        page.click("#repairToggle")
        expect(page.locator("#repairOut")).to_be_hidden()
        expect(page.locator("#repairCopies")).to_be_enabled()

    def test_copies_refuse_unsaved_editor_changes(self):
        self.with_copies()
        self.loads = {SAVE: loaded(False)}
        page = self.open_page("fr")
        page.evaluate("path => seOpen(path)", SAVE)
        expect(page.locator("#saveBody")).to_be_visible()
        page.evaluate("seIsDirty = () => true")
        self.open_copies(page)
        page.locator("#repairOutList button").first.click()
        expect(page.locator("#repairOutStatus")).to_contain_text("Enregistre ou annule les changements")
        expect(page.locator("#seAskModal")).to_have_count(0)
        self.assertEqual(self.restores(), [])

    def test_copies_with_the_gamepad(self):
        self.with_copies()
        page = self.open_page("fr")
        self.open_copies(page)
        page.locator("#repairOutList button").first.focus()
        self.press(page, 0)
        expect(page.locator("#seAskModal")).to_be_visible()
        self.press(page, 1)
        expect(page.locator("#seAskModal")).to_be_hidden()
        expect(page.locator("#toolModal")).to_be_visible()
        expect(page.locator("#repairOutList button").first).to_be_focused()
        self.assertEqual(self.restores(), [])

    def test_copies_are_translated(self):
        for lang, status, button in (("en", "4 older copies of test.sav.", "Go back to this copy"),
                                     ("es", "4 copias anteriores de test.sav.", "Volver a esta copia")):
            with self.subTest(lang=lang):
                self.with_copies()
                page = self.open_page(lang)
                self.open_copies(page)
                expect(page.locator("#repairOutStatus")).to_have_text(status)
                expect(page.locator("#repairOutList button").first).to_have_text(button)
                words = ("sauvegarde", "cette", "avant une", "identique", "abîm", "dresseur", "jeu", "perdu", "gardée")
                self.assert_no_french(page, "#repairPanel", words)
                page.locator("#repairOutList button").first.click()
                self.assert_no_french(page, "#seAskModal", words)
                page.click("#saOk")
                expect(page.locator("#repairOutStatus")).to_contain_text("20261221")
                self.assert_no_french(page, "#repairOutStatus", words)

    def test_restore_original_says_what_happened(self):
        data = loaded(False)
        data["backup"] = {"exists": True, "date": 1782000000000}
        self.loads = {SAVE: data}
        page = self.open_page("fr")
        kept = "test.sav.avant_restauration-20261221-120000"
        for answer, shown in (({"ok": True, "changed": True, "kept": kept}, kept),
                              ({"ok": True, "changed": False, "kept": None}, "déjà identique à la version d'origine"),
                              ({"ok": False, "error": "Quitte le jeu ou l'émulateur avant de restaurer la sauvegarde."}, "Quitte le jeu")):
            self.original = answer
            expect(page.locator("#seRestore")).to_be_visible()
            page.click("#seRestore")
            page.click("#saOk")
            expect(page.locator("#seHint")).to_contain_text(shown)
        self.assertEqual([k for k, _ in self.posts].count("original"), 3)

    def with_size(self, status, message, notes=(), missing=(), new=None):
        self.saves = [{"path": SAVE, "name": "test.sav", "game": "W2"}, {"path": SAVE2, "name": "autre.sav", "game": "W2"}]
        self.size = {"ok": True, "status": status, "message": message, "notes": list(notes), "missing": list(missing),
                     "size": 524410, "newSize": new, "sha256": "abc"}
        name = "test.converti-20261221-120000.sav"
        self.converted = {"ok": True, "path": "C:/s/" + name, "name": name, "folder": "C:/s", "size": 524288}

    def open_size(self, page):
        self.open_tool(page)
        page.select_option("#repairFile", SAVE)
        page.click("#repairLength")

    def test_size_conversion_creates_a_selectable_copy(self):
        self.with_size("convertible", "Ce fichier est trop court, mais il contient une partie complète : il peut être complété.",
                       ["La partie coupée contenait peut-être une sauvegarde plus récente."], new=524288)
        page = self.open_page("fr")
        self.open_size(page)
        status = page.locator("#repairOutStatus")
        expect(status).to_contain_text("trop court")
        expect(page.locator("#repairOutList")).to_contain_text("sauvegarde plus récente")
        self.assertRegex(page.locator("#repairOutList").inner_text(), r"524\s410\soctets → 524\s288\soctets")
        page.screenshot(path=str(OUT / "repair_size.png"))
        self.assertEqual([k for k, _ in self.posts], ["size"])
        page.locator("#repairOutList button").focus()
        page.keyboard.press("Enter")
        expect(status).to_have_text("Copie convertie créée. Le fichier d'origine n'a pas changé.")
        expect(page.locator("#repairOutList")).to_contain_text(self.converted["name"])
        expect(page.locator("#repairOutList")).to_contain_text("C:/s")
        choose = page.locator("#repairOutList button")
        expect(choose).to_have_text("Choisir cette copie")
        expect(choose).to_be_focused()
        self.assertEqual(page.input_value("#repairFile"), SAVE)
        self.assertEqual(self.posts[-1], ("convert", {"path": SAVE, "sha256": "abc"}))
        page.screenshot(path=str(OUT / "repair_size_done.png"))
        page.keyboard.press("Enter")
        expect(page.locator("#repairFile")).to_have_value(self.converted["path"])
        expect(page.locator("#repairGo")).to_be_focused()
        expect(page.locator("#repairOut")).to_be_hidden()

    def test_size_without_conversion_offers_nothing(self):
        page = self.open_page("fr")
        for status, message, missing, css in (
                ("normal", "La taille de ce fichier est normale.", [], ""),
                ("perdu", "Ce fichier est coupé et des données indispensables manquent : il n'est pas récupérable.",
                 ["Boîtes du PC coupées : 8, 9, 10, 11, 12, 13, 14."], "error"),
                ("inconnu", "Plusieurs lectures de ce fichier sont possibles : rien n'est proposé.", [], "")):
            with self.subTest(status=status):
                self.with_size(status, message, missing=missing)
                if page.locator("#repairPanel").is_visible():
                    page.click("#repairLength")
                else:
                    self.open_size(page)
                expect(page.locator("#repairOutStatus")).to_have_text(message)
                expect(page.locator("#repairOutStatus")).to_have_class(css)
                expect(page.locator("#repairLength")).to_be_focused()
                self.assertEqual(page.locator("#repairOutList button").count(), 0)
                for text in missing:
                    expect(page.locator("#repairOutList")).to_contain_text(text)
        page.screenshot(path=str(OUT / "repair_size_none.png"))
        page.keyboard.press("Escape")
        expect(page.locator("#toolModal")).to_be_hidden()

    def test_size_conversion_refusal_and_gamepad(self):
        self.with_size("convertible", "Ce fichier vient de l'émulateur DeSmuME : il peut être converti.", new=524288)
        self.converted = {"ok": False, "error": "Le fichier a changé entre-temps : aucune copie n'a été créée, vérifie de nouveau sa taille."}
        page = self.open_page("fr")
        self.open_size(page)
        page.locator("#repairOutList button").focus()
        self.press(page, 0)
        expect(page.locator("#repairOutStatus")).to_contain_text("a changé entre-temps")
        expect(page.locator("#repairOutStatus")).to_have_class("error")
        expect(page.locator("#repairLength")).to_be_focused()
        self.assertEqual(page.locator("#repairOutList button").count(), 0)

    def test_size_is_translated(self):
        for lang, button, done in (("en", "Create a converted copy", "Converted copy created"),
                                   ("es", "Crear una copia convertida", "Copia convertida creada")):
            with self.subTest(lang=lang):
                self.with_size("convertible", "Ce fichier vient de l'émulateur DeSmuME : il peut être converti.",
                               ["Le Panthéon et les combats enregistrés peuvent être perdus."],
                               ["Boîtes du PC coupées : 8, 9, 10."], new=524288)
                page = self.open_page(lang)
                self.open_size(page)
                expect(page.locator("#repairOutList button")).to_have_text(button)
                words = ("fichier", "panthéon", "coupé", "boîte", "taille", "créée", "au lieu", "sauvegarde", "dossier")
                self.assert_no_french(page, "#repairPanel", words)
                page.locator("#repairOutList button").click()
                expect(page.locator("#repairOutStatus")).to_contain_text(done)
                self.assert_no_french(page, "#repairPanel", words)

    def test_english_and_spanish_rendering(self):
        for lang, state, issue, warn in (
                ("en", "Problems found: fixes are available.", "Block box 3 damaged; its backup copy is sound.", "Warning"),
                ("es", "Problemas detectados: hay correcciones posibles.", "Bloque caja 3 dañado; su copia de seguridad está intacta.",
                 "Atención")):
            with self.subTest(lang=lang):
                page = self.open_page(lang)
                page.click("#seDiagnose")
                expect(page.locator("#srState")).to_have_text(state)
                expect(page.locator("#srStructure")).to_contain_text(issue)
                expect(page.locator("#srMons .sr-lv-warning")).to_have_text(warn)
                self.assertFalse(" : " in page.locator("#srFixList").inner_text())
                texts = page.locator("#seRepairModal").inner_text()
                for fr in ("Réparer", "Corrections proposées", "abîmé", "Recalculer", "Mauvais Œuf"):
                    self.assertFalse(fr in texts, f"{lang}: {fr!r} non traduit")
                if lang == "en":
                    page.screenshot(path=str(OUT / "repair_en.png"))


if __name__ == "__main__":
    unittest.main()

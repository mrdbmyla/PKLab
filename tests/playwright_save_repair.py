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
            return route.fulfill(json={"saves": [{"path": SAVE, "name": "test.sav", "game": "W2"}]})
        if path == "/api/save-load":
            return route.fulfill(json={"ok": False, "error": "Sauvegarde illisible"})
        if path == "/api/save-diagnose":
            self.posts.append(("diagnose", body))
            return route.fulfill(json={"ok": True, "game": "W2", "sha256": "abc", "report": REPORT})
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

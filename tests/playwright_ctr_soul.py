import re
import unittest
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright
from playwright_library import ORIGIN, respond

OUT = Path(__file__).resolve().parents[1] / "_3dstest" / "soul3ds"
ME, FRIEND = "a" * 24, "b" * 24
SESSION = "c" * 32
APART = {"fr": "chacun joue sa partie", "en": "everyone plays their own game", "es": "cada jugador juega su partida"}
CONTRAST = """element => {
    const parse = text => { const n = text.match(/[\\d.]+/g).map(Number); return n.length < 4 ? [...n, 1] : n; };
    const mix = (over, under) => [0, 1, 2].map(i => over[i] * over[3] + under[i] * (1 - over[3])).concat(1);
    const layers = [];
    for (let e = element; e; e = e.parentElement) layers.push(parse(getComputedStyle(e).backgroundColor));
    const back = layers.reduceRight((under, over) => mix(over, under), [0, 0, 0, 1]);
    const front = mix(parse(getComputedStyle(element).color), back);
    const light = color => { const [r, g, b] = color.map(v => (v /= 255) <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * b; };
    const [a, b] = [light(front), light(back)].sort((x, y) => y - x);
    return (a + .05) / (b + .05);
}"""


class CtrSoul(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        OUT.mkdir(parents=True, exist_ok=True)
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(cls.browser.close)

    def session(self, **extra):
        return {"id": SESSION, "host": ME, "guest": FRIEND, "game": "POKEMON X", "joined": True, "closed": False, "revision": 0, "confirmed": 0,
                "members": {ME: {"nickname": "Alice", "joined": True}, FRIEND: {"nickname": "Bob", "joined": True}},
                "soulPlanned": True, "soulReady": [], "soulStarted": False, "soulRules": {}, **extra}

    def open(self, game="POKEMON X", lang="fr", sessions=(), active=None, fail=None, plans=True, size=(1280, 800)):
        self.sessions, self.active, self.refusal = list(sessions), active, fail
        self.picked, self.asked, self.errors = "C:/roms/X.3ds", [], []
        friend = {"id": FRIEND, "nickname": "Bob", "state": "friend", "online": True, "avatar": 25, "game": "POKEMON X", "unread": 0}
        social = {"ok": True, "ready": True, "me": ME, "nickname": "Alice", "avatar": 25, "friends": [friend], "rooms": [], "messages": [], "shinies": []}
        page = self.browser.new_page(viewport={"width": size[0], "height": size[1]}, locale="fr-FR", service_workers="block")
        self.addCleanup(page.close)

        def coop(data):
            action = data["action"]
            if action == "list":
                return {"ok": True, "available": True, "gameOpen": bool(self.active), "active": self.active, "sessions": self.sessions}
            if action == "validate":
                ctr = data["rom"].endswith(".3ds")
                return {"ok": True, "game": "POKEMON X" if ctr else "CRYSTAL", "engine": "azahar" if ctr else "mgba", "soulOnly": False}
            if action == "create":
                if self.refusal and self.refusal != "plan":
                    return {"ok": False, "error": self.refusal}
                made = self.session(game=data["game"], soulPlanned=plans and bool(data.get("soul")))
                self.sessions = [made]
                return {"ok": True, "session": made}
            if action == "spectate_list":
                return {"ok": True, "session": None, "battles": [], "players": []}
            return {"ok": True}

        def answer(route):
            path = urlsplit(route.request.url).path
            if path in ("/api/coop", "/api/social"):
                data = route.request.post_data_json
                self.asked.append((path[5:], data))
                if path == "/api/coop":
                    return route.fulfill(json=coop(data))
                if data["action"] == "coop_soul_plan" and self.refusal == "plan":
                    return route.fulfill(json={"ok": False, "error": "forbidden"})
                return route.fulfill(json={**social, "peer": data.get("peer"), "room": None})
            if path == "/api/pick-rom":
                return route.fulfill(json={"path": self.picked})
            return respond(route)

        page.context.route("**/*", answer)
        page.on("pageerror", lambda error: self.errors.append(str(error)))
        page.add_init_script("for (const [k,v] of Object.entries({welcomed:1,langChosen:1,seenVersion:'1.0.7',lang:'%s'})) localStorage.setItem('pklab.'+k,v);"
                             "if (!localStorage.getItem('pklabBW2CoopGame')) { localStorage.setItem('pklabBW2CoopGame','%s'); localStorage.setItem('pklabCoopRom:%s','%s'); }"
                             % (lang, game, game, "C:/roms/X.3ds" if game == "POKEMON X" else "C:/roms/Cristal.gbc"))
        page.goto(ORIGIN + "/pklab.html")
        page.locator("#socialLibrary").click()
        expect(page.locator("#socialHostCard")).to_be_visible()
        return page

    def sent(self, kind, action):
        return [data for path, data in self.asked if path == kind and data["action"] == action]

    def test_a_3ds_game_offers_soul_link_as_a_keyboard_selectable_mode(self):
        for lang, text in APART.items():
            with self.subTest(lang=lang):
                page = self.open(lang=lang)
                page.locator("#socialHostOpen").focus()
                page.keyboard.press("Enter")
                coop, soul = (page.locator(f"[name=socialHostMode][value={value}]") for value in ("coop", "soul"))
                expect(coop).to_be_checked()
                expect(coop).to_be_enabled()
                expect(soul).to_be_enabled()
                expect(page.locator("#socialHostRules")).to_be_hidden()
                note = page.locator("#socialHostApart")
                expect(note).to_contain_text(re.compile(text, re.I))
                self.assertGreaterEqual(note.evaluate(CONTRAST), 4.5)
                self.assertEqual(page.locator("#socialHostMode").get_attribute("aria-describedby"), "socialHostApart")
                coop.focus()
                page.keyboard.press("ArrowRight")
                expect(soul).to_be_checked()
                expect(page.locator("#socialHostRules")).to_be_visible()
                box = page.locator("#socialHostFriends input")
                for _ in range(12):
                    if box.evaluate("e => e === document.activeElement"):
                        break
                    page.keyboard.press("Tab")
                expect(box).to_be_focused()
                page.keyboard.press("Space")
                page.screenshot(path=OUT / f"dialogue_{lang}.png")
                for _ in range(4):
                    if page.locator("#socialHostSend").evaluate("e => e === document.activeElement"):
                        break
                    page.keyboard.press("Tab")
                expect(page.locator("#socialHostSend")).to_be_focused()
                page.keyboard.press("Enter")
                expect(page.locator("#socialHostDialog")).to_be_hidden()
                made = self.sent("coop", "create")
                self.assertEqual([(data["game"], data["soul"]) for data in made], [("POKEMON X", True)])
                self.assertEqual(self.errors, [])

    def test_a_3ds_game_with_visible_partners_opens_a_coop(self):
        for game in (
            "POKEMON OR", "POKEMON AS", "POKEMON Y", "POKEMON X",
            "POKEMON S", "POKEMON M", "POKEMON US", "POKEMON UM",
        ):
            with self.subTest(game=game):
                page = self.open(game=game)
                page.locator("#socialHostOpen").click()
                coop = page.locator("[name=socialHostMode][value=coop]")
                expect(coop).to_be_enabled()
                expect(coop).to_be_checked()
                self.assertEqual(self.errors, [])

    def test_another_game_keeps_the_choice(self):
        page = self.open(game="CRYSTAL")
        page.locator("#socialHostOpen").click()
        coop = page.locator("[name=socialHostMode][value=coop]")
        expect(coop).to_be_checked()
        expect(coop).to_be_enabled()
        expect(page.locator("#socialHostApart")).to_be_hidden()
        page.locator("[data-host-rom]").click()
        expect(coop).to_be_enabled()
        expect(page.locator("#socialHostApart")).to_be_visible()
        self.picked = "C:/roms/Cristal.gbc"
        page.locator("[data-host-rom]").click()
        expect(coop).to_be_enabled()
        expect(coop).to_be_checked()
        page.locator("#socialHostFriends label").click()
        page.locator("#socialHostSend").click()
        expect(page.locator("#socialHostDialog")).to_be_hidden()
        self.assertFalse(self.sent("coop", "create")[0]["soul"])

    def test_a_refused_soul_link_is_told_inside_the_dialog(self):
        for fail, plans in (("slow_down", True), ("plan", False)):
            with self.subTest(fail=fail):
                page = self.open(fail=fail, plans=plans)
                page.locator("#socialHostOpen").click()
                page.locator('[name="socialHostMode"][value="coop"]').focus()
                page.keyboard.press("ArrowRight")
                page.locator("#socialHostFriends label").click()
                page.locator("#socialHostSend").click()
                told = page.locator("#socialHostStatus")
                expect(told).to_contain_text("Soul Link")
                expect(told).to_have_attribute("role", "alert")
                self.assertGreaterEqual(told.evaluate(CONTRAST), 4.5)
                expect(page.locator("#socialHostDialog")).to_be_visible()
                self.assertEqual(self.sent("social", "send_dm"), [])
                page.screenshot(path=OUT / f"echec_{fail}.png")

    def test_a_running_3ds_game_shows_neither_trade_nor_spectator(self):
        page = self.open(sessions=[self.session()], active=SESSION)
        body = page.locator("#socialHomeSoulBody")
        expect(body).to_contain_text(re.compile(APART["fr"], re.I))
        self.assertGreaterEqual(body.locator(".social-soul-apart").evaluate(CONTRAST), 4.5)
        expect(page.locator("[data-social-action=watch]")).to_have_count(0)
        expect(page.locator(".social-collide")).to_be_hidden()
        page.screenshot(path=OUT / "partie.png")
        page.locator("[data-social-action=private]").first.click()
        expect(page.locator("#socialCoop")).to_contain_text(re.compile(APART["fr"], re.I))
        expect(page.locator("[data-social-action=coop_spectate_watch], [data-social-action=watch]")).to_have_count(0)
        expect(page.locator("#socialTrade")).to_be_hidden()
        page.screenshot(path=OUT / "ami.png")
        self.assertEqual(self.errors, [])

    def test_the_invite_button_of_a_friend_starts_a_soul_link(self):
        page = self.open()
        button = page.locator("[data-social-action=coop_create]").first
        expect(button).to_have_text("Inviter en coop")
        button.click()
        expect(page.locator("#socialHostTitle")).to_have_text("Ta partie coop")
        self.assertFalse(self.sent("coop", "create")[0]["soul"])


if __name__ == "__main__":
    unittest.main()

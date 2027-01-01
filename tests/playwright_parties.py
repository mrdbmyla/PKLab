import json
import unittest
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright
from playwright_library import ORIGIN, respond

OUT = Path(__file__).resolve().parents[1] / "_3dstest" / "parties"
ME, BOB, EVE = "a" * 24, "b" * 24, "d" * 24
NAMES = {ME: "Alice", BOB: "Bob", EVE: "Eve"}
CRYSTAL, COPY = "C:/roms/Cristal.gbc", "C:/roms/Cristal soul.gbc"
TITLES = {"fr": "Tes parties", "en": "Your games", "es": "Tus partidas"}


def party(key, game="CRYSTAL", soul=False, host=ME, others=(BOB,), joined=True):
    members = {host: {"nickname": NAMES[host], "joined": True}}
    members.update({peer: {"nickname": NAMES[peer], "joined": joined} for peer in others})
    return {"id": key * 32, "host": host, "guest": others[0], "game": game, "joined": joined, "closed": False, "revision": 0, "confirmed": 0,
            "members": members, "soulPlanned": soul, "soulReady": [], "soulStarted": False, "soulRules": {}}


class Parties(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        OUT.mkdir(parents=True, exist_ok=True)
        pw = sync_playwright().start()
        cls.addClassCleanup(pw.stop)
        cls.browser = pw.chromium.launch(headless=True)
        cls.addClassCleanup(cls.browser.close)

    def open(self, *sessions, active=None, lang="fr", size=(1280, 900), messages=()):
        self.sessions, self.active, self.picked = list(sessions), active, COPY
        self.asked, self.launched, self.errors = [], [], []
        friends = [{"id": who, "nickname": NAMES[who], "state": "friend", "online": True, "avatar": 25, "game": None, "unread": 0} for who in (BOB, EVE)]
        social = {"ok": True, "ready": True, "me": ME, "nickname": "Alice", "avatar": 25, "friends": friends, "rooms": [], "messages": list(messages), "shinies": []}
        page = self.browser.new_page(viewport={"width": size[0], "height": size[1]}, locale="fr-FR", service_workers="block")
        self.addCleanup(page.close)

        def coop(data):
            action = data["action"]
            mine = next((row for row in self.sessions if row["id"] == data.get("session")), None)
            if action == "list":
                return {"available": True, "gameOpen": bool(self.active), "active": self.active, "sessions": self.sessions}
            if action == "validate":
                return {"game": "CRYSTAL", "engine": "mgba", "soulOnly": False}
            if action == "create":
                made = party("123456789"[len(self.sessions)], data["game"], bool(data.get("soul")), others=(data["peer"],), joined=False)
                self.sessions.insert(0, made)
                return {"session": made}
            if action == "invite":
                mine["members"][data["peer"]] = {"nickname": NAMES[data["peer"]], "joined": False}
            if action == "join":
                mine["members"][ME]["joined"] = mine["joined"] = True
            if action == "close":
                self.sessions.remove(mine)
            if action.startswith("soul_"):
                return {"soul": {"ready": [], "started": False, "planned": mine["soulPlanned"], "pairs": []}}
            if action == "spectate_list":
                return {"session": None, "battles": [], "players": []}
            return {}

        def answer(route):
            path = urlsplit(route.request.url).path
            if path in ("/api/coop", "/api/social"):
                data = route.request.post_data_json
                self.asked.append((path[5:], data))
                return route.fulfill(json={"ok": True, **coop(data)} if path == "/api/coop" else {**social, "peer": data.get("peer"), "room": None})
            if path == "/api/pick-rom":
                return route.fulfill(json={"path": self.picked})
            if path == "/api/launch":
                data = route.request.post_data_json
                self.launched.append(data)
                self.active = data["coopSession"]
                return route.fulfill(json={"ok": True, "rom": data["rom"], "newGame": False})
            return respond(route)

        page.context.route("**/*", answer)
        page.on("pageerror", lambda error: self.errors.append(str(error)))
        page.on("dialog", lambda dialog: dialog.accept())
        page.add_init_script("for (const [k,v] of Object.entries({welcomed:1,langChosen:1,seenVersion:'1.0.7',lang:'%s'})) localStorage.setItem('pklab.'+k,v);"
                             "if (!localStorage.getItem('pklabBW2CoopGame')) { localStorage.setItem('pklabBW2CoopGame','CRYSTAL'); localStorage.setItem('pklabCoopRom:CRYSTAL','%s'); }"
                             % (lang, CRYSTAL))
        page.goto(ORIGIN + "/pklab.html")
        page.locator("#socialLibrary").click()
        expect(page.locator("#socialHostCard")).to_be_visible()
        return page

    def sent(self, action):
        return [data for path, data in self.asked if path == "coop" and data["action"] == action]

    def row(self, page, key):
        return page.locator(f'#socialHostParty [data-session="{key * 32}"]')

    def test_a_soul_link_is_created_next_to_a_running_coop_with_the_same_friend(self):
        coop = party("1")
        page = self.open(coop, active=coop["id"])
        expect(self.row(page, "1")).to_contain_text("Coop · Pokémon Cristal")
        page.locator("#socialHostOpen").click()
        page.locator("[name=socialHostMode][value=soul]").check(force=True)
        expect(page.locator("#socialHostShared")).to_be_visible()
        page.locator("[data-host-rom]").click()
        expect(page.locator("#socialHostRom")).to_contain_text("Cristal soul.gbc")
        expect(page.locator("#socialHostShared")).to_be_hidden()
        page.screenshot(path=OUT / "dialogue.png")
        page.locator("#socialHostFriends label", has_text="Bob").click()
        page.locator("#socialHostSend").click()
        expect(page.locator("#socialHostDialog")).to_be_hidden()
        self.assertEqual([(data["game"], data["soul"], data["rom"]) for data in self.sent("create")], [("CRYSTAL", True, COPY)])
        self.assertEqual(self.sent("close"), [])
        expect(self.row(page, "1")).to_be_visible()
        expect(self.row(page, "2")).to_contain_text("Soul Link · Pokémon Cristal")
        page.reload()
        page.locator("#socialLibrary").click()
        expect(page.locator("#socialHostParty [data-session]")).to_have_count(2)
        page.screenshot(path=OUT / "deux.png")
        self.assertEqual(self.errors, [])

    def test_each_party_starts_with_its_own_rom_and_leaves_the_others(self):
        page = self.open(party("2", soul=True), party("1"))
        page.evaluate("rom => localStorage.setItem('pklabPartyRoms', JSON.stringify({['2'.repeat(32)]: rom}))", COPY)
        self.row(page, "2").locator("[data-social-action=coop_launch]").click()
        expect(page.locator("#socialDialog")).to_be_hidden()
        self.assertEqual([(data["coopSession"], data["rom"]) for data in self.launched], [("2" * 32, COPY)])
        page.reload()
        page.locator("#socialLibrary").click()
        expect(self.row(page, "2").locator("[data-social-action=coop_launch]")).to_have_count(0)
        ask = page.locator("#seAskModal")
        self.row(page, "1").locator("[data-social-action=coop_launch]").click()
        expect(ask).to_contain_text("Ta partie actuelle va se fermer.")
        ask.locator(".sa-no").click()
        expect(ask).to_be_hidden()
        expect(page.locator("#socialDialog")).to_be_visible()
        self.assertEqual(len(self.launched), 1)
        self.row(page, "1").locator("[data-social-action=coop_launch]").click()
        expect(ask).to_be_visible()
        page.screenshot(path=OUT / "confirmation.png")
        page.locator("#saOk").click()
        expect(page.locator("#socialDialog")).to_be_hidden()
        self.assertEqual(len(self.launched), 2)
        last = self.launched[-1]
        self.assertEqual((last["coopSession"], last["rom"], last["coopReplace"]), ("1" * 32, CRYSTAL, True))
        self.assertEqual(len(self.sessions), 2)
        self.assertEqual(self.sent("close"), [])

    def test_a_new_rom_for_one_party_does_not_move_the_other(self):
        page = self.open(party("2", soul=True), party("1"))
        expect(self.row(page, "1")).to_contain_text("Même sauvegarde")
        self.row(page, "2").locator("[data-social-action=coop_pick]").click()
        expect(self.row(page, "2")).to_contain_text("Cristal soul.gbc")
        expect(self.row(page, "1")).to_contain_text("Cristal.gbc")
        expect(page.locator("#socialHostParty")).not_to_contain_text("Même sauvegarde")
        roms = json.loads(page.evaluate("localStorage.getItem('pklabPartyRoms')"))
        self.assertEqual(roms, {"1" * 32: CRYSTAL, "2" * 32: COPY})

    def test_closing_one_party_keeps_the_other(self):
        page = self.open(party("2", soul=True), party("1"))
        self.row(page, "2").locator("[data-social-action=coop_close]").click()
        expect(self.row(page, "2")).to_have_count(0)
        expect(self.row(page, "1")).to_be_visible()
        self.assertEqual([data["session"] for data in self.sent("close")], ["2" * 32])

    def test_friends_are_invited_to_the_chosen_party(self):
        page = self.open(party("2", soul=True), party("1"))
        self.row(page, "1").locator("[data-social-action=coop_add]").click()
        expect(page.locator("#socialHostMode")).to_be_hidden()
        page.locator("#socialHostFriends label", has_text="Eve").click()
        page.locator("#socialHostSend").click()
        expect(page.locator("#socialHostDialog")).to_be_hidden()
        self.assertEqual([(data["session"], data["peer"]) for data in self.sent("invite")], [("1" * 32, EVE)])
        self.assertEqual(self.sent("create"), [])

    def test_several_soul_links_are_chosen_by_hand(self):
        page = self.open(party("3", "POKEMON Y", True, others=(EVE,)), party("2", soul=True), party("1"))
        expect(page.locator("#socialHomeSoulSub")).to_contain_text("Eve")
        page.locator(f'[data-social-action=soul_pick][data-id="{"2" * 32}"]').click()
        expect(page.locator("#socialHomeSoulSub")).to_contain_text("Bob")
        with page.expect_response(lambda reply: reply.url.endswith("/api/coop") and "list" in (reply.request.post_data or ""), timeout=9000):
            pass
        expect(page.locator("#socialHomeSoulSub")).to_contain_text("Bob")
        page.screenshot(path=OUT / "soul.png")
        page.locator("#socialHomeSoulBody [data-social-action=coop_launch]").click()
        expect(page.locator("#socialDialog")).to_be_hidden()
        self.assertEqual(self.launched[0]["coopSession"], "2" * 32)

    def test_every_invitation_of_a_friend_is_shown_and_answered_alone(self):
        invites = [party("2", soul=True, host=BOB, others=(ME,), joined=False), party("1", host=BOB, others=(ME,), joined=False)]
        messages = [{"id": 1, "sender": BOB, "nickname": "Bob", "at": 1, "body": "[PKLab coop] Coop · Pokémon Cristal"},
                    {"id": 2, "sender": BOB, "nickname": "Bob", "at": 2, "body": "[PKLab soul] Soul Link · Coop · Pokémon Cristal"}]
        page = self.open(*invites, messages=messages)
        expect(page.locator("#socialHomeTodo .social-todo")).to_have_count(2)
        page.locator("[data-social-action=private]").first.click()
        cards = page.locator("#socialMessages .social-coop-invite")
        expect(cards).to_have_count(2)
        self.assertEqual([cards.nth(i).locator("button").first.get_attribute("data-id") for i in range(2)], ["1" * 32, "2" * 32])
        cards.nth(0).locator("[data-social-action=coop_close]").click()
        expect(cards.nth(0)).to_contain_text("Invitation terminée")
        cards.nth(1).locator("[data-social-action=coop_join_soul]").click()
        expect(cards.nth(1).locator("[data-social-action=coop_launch]")).to_be_visible()
        self.assertEqual([data["session"] for data in self.sent("close") + self.sent("join")], ["1" * 32, "2" * 32])

    def test_a_friend_already_in_a_party_can_be_invited_to_a_new_one(self):
        page = self.open(party("1"))
        page.locator(f'#socialHomeNow [data-social-action=coop_new][data-id="{BOB}"]').click()
        expect(page.locator("#socialHostFriends input:checked")).to_have_value(BOB)
        page.locator("[name=socialHostMode][value=soul]").check(force=True)
        page.locator("#socialHostSend").click()
        expect(page.locator("#socialHostDialog")).to_be_hidden()
        self.assertEqual([(data["peer"], data["soul"]) for data in self.sent("create")], [(BOB, True)])

    def test_the_list_fits_and_is_translated(self):
        for lang, title in TITLES.items():
            for size in ((1280, 900), (640, 800)):
                with self.subTest(lang=lang, size=size):
                    page = self.open(party("3", "POKEMON Y", True, others=(EVE,)), party("2", soul=True, others=(BOB, EVE)), party("1", host=BOB, others=(ME,)),
                                     lang=lang, size=size)
                    expect(page.locator("#socialHostTitle")).to_have_text(title)
                    wide = page.locator("#socialHostCard").evaluate("e => [e, ...e.querySelectorAll('[data-session]')].every(x => x.scrollWidth <= x.clientWidth + 1)")
                    self.assertTrue(wide)
                    page.screenshot(path=OUT / f"liste_{lang}_{size[0]}.png")


if __name__ == "__main__":
    unittest.main()

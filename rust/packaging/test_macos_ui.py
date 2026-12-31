import json
import mimetypes
import os
import re
import shutil
import subprocess
import unittest
from pathlib import Path

try:
    from playwright.sync_api import sync_playwright
except ImportError:
    sync_playwright = None

ROOT = Path(__file__).resolve().parents[2]
PAGE = (ROOT / "pklab.html").read_text(encoding="utf-8")
ZOOM = ROOT / "rust/crates/pklab-app/src/zoom.js"
MOVE_FIRST = "Déplace PKLab dans Applications pour pouvoir le mettre à jour"
SYSTEMS = {"mac": "MacIntel", "windows": "Win32", "linux": "Linux x86_64"}


def node(script):
    done = subprocess.run(["node", "-"], input=script, capture_output=True, text=True, encoding="utf-8")
    if done.returncode:
        raise AssertionError(done.stderr)
    return json.loads(done.stdout)


def platform(name):
    return f'Object.defineProperty(globalThis, "navigator", {{value: {{platform: "{name}"}}, configurable: true}});\n'


def piece(pattern):
    found = re.search(pattern, PAGE, re.S)
    if not found:
        raise AssertionError(f"absent de pklab.html : {pattern}")
    return found.group(0)


@unittest.skipUnless(shutil.which("node"), "node absent")
class MacInterface(unittest.TestCase):
    def test_key_names_are_rewritten_on_mac_only(self):
        code = piece(r"const PKLAB_MAC = .*?;\r?\n") + piece(r"function pklabMacText\(s\) \{.*?\r?\n\}")
        texts = ["F1", "Maj + F1", "Reset ×4 (ou F1)", "Alt + flèche haut", "F10 et F12", "Ctrl + K"]
        for system, name in SYSTEMS.items():
            made = node(platform(name) + code + f"""
const once = {json.dumps(texts)}.map(pklabMacText);
console.log(JSON.stringify([PKLAB_MAC, once, once.map(pklabMacText)]));""")
            self.assertEqual(made[0], system == "mac")
            self.assertEqual(made[1], made[2])
        self.assertEqual(made[1], ["Fn + F1", "Maj + Fn + F1", "Reset ×4 (ou Fn + F1)",
                                   "Option + flèche haut", "F10 et F12", "Ctrl + K"])
        self.assertIn("if (PKLAB_MAC) {", PAGE)

    def test_search_uses_command_on_mac_and_control_elsewhere(self):
        handler = piece(r'document\.addEventListener\("keydown", e => \{\r?\n\s*if \([^\n]*"k"[^\n]*\r?\n\s*\}\);')
        for system, name in SYSTEMS.items():
            opened = node(platform(name) + piece(r"const PKLAB_MAC = .*?;\r?\n") + f"""
let listen, seen = [];
const document = {{addEventListener: (_, f) => listen = f}};
const libraryScreen = {{hidden: false}};
const setLibView = () => {{}};
const search = {{focus: () => {{}}, select: () => {{}}}};
{handler}
for (const [ctrlKey, metaKey] of [[true, false], [false, true]]) {{
    let used = false;
    listen({{ctrlKey, metaKey, key: "k", preventDefault: () => used = true}});
    seen.push(used);
}}
console.log(JSON.stringify(seen));""")
            self.assertEqual(opened, [system != "mac", system == "mac"], system)

    def test_zoom_uses_command_on_mac_and_control_elsewhere(self):
        for system, name in SYSTEMS.items():
            made = node(platform(name) + """
const listeners = {};
let sent = [];
globalThis.addEventListener = (type, f) => listeners[type] = f;
globalThis.window = {ipc: {postMessage: text => sent.push(Number(text.split(":")[2]))}};
globalThis.localStorage = {getItem: () => null, setItem: () => {}};
""" + ZOOM.read_text(encoding="utf-8") + """
const out = [];
for (const code of ["Equal", "Minus", "Digit0"]) {
    for (const [ctrlKey, metaKey] of [[true, false], [false, true]]) {
        sent = [];
        listeners.keydown({code: "Equal", ctrlKey: false, metaKey: false, preventDefault: () => {}});
        listeners.keydown({code, ctrlKey, metaKey, preventDefault: () => {}});
        out.push(sent.length);
    }
}
sent = [];
listeners.wheel({ctrlKey: true, metaKey: false, deltaY: -1, preventDefault: () => {}});
out.push(sent.length);
console.log(JSON.stringify(out));""")
            keys = [0, 1] if system == "mac" else [1, 0]
            self.assertEqual(made, keys * 3 + [1], system)

    def test_the_firewall_note_is_not_shown_on_mac(self):
        self.assertIn('(PKLAB_MAC ? "" : `<div class="az-install-text">Au premier lancement, Windows', PAGE)

    def test_the_move_message_is_translated(self):
        source = MOVE_FIRST
        for language in ("en", "es"):
            table = (ROOT / f"data/i18n_{language}_ui.tsv").read_text(encoding="utf-8")
            line = next(row for row in table.splitlines() if row.startswith(source + "\t"))
            script = (ROOT / f"data/i18n_{language}.js").read_text(encoding="utf-8")
            loaded = json.loads(script.split(f"window.PKLAB_I18N_{language.upper()} = ", 1)[1].rstrip().rstrip(";"))
            self.assertEqual(loaded["exact"][source], line.split("\t")[1])
            self.assertEqual(loaded["frag"][source], line.split("\t")[1])

    def test_a_blocked_update_says_why(self):
        self.assertIn('st.textContent = d.blocked ? tr(d.blocked) : "";', PAGE)


ORIGIN = "http://pklab.test"
TRADE = {"id": "t1", "revision": 1, "resolution": "proof", "savePending": True, "phase": "open",
         "offers": {}, "me": "a"}
SESSION = {"id": "s1", "game": "POKEMON B2", "host": "HOST", "guest": "PEER"}
NEUTRAL = """
Object.defineProperty(navigator, 'platform', {get: () => 'MacIntel'});
window.confirm = () => false;
window.prompt = () => null;
localStorage.setItem('pklab.langChosen', '1');
localStorage.setItem('pklab.lang', '%s');
localStorage.setItem('pklabBlack2CoopRom', 'rom.nds');
"""


@unittest.skipUnless(sync_playwright, "playwright absent")
class MacConfirmations(unittest.TestCase):
    language = "fr"
    hunting = True

    @classmethod
    def setUpClass(cls):
        cls.play = sync_playwright().start()
        cls.browser = getattr(cls.play, os.environ.get("PKLAB_TEST_BROWSER", "chromium")).launch(headless=True)

    @classmethod
    def tearDownClass(cls):
        cls.browser.close()
        cls.play.stop()

    def setUp(self):
        self.calls = []
        self.trade = dict(TRADE)
        self.shiny = True
        self.context = self.browser.new_context()
        self.addCleanup(self.context.close)
        self.context.add_init_script(NEUTRAL % self.language)
        self.context.route("**/*", self.serve)
        self.page = self.context.new_page()
        self.errors = []
        self.page.on("pageerror", lambda error: self.errors.append(str(error)))
        self.page.goto(ORIGIN + "/pklab.html")
        self.page.wait_for_function("() => typeof shiny4Refresh !== 'undefined' && !!document.getElementById('socialDialog')")

    def serve(self, route):
        url = route.request.url
        if not url.startswith(ORIGIN):
            return route.abort()
        name = url[len(ORIGIN):].split("?")[0]
        if not name.startswith("/api/"):
            file = ROOT / name.lstrip("/")
            if not file.is_file():
                return route.fulfill(status=404)
            return route.fulfill(body=file.read_bytes(),
                                 content_type=mimetypes.guess_type(file.name)[0] or "application/octet-stream")
        body = json.loads(route.request.post_data or "{}")
        action = body.get("action") if name in ("/api/social", "/api/coop") else None
        self.calls.append((name, action, body))
        route.fulfill(json=self.answer(name, action, body))

    def answer(self, name, action, body):
        if name == "/api/social":
            return {"ok": True, "ready": True, "peer": body.get("peer"), "friends": [], "rooms": []}
        if name == "/api/coop":
            if action == "list":
                return {"ok": True, "sessions": [SESSION], "gameOpen": True}
            return {"ok": True, "trade": self.trade, "sessions": [SESSION]}
        if name == "/api/shiny4-status":
            return {"ok": True, "active": self.hunting, "available": True,
                    "slots": [{"show": [], "shiny": self.shiny and i == 1} for i in range(4)]}
        if name == "/api/save-pick":
            return {"ok": True, "path": "b.sav"}
        return {"ok": True}

    def sent(self, name, action=None):
        return [body for path, verb, body in self.calls if path == name and verb == action]

    def asked(self):
        self.page.wait_for_selector("#seAskModal[open]", timeout=4000)

    def reply(self, yes):
        self.asked()
        self.page.click("#seAskModal " + (".sa-ok" if yes else ".sa-no"))
        self.page.wait_for_selector("#seAskModal", state="hidden")
        self.page.wait_for_timeout(250)

    def js(self, code):
        return self.page.evaluate(code)

    def both(self, start, done):
        for yes in (False, True):
            with self.subTest(yes=yes):
                self.calls.clear()
                start()
                self.reply(yes)
                self.assertEqual(done(), 1 if yes else 0)
        self.assertEqual(self.errors, [])

    def keep(self):
        self.page.wait_for_selector("#shiny4Slots .s4-slot", state="attached")
        self.js("document.querySelector('#shiny4Slots .s4-slot[data-i=\"1\"]').click()")

    def test_keeping_a_hunt_window(self):
        self.shiny = False
        self.both(self.keep, lambda: len(self.sent("/api/shiny4-keep")))

    def test_the_automatic_keep_waits_while_the_player_is_asked(self):
        self.shiny = False
        self.keep()
        self.asked()
        self.shiny = True
        self.page.wait_for_timeout(3600)
        self.assertEqual(self.sent("/api/shiny4-keep"), [])
        self.reply(False)

    def test_the_game_is_covered_while_the_player_is_asked(self):
        self.shiny = False
        for hunting in (False, True):
            with self.subTest(hunting=hunting):
                self.hunting = hunting
                self.context.close()
                self.setUp()
                self.js("libraryScreen.hidden = true; hideWelcome()")
                self.page.wait_for_function("hunting => shiny4Bar.hidden !== hunting", arg=hunting)
                self.page.wait_for_timeout(1300)

                def covers():
                    return [body["overlay"] for body in self.sent("/api/embed-visibility") if "overlay" in body]

                self.assertIs(covers()[-1], False)
                self.calls.clear()
                self.js("void seAsk('Question', '', 'Oui', false)")
                self.asked()
                self.page.wait_for_timeout(1300)
                self.assertEqual(covers(), [True])
                self.reply(False)
                self.page.wait_for_timeout(1300)
                self.assertEqual(covers(), [True, False])
    def test_a_shiny_lost_while_asking_is_not_kept(self):
        self.page.wait_for_selector("#shiny4Slots .s4-slot.shiny", state="attached")
        self.keep()
        self.asked()
        self.shiny = False
        self.reply(True)
        self.assertEqual(self.sent("/api/shiny4-keep"), [])

    def editor(self):
        self.js("""() => {
            window.opened = [];
            saveFile.innerHTML = '<option value="a.sav">a</option><option value="b.sav">b</option>';
            saveFile.value = sePath = 'a.sav';
            seData = {};
            seIsDirty = () => true;
            seOpen = async path => { opened.push(path); };
            seLoadList = async path => { saveFile.value = path; };
        }""")

    def pick_in_list(self):
        self.editor()
        self.js("() => { saveFile.value = 'b.sav'; saveFile.dispatchEvent(new Event('change')); }")

    def test_leaving_changes_from_the_list(self):
        self.both(self.pick_in_list, lambda: len(self.js("opened")))
        self.assertEqual(self.js("saveFile.value"), "b.sav")

    def test_the_list_keeps_the_edited_save_while_asking(self):
        self.pick_in_list()
        self.asked()
        self.assertEqual(self.js("saveFile.value"), "a.sav")
        self.reply(False)
        self.assertEqual(self.js("saveFile.value"), "a.sav")

    def test_leaving_changes_from_the_file_picker(self):
        def start():
            self.editor()
            self.js("document.getElementById('savePick').click()")
        self.both(start, lambda: len(self.js("opened")))

    def social(self):
        self.js("document.getElementById('socialLibrary').click()")
        self.page.wait_for_timeout(300)

    def press(self, command, ident):
        self.page.evaluate("""([command, id]) => {
            const button = document.createElement('button');
            button.dataset.socialAction = command;
            button.dataset.id = id;
            document.getElementById('socialDialog').appendChild(button);
            button.click();
            button.remove();
        }""", [command, ident])
        self.page.wait_for_timeout(300)

    def trading(self):
        self.social()
        self.press("private", "PEER")
        self.press("coop_trade", "s1")

    def test_resolving_a_trade(self):
        self.trading()
        for command, decision in (("coop_trade_waive", "waive"), ("coop_trade_confirm", "confirm")):
            self.both(lambda: self.press(command, "t1"), lambda: len(self.sent("/api/coop", "trade_resolve")))
            self.assertEqual(self.sent("/api/coop", "trade_resolve")[0]["decision"], decision)

    def test_a_trade_changed_while_asking_is_not_resolved(self):
        self.trading()
        self.press("coop_trade_waive", "t1")
        self.asked()
        self.trade = dict(TRADE, revision=2)
        self.reply(True)
        self.assertEqual(self.sent("/api/coop", "trade_resolve"), [])

    def test_joining_a_coop_with_a_game_open(self):
        self.social()
        self.js("""() => {
            window.launched = 0;
            launchGame = async () => { launched++; return {ok: false, error: 'essai'}; };
        }""")

        def start():
            self.js("launched = 0")
            self.press("coop_start", "s1")
        self.both(start, lambda: self.js("launched"))

    def test_blocking_a_player(self):
        self.social()
        self.both(lambda: self.press("block", "PEER"), lambda: len(self.sent("/api/social", "block")))

    def test_reporting_a_player(self):
        self.social()

        def start():
            self.press("report", "PEER")
            self.asked()
            self.page.check("#seAskModal input[value=harassment]")
        self.both(start, lambda: len(self.sent("/api/social", "report")))
        self.assertEqual(self.sent("/api/social", "report")[0]["reason"], "harassment")

    def test_deleting_the_account(self):
        self.social()
        self.both(lambda: self.js("document.getElementById('socialDeleteAccount').click()"),
                  lambda: len(self.sent("/api/social", "delete_account")))

    def test_keyboard_focus_and_a_single_question(self):
        self.social()
        self.js("document.getElementById('socialClose').focus()")
        self.press("block", "PEER")
        self.asked()
        box = self.page.locator("#seAskModal")
        self.assertEqual(box.get_attribute("role"), "alertdialog")
        self.assertEqual(box.get_attribute("aria-modal"), "true")
        self.assertTrue(self.js("document.activeElement.classList.contains('sa-no')"))
        self.assertFalse(self.js("async () => await seAsk('x', '', 'y')"))
        for _ in range(5):
            self.page.keyboard.press("Tab")
            self.assertTrue(self.js("!!document.activeElement.closest('#seAskModal')"))
        self.page.keyboard.press("Escape")
        self.page.wait_for_selector("#seAskModal", state="hidden")
        self.assertTrue(self.js("document.getElementById('socialDialog').open"))
        self.assertEqual(self.js("document.activeElement.id"), "socialClose")
        for keys, expected in ((["Enter"], 0), (["Tab", "Enter"], 1)):
            self.press("block", "PEER")
            self.asked()
            for key in keys:
                self.page.keyboard.press(key)
            self.page.wait_for_selector("#seAskModal", state="hidden")
            self.page.wait_for_timeout(250)
            self.assertEqual(len(self.sent("/api/social", "block")), expected, keys)

    def pad(self, button):
        frames = "await new Promise(done => { let left = 4; const next = () => left-- ? requestAnimationFrame(next) : done(); next(); });"
        self.js(f"async () => {{ pad.buttons[{button}].pressed = true; {frames} pad.buttons[{button}].pressed = false; {frames} }}")

    def test_the_gamepad_answers_over_the_friends_drawer(self):
        self.context.add_init_script("""
            window.pad = {mapping: 'standard', connected: true, axes: [0, 0, 0, 0],
                buttons: Array.from({length: 17}, () => ({pressed: false}))};
            Object.defineProperty(navigator, 'getGamepads', {value: () => [window.pad]});
            document.hasFocus = () => true;
        """)
        self.page.reload()
        self.page.wait_for_function("() => !!document.getElementById('socialDialog')")
        self.js("window.dispatchEvent(new Event('gamepadconnected'))")
        self.social()
        self.press("block", "PEER")
        self.asked()
        self.pad(1)
        self.page.wait_for_selector("#seAskModal", state="hidden")
        self.assertEqual(self.sent("/api/social", "block"), [])
        self.assertTrue(self.js("document.getElementById('socialDialog').open"))
        self.press("block", "PEER")
        self.asked()
        self.pad(15)
        self.assertTrue(self.js("document.activeElement.classList.contains('sa-ok')"))
        self.pad(0)
        self.page.wait_for_selector("#seAskModal", state="hidden")
        self.page.wait_for_timeout(300)
        self.assertEqual(len(self.sent("/api/social", "block")), 1)

    def test_no_native_question_is_left(self):
        for name in ("pklab.html", "data/social.js", "data/gamepad.js", "data/tuto.js"):
            code = (ROOT / name).read_text(encoding="utf-8")
            self.assertEqual(re.findall(r"(?<![\w$.-])(?:window\.)?(?:confirm|prompt)\(", code), [], name)

    def test_the_buttons_are_translated(self):
        wanted = {"fr": ["Bloquer", "Revenir"], "en": ["Block", "Go back"], "es": ["Bloquear", "Volver"]}
        for language, labels in wanted.items():
            self.context.close()
            self.language = language
            self.setUp()
            self.social()
            self.press("block", "PEER")
            self.asked()
            self.assertEqual(self.page.locator("#seAskModal .sa-actions button").all_inner_texts()[::-1],
                             labels, language)


if __name__ == "__main__":
    unittest.main()

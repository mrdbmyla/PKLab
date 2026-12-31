import json
import re
import shutil
import subprocess
import unittest
from pathlib import Path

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


if __name__ == "__main__":
    unittest.main()

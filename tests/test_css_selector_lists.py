import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class CssSelectorListTests(unittest.TestCase):
    def test_friends_is_the_first_native_button_in_sidebar(self):
        html = (ROOT / "pklab.html").read_text(encoding="utf-8")
        side = html.split('<aside id="libSide">', 1)[1].split("</aside>", 1)[0]
        first = re.search(r"<button\b[^>]*>", side).group()
        self.assertIn('id="socialLibrary"', first)
        self.assertNotRegex(first, r"\b(?:disabled|hidden|tabindex)\b")
        self.assertEqual(html.count('id="socialLibrary"'), 1)

    def test_no_selector_list_runs_into_the_next_rule(self):
        html = (ROOT / "pklab.html").read_text(encoding="utf-8")
        for css in re.findall(r"<style[^>]*>(.*?)</style>", html, re.S):
            css = re.sub(r"/\*.*?\*/", "", css, flags=re.S)
            for match in re.finditer(r",[ \t]*\n[ \t]*\n", css):
                line = css[:match.start()].count("\n") + 1
                self.fail(f"liste de sélecteurs interrompue avant une ligne vide (ligne {line} du bloc style)")

    def test_accent_buttons_keep_their_text_color(self):
        html = (ROOT / "pklab.html").read_text(encoding="utf-8")
        self.assertTrue("#libBar .lb-views button.on { color: var(--accent-tx) !important; }" in html)


if __name__ == "__main__":
    unittest.main()

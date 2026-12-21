import re
import unittest
from pathlib import Path


class AutoUpdateUiTests(unittest.TestCase):
    def setUp(self):
        self.text = (Path(__file__).resolve().parents[1] / "pklab.html").read_text(encoding="utf-8")

    def test_full_page_gate_hides_the_app_until_the_check_is_done(self):
        body = self.text[self.text.index("<body>"):]
        self.assertTrue(body[len("<body>"):].lstrip().startswith('<div id="majGate"'))
        self.assertIn("Vérification de mise à jour en cours...", body[:800])
        self.assertIn("#majGate { position: fixed; inset: 0; z-index: 10000;", self.text)
        self.assertRegex(self.text, r"\nmajGateLock\(true\);")

    def test_startup_forces_update_and_installs_once_per_version(self):
        body = re.search(r"async function autoUpdate\(\) \{(.*?)\n\}", self.text, re.S)
        self.assertIsNotNone(body)
        body = body.group(1)
        self.assertNotIn("majAutoOn", self.text)
        self.assertNotIn("majSkip", self.text)
        self.assertNotIn('id="majLater"', self.text)
        self.assertIn("d.newer", body)
        self.assertIn("d.light", body)
        self.assertIn("d.canUpdate", body)
        self.assertNotIn("majGateGo", self.text)
        self.assertNotIn("open-update", body)
        self.assertIn("for (;;)", body)
        self.assertLess(body.index("majTries(n + 1)"), body.index("majGateProgress(installUpdate)"))
        self.assertIn("Math.min(60, 5 * 2 ** (n - 1))", body)
        self.assertLess(body.index('fetch("/api/update-ok"'), body.index("checkUpdate(false)"))
        self.assertIn("majGateProgress(installUpdate)", body)
        self.assertIn("whatsNew(d)", body)
        self.assertIn('fetch("/api/update-reloading"', self.text)
        self.assertIn('fetch("/api/check-update", ', self.text)
        self.assertRegex(self.text, r"\nautoUpdate\(\);")
        self.assertNotRegex(self.text, r"\ncheckUpdate\(false\);")


if __name__ == "__main__":
    unittest.main()

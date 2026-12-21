import re
import unittest
from pathlib import Path


class AutoUpdateUiTests(unittest.TestCase):
    def setUp(self):
        self.text = (Path(__file__).resolve().parents[1] / "pklab.html").read_text(encoding="utf-8")

    def test_startup_forces_update_and_installs_once_per_version(self):
        body = re.search(r"async function autoUpdate\(\) \{(.*?)\n\}", self.text, re.S)
        self.assertIsNotNone(body)
        body = body.group(1)
        self.assertNotIn("majAutoOn", self.text)
        self.assertNotIn("majSkip", self.text)
        self.assertNotIn('id="majLater"', self.text)
        self.assertIn("d.newer", body)
        self.assertIn("d.light", body)
        self.assertLess(body.index('classList.add("maj-forced")'), body.index("installUpdate()"))
        self.assertLess(body.index('setItem("pklab.majForced"'), body.index("installUpdate()"))
        self.assertIn('fetch("/api/check-update", ', self.text)
        self.assertRegex(self.text, r'const close = \(\) => \{ if \(!modal\.classList\.contains\("maj-forced"\)\)')
        self.assertIn("#majModal.maj-forced .tm-close { display: none; }", self.text)
        self.assertRegex(self.text, r"\nautoUpdate\(\);")
        self.assertNotRegex(self.text, r"\ncheckUpdate\(false\);")


if __name__ == "__main__":
    unittest.main()

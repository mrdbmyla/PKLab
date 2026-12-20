import re
import unittest
from pathlib import Path


class AutoUpdateUiTests(unittest.TestCase):
    def setUp(self):
        self.text = (Path(__file__).resolve().parents[1] / "pklab.html").read_text(encoding="utf-8")

    def test_startup_installs_verified_update_once_per_version(self):
        body = re.search(r"async function autoUpdate\(\) \{(.*?)\n\}", self.text, re.S)
        self.assertIsNotNone(body)
        body = body.group(1)
        self.assertIn("majAutoOn()", body)
        self.assertIn("d.light", body)
        self.assertIn("d.newer", body)
        self.assertIn('"pklab.majAutoTried"', body)
        self.assertLess(body.index("setItem(\"pklab.majAutoTried\""), body.index("installUpdate()"))
        self.assertRegex(self.text, r"\nautoUpdate\(\);")
        self.assertNotRegex(self.text, r"\ncheckUpdate\(false\);")


if __name__ == "__main__":
    unittest.main()

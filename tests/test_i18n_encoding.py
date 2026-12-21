import re
import unittest
from pathlib import Path

DATA = Path(__file__).resolve().parents[1] / "data"


class I18nEncodingTests(unittest.TestCase):
    def test_ui_translations_have_no_lost_accents(self):
        for lang in ("en", "es"):
            for n, line in enumerate((DATA / f"i18n_{lang}_ui.tsv").read_text(encoding="utf-8").splitlines(), 1):
                with self.subTest(lang=lang, line=n):
                    self.assertNotIn("�", line)
                    self.assertIsNone(re.search(r"[^\W\d_]\?[^\W\d_]", line), line)


if __name__ == "__main__":
    unittest.main()

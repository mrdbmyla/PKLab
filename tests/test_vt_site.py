import datetime
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT if (ROOT / ".github" / "scripts").is_dir() else ROOT / "github"
sys.path.insert(0, str(REPO / ".github" / "scripts"))
import vt_site


class UpdatePagesTests(unittest.TestCase):
    def test_updates_compact_virustotal_buttons_in_all_locales(self):
        pages = {
            "docs/index.html": ("31 Dec 2026", "20 December 2026"),
            "docs/fr/index.html": ("31 déc. 2026", "20 décembre 2026"),
            "docs/es/index.html": ("31 dic. 2026", "20 de diciembre de 2026"),
        }
        sha = "a" * 64
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for rel in pages:
                path = root / rel
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes((REPO / rel).read_bytes())

            changed = vt_site.update_pages(
                str(root), "1.1.0", sha, 72, datetime.date(2026, 12, 31)
            )

            self.assertEqual(set(changed), set(pages))
            for rel, (expected_date, old_date) in pages.items():
                content = (root / rel).read_text(encoding="utf-8")
                self.assertIn(f"/{sha}", content)
                self.assertIn("<strong>0/72</strong>", content)
                self.assertIn("v1.1.0", content)
                self.assertIn(f"{expected_date} · v1.1.0", content)
                self.assertIn("31", content)
                self.assertNotIn("0/66", content)
                self.assertNotIn(old_date, content)
                self.assertNotIn("v1.0.5", content)


if __name__ == "__main__":
    unittest.main()

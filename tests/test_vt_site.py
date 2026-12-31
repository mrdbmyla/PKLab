import datetime
import sys
import tempfile
import unittest
from unittest import mock
from urllib.error import HTTPError
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT if (ROOT / ".github" / "scripts").is_dir() else ROOT / "github"
sys.path.insert(0, str(REPO / ".github" / "scripts"))
import vt_site


class VirusTotalExistingReportTests(unittest.TestCase):
    def test_uses_existing_report_after_upload_conflict(self):
        sha = "a" * 64
        stats = {"malicious": 1, "suspicious": 0, "undetected": 67, "harmless": 0}
        conflict = HTTPError("https://www.virustotal.com/api/v3/files", 409, "Conflict", {}, None)
        report = {"data": {"attributes": {"last_analysis_stats": stats}}}
        with mock.patch.object(vt_site, "upload", side_effect=conflict):
            with mock.patch.object(vt_site, "call", return_value=report) as request:
                self.assertEqual(vt_site.scan_stats("PKLab.exe", "test-key", sha), stats)
        request.assert_called_once_with("GET", f"{vt_site.API}/files/{sha}", "test-key")

    def test_does_not_convert_other_upload_errors_to_existing_report(self):
        error = HTTPError("https://www.virustotal.com/api/v3/files", 503, "Unavailable", {}, None)
        with mock.patch.object(vt_site, "upload", side_effect=error):
            with mock.patch.object(vt_site, "call") as request:
                with self.assertRaises(HTTPError) as raised:
                    vt_site.scan_stats("PKLab.exe", "test-key", "a" * 64)
        self.assertEqual(raised.exception.code, 503)
        request.assert_not_called()


class UpdatePagesTests(unittest.TestCase):
    def test_updates_compact_virustotal_buttons_in_all_locales(self):
        pages = {
            "docs/index.html": (
                "VirusTotal report for PKLab.exe v1.0.5: 0 of 66 antivirus engines flagged it on 20 December 2026.",
                "20 Dec 2026 · v1.0.5",
                "31 Dec 2026",
                "20 December 2026",
            ),
            "docs/fr/index.html": (
                "Rapport VirusTotal de PKLab.exe v1.0.5 : aucun des 66 antivirus ne l’a signalé le 20 décembre 2026.",
                "20 déc. 2026 · v1.0.5",
                "31 déc. 2026",
                "20 décembre 2026",
            ),
            "docs/es/index.html": (
                "Informe de VirusTotal de PKLab.exe v1.0.5: ningún antivirus de 66 lo señaló el 20 de diciembre de 2026.",
                "20 dic. 2026 · v1.0.5",
                "31 dic. 2026",
                "20 de diciembre de 2026",
            ),
        }
        sha = "a" * 64
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for rel, (label, small, _, _) in pages.items():
                path = root / rel
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(
                    f'<a class="btn vt" href="https://www.virustotal.com/gui/file/{"b" * 64}" '
                    f'aria-label="{label}"><span class="vt-status"><strong>0/66</strong>'
                    f"<small>{small}</small></span></a>",
                    encoding="utf-8",
                )

            changed = vt_site.update_pages(
                str(root), "1.1.0", sha, 72, datetime.date(2026, 12, 31)
            )

            self.assertEqual(set(changed), set(pages))
            for rel, (old_label, old_small, expected_date, old_date) in pages.items():
                content = (root / rel).read_text(encoding="utf-8")
                self.assertIn(f"/{sha}", content)
                self.assertIn("<strong>0/72</strong>", content)
                self.assertIn("v1.1.0", content)
                self.assertIn(f"{expected_date} · v1.1.0", content)
                self.assertNotIn("0/66", content)
                self.assertNotIn(old_label, content)
                self.assertNotIn(old_small, content)
                self.assertNotIn(old_date, content)
                self.assertNotIn("v1.0.5", content)


if __name__ == "__main__":
    unittest.main()

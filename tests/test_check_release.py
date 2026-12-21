import hashlib
import json
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import check_release
import updater


class CheckReleaseTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name)
        (self.dir / "PKLab.exe").write_bytes(b"MZ" + bytes(64))
        (self.dir / "PKLab-x86_64.AppImage").write_bytes(b"\x7fELF" + bytes(64))
        for p in (mock.patch.object(updater, "MIN_EXE_SIZE", 8), mock.patch.object(check_release, "exe_version", lambda p: "1.0.8"),
                  mock.patch.object(check_release, "appimage_version", lambda p: "1.0.8")):
            p.start()
            self.addCleanup(p.stop)

    def check(self, notes="- Fixed things"):
        return check_release.check_folder(str(self.dir), "1.0.8", notes)[0]

    def test_complete_release_passes(self):
        self.assertEqual(self.check(), [])

    def test_missing_appimage_is_refused(self):
        (self.dir / "PKLab-x86_64.AppImage").unlink()
        self.assertTrue(any("AppImage absent" in e for e in self.check()))

    def test_wrong_internal_version_is_refused(self):
        with mock.patch.object(check_release, "exe_version", lambda p: "1.0.7"):
            self.assertTrue(any("version interne 1.0.7" in e for e in self.check()))

    def test_bad_zip_and_french_notes_are_refused(self):
        with zipfile.ZipFile(self.dir / "PKLab-maj.zip", "w") as zf:
            zf.writestr("manifest.json", json.dumps({"version": "1.0.8", "files": {"pklab.html": "00"}}))
            zf.writestr("pklab.html", "x")
        errors = self.check("- Corrigé un bug")
        self.assertTrue(any("empreinte fausse pklab.html" in e for e in errors))
        self.assertTrue(any("français" in e for e in errors))

    def test_online_release_must_match_local_files(self):
        good = "sha256:" + hashlib.sha256((self.dir / "PKLab.exe").read_bytes()).hexdigest()
        rel = {"tag_name": "v1.0.8", "body": "- Fixed things",
               "assets": [{"name": "PKLab.exe", "digest": good}, {"name": "PKLab-x86_64.AppImage", "digest": "sha256:" + "0" * 64}]}
        errors = check_release.check_online(str(self.dir), "1.0.8", fetch=lambda url: rel)
        self.assertEqual(errors, ["release en ligne : PKLab-x86_64.AppImage différent du fichier local"])


if __name__ == "__main__":
    unittest.main()

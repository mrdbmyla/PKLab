import hashlib
import io
import json
import os
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import paths
import updater


def build_zip(files, version="9.9.9"):
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as zf:
        manifest = {"version": version, "min_exe": "0.0.1",
                    "files": {rel: hashlib.sha256(data).hexdigest() for rel, data in files.items()}}
        zf.writestr("manifest.json", json.dumps(manifest))
        for rel, data in files.items():
            zf.writestr(rel, data)
    return buffer.getvalue()


class LightUpdateSafetyTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.base = Path(directory.name)
        (self.base / "data").mkdir()
        (self.base / "pklab.html").write_bytes(b"old html")
        (self.base / "data" / "a.json").write_bytes(b"old data")
        (self.base / "data" / "gone.json").write_bytes(b"old removed")
        self.maj = self.base / "maj_installee.json"
        self.maj.write_text(json.dumps({"version": "1.0.0", "files": ["pklab.html", "data/a.json", "data/gone.json"]}))
        for name, value in (("UPDATABLE", True), ("BASE_DIR", str(self.base)), ("MAJ_FILE", str(self.maj))):
            patcher = mock.patch.object(paths, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def run_update(self, files):
        data = build_zip(files)
        with mock.patch("urllib.request.urlopen", return_value=io.BytesIO(data)):
            return updater.apply_light_update("https://example.invalid/u.zip", "sha256:" + hashlib.sha256(data).hexdigest(), "9.9.9")

    def test_missing_or_invalid_digest_stops_before_download(self):
        before = self.snapshot()
        for digest in ("", None, "sha1:abc", "sha256:", "sha256:" + "x" * 64):
            with self.subTest(digest=digest), mock.patch("urllib.request.urlopen") as download:
                result = updater.apply_light_update("https://example.invalid/u.zip", digest, "9.9.9")
                download.assert_not_called()
                self.assertFalse(result["ok"])
                self.assertIn("empreinte", result["error"].lower())
                self.assertEqual(self.snapshot(), before)

    def test_wrong_digest_prevents_install(self):
        before = self.snapshot()
        with mock.patch("urllib.request.urlopen", return_value=io.BytesIO(build_zip({"pklab.html": b"new"}))):
            result = updater.apply_light_update("https://example.invalid/u.zip", "sha256:" + "0" * 64, "9.9.9")
        self.assertFalse(result["ok"])
        self.assertEqual(self.snapshot(), before)

    def snapshot(self):
        return {str(p.relative_to(self.base)).replace("\\", "/"): p.read_bytes()
                for p in self.base.rglob("*") if p.is_file()}

    def test_failed_second_replacement_restores_every_original_file(self):
        before = self.snapshot()
        real_replace = os.replace
        moved = []

        def flaky_replace(src, dst):
            if "_maj_tmp" in str(src):
                moved.append(src)
                if len(moved) == 2:
                    raise OSError("disk full")
            return real_replace(src, dst)

        with mock.patch("os.replace", side_effect=flaky_replace):
            result = self.run_update({"pklab.html": b"new html", "data/a.json": b"new data", "data/new.json": b"new"})
        self.assertFalse(result["ok"])
        self.assertEqual(len(moved), 2)
        self.assertEqual(self.snapshot(), before)

    def test_successful_update_replaces_files_and_removes_obsolete_ones(self):
        result = self.run_update({"pklab.html": b"new html", "data/a.json": b"new data"})
        self.assertTrue(result["ok"])
        self.assertEqual((self.base / "pklab.html").read_bytes(), b"new html")
        self.assertEqual((self.base / "data" / "a.json").read_bytes(), b"new data")
        self.assertFalse((self.base / "data" / "gone.json").exists())
        self.assertEqual(json.loads(self.maj.read_text())["files"], ["data/a.json", "pklab.html"])
        self.assertEqual(sorted(p.name for p in self.base.iterdir()), ["data", "maj_installee.json", "pklab.html"])

    def test_backup_left_by_interrupted_update_is_restored(self):
        (self.base / "_maj_bak").mkdir()
        (self.base / "_maj_bak" / "pklab.html").write_bytes(b"old html")
        (self.base / "pklab.html").write_bytes(b"half written")
        real_replace = os.replace

        def failing_replace(src, dst):
            if "_maj_tmp" in str(src):
                raise OSError("disk full")
            return real_replace(src, dst)

        with mock.patch("os.replace", side_effect=failing_replace):
            result = self.run_update({"pklab.html": b"new html"})
        self.assertFalse(result["ok"])
        self.assertEqual((self.base / "pklab.html").read_bytes(), b"old html")
        self.assertFalse((self.base / "_maj_bak").exists())

    def test_locked_backup_does_not_undo_success_on_restart_or_next_update(self):
        replace = os.replace

        def locked(src, dst):
            if Path(src).name == "_maj_bak":
                raise PermissionError("locked")
            return replace(src, dst)

        for restart in (True, False):
            with self.subTest(restart=restart), mock.patch("os.replace", side_effect=locked):
                installed = b"installed" if restart else b"installed twice"
                with self.assertLogs("updater", level="WARNING"):
                    result = self.run_update({"pklab.html": installed})
                self.assertTrue(result["ok"])
                if restart:
                    self.assertFalse(updater.recover())
                else:
                    with mock.patch("os.fsync", side_effect=OSError):
                        self.assertFalse(self.run_update({"pklab.html": b"next"})["ok"])
                self.assertEqual((self.base / "pklab.html").read_bytes(), installed)
                self.assertEqual(json.loads(self.maj.read_text())["version"], "9.9.9")
                self.assertFalse((self.base / "_maj_bak").exists())

    def test_failed_commit_and_marker_roll_back_all_files(self):
        before = self.snapshot()
        replace, mkdir = os.replace, os.mkdir

        def locked(src, dst):
            if Path(src).name == "_maj_bak":
                raise PermissionError("locked")
            return replace(src, dst)

        def full(path, *args, **kwargs):
            if Path(path).name == "_maj_valide":
                raise OSError("full")
            return mkdir(path, *args, **kwargs)

        with mock.patch("os.replace", side_effect=locked), mock.patch("os.mkdir", side_effect=full):
            with self.assertLogs("updater", level="WARNING"):
                result = self.run_update({"pklab.html": b"installed", "data/new.json": b"new"})
        self.assertFalse(result["ok"])
        self.assertEqual(self.snapshot(), before)

    def test_recover_restores_backup_left_by_a_killed_update(self):
        (self.base / "_maj_bak" / "data").mkdir(parents=True)
        (self.base / "_maj_bak" / "pklab.html").write_bytes(b"old html")
        (self.base / "_maj_bak" / "data" / "a.json").write_bytes(b"old data")
        (self.base / "pklab.html").write_bytes(b"new html")
        (self.base / "data" / "a.json").unlink()
        (self.base / "_maj_tmp").mkdir()
        self.assertTrue(updater.recover())
        self.assertEqual((self.base / "pklab.html").read_bytes(), b"old html")
        self.assertEqual((self.base / "data" / "a.json").read_bytes(), b"old data")
        self.assertFalse((self.base / "_maj_bak").exists())
        self.assertFalse((self.base / "_maj_tmp").exists())

    def test_recover_without_backup_changes_nothing(self):
        before = self.snapshot()
        self.assertFalse(updater.recover())
        self.assertEqual(self.snapshot(), before)

    def test_app_recovers_before_serving_the_interface(self):
        import ast
        tree = ast.parse((Path(__file__).resolve().parents[1] / "app" / "app.py").read_bytes())
        main = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "main")
        lines = {}
        for node in ast.walk(main):
            if isinstance(node, ast.Call):
                name = getattr(node.func, "attr", None) or getattr(node.func, "id", None)
                lines.setdefault(name, node.lineno)
                for kw in node.keywords:
                    if kw.arg == "target" and getattr(kw.value, "id", None) == "run_server":
                        lines.setdefault("run_server", node.lineno)
        self.assertIn("recover", lines)
        self.assertLess(lines["recover"], lines["run_server"])

    def test_unexpected_install_record_does_not_break_update(self):
        self.maj.write_text("[]")
        result = self.run_update({"pklab.html": b"new html"})
        self.assertTrue(result["ok"])
        self.assertEqual((self.base / "pklab.html").read_bytes(), b"new html")

    def test_concurrent_update_is_refused(self):
        with updater._LOCK:
            result = self.run_update({"pklab.html": b"new html"})
        self.assertFalse(result["ok"])
        self.assertEqual((self.base / "pklab.html").read_bytes(), b"old html")


class ExeUpdateSafetyTests(unittest.TestCase):
    def test_new_exe_is_synced_to_disk_before_it_replaces_the_old_one(self):
        with tempfile.TemporaryDirectory() as directory:
            exe = Path(directory) / "PKLab.exe"
            exe.write_bytes(b"MZ old")
            body = b"MZ" + bytes(4096)
            events = []
            real_fsync, real_replace = os.fsync, os.replace

            def fsync(fd):
                events.append("fsync")
                return real_fsync(fd)

            def replace(src, dst):
                events.append(("replace", Path(src).name, Path(dst).name))
                return real_replace(src, dst)

            with mock.patch.object(paths, "UPDATABLE", True), mock.patch.object(updater, "MIN_EXE_SIZE", 1), \
                    mock.patch.object(sys, "executable", str(exe)), \
                    mock.patch("urllib.request.urlopen", return_value=io.BytesIO(body)), \
                    mock.patch("os.fsync", side_effect=fsync), mock.patch("os.replace", side_effect=replace):
                result = updater.apply_exe_update("https://example.invalid/PKLab.exe",
                                                  "sha256:" + hashlib.sha256(body).hexdigest())
            self.assertTrue(result["ok"], result)
            self.assertEqual(exe.read_bytes(), body)
            self.assertIn("fsync", events)
            self.assertLess(events.index("fsync"), events.index(("replace", "PKLab.exe.new", "PKLab.exe")))


if __name__ == "__main__":
    unittest.main()

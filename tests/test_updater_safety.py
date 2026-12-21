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
        remove, unlink, scandir = os.remove, os.unlink, os.scandir

        class Listing:
            def __init__(self, entries):
                self.entries = iter(entries)

            def __iter__(self):
                return self

            def __next__(self):
                return next(self.entries)

            def close(self):
                pass

            def __enter__(self):
                return self

            def __exit__(self, *error):
                return False

        def insertion_order(path="."):
            with scandir(path) as entries:
                return Listing(sorted(entries, key=lambda entry: entry.name != updater.NEW_LIST))

        def locked(real):
            def inner(path, *args, **kwargs):
                if Path(path).parent.name == "_maj_bak" and Path(path).name == "pklab.html":
                    raise PermissionError("locked")
                return real(path, *args, **kwargs)
            return inner

        for restart in (True, False):
            with self.subTest(restart=restart):
                installed = b"installed" if restart else b"installed twice"
                with mock.patch("os.remove", locked(remove)), mock.patch("os.unlink", locked(unlink)), \
                        mock.patch("os.scandir", insertion_order), self.assertLogs("updater", level="WARNING"):
                    result = self.run_update({"pklab.html": installed, "data/new.json": b"new"})
                self.assertTrue(result["ok"])
                self.assertTrue((self.base / "_maj_bak").exists())
                if restart:
                    self.assertFalse(updater.recover())
                else:
                    with mock.patch("os.fsync", side_effect=OSError):
                        self.assertFalse(self.run_update({"pklab.html": b"next"})["ok"])
                self.assertEqual((self.base / "pklab.html").read_bytes(), installed)
                self.assertEqual((self.base / "data" / "new.json").read_bytes(), b"new")
                self.assertEqual(json.loads(self.maj.read_text())["version"], "9.9.9")
                self.assertFalse((self.base / "_maj_bak").exists())

    def test_leftovers_of_the_previous_updater_are_resolved(self):
        installed = json.dumps({"version": "9.9.9", "files": ["pklab.html"]})
        for marker, old_record, restored in ((True, False, False), (False, True, False), (False, False, True)):
            with self.subTest(marker=marker, old_record=old_record):
                (self.base / "pklab.html").write_bytes(b"new html")
                self.maj.write_text(installed)
                (self.base / "_maj_bak").mkdir()
                (self.base / "_maj_bak" / "pklab.html").write_bytes(b"old html")
                if old_record:
                    (self.base / "_maj_bak" / "maj_installee.json").write_text("{}")
                if marker:
                    (self.base / "_maj_valide").mkdir()
                self.assertEqual(updater.recover(), restored)
                self.assertEqual((self.base / "pklab.html").read_bytes(), b"old html" if restored else b"new html")
                self.assertFalse((self.base / "_maj_bak").exists())
                self.assertFalse((self.base / "_maj_valide").exists())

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

    def test_recover_removes_files_placed_by_the_previous_updater(self):
        before = self.snapshot()
        tmp, bak = self.base / "_maj_tmp", self.base / "_maj_bak"
        (tmp / "data").mkdir(parents=True)
        (tmp / "maj.json").write_text(json.dumps({"version": "9.9.9", "files": [
            "data/a.json", "data/new.json", "pklab.html", "../escape.txt", "C:/abs.txt"]}))
        (self.base.parent / "escape.txt").write_bytes(b"outside")
        self.addCleanup((self.base.parent / "escape.txt").unlink)
        (bak / "data").mkdir(parents=True)
        for rel in ("pklab.html", "data/a.json", "data/gone.json", "maj_installee.json"):
            os.replace(self.base / rel, bak / rel)
        (self.base / "pklab.html").write_bytes(b"new html")
        (self.base / "data" / "new.json").write_bytes(b"new")
        (tmp / "data" / "a.json").write_bytes(b"new data")
        self.assertTrue(updater.recover())
        self.assertEqual(self.snapshot(), before)
        self.assertEqual((self.base.parent / "escape.txt").read_bytes(), b"outside")

    def test_recover_keeps_originals_not_yet_backed_up_by_the_previous_updater(self):
        before = self.snapshot()
        tmp, bak = self.base / "_maj_tmp", self.base / "_maj_bak"
        (tmp / "data").mkdir(parents=True)
        (tmp / "maj.json").write_text(json.dumps({"version": "9.9.9", "files": ["data/a.json", "pklab.html"]}))
        (tmp / "data" / "a.json").write_bytes(b"new data")
        (tmp / "pklab.html").write_bytes(b"new html")
        (bak / "data").mkdir(parents=True)
        os.replace(self.base / "data" / "gone.json", bak / "data" / "gone.json")
        self.assertTrue(updater.recover())
        self.assertEqual(self.snapshot(), before)

    def test_restored_originals_survive_an_empty_backup_left_with_the_temporary_folder(self):
        before = self.snapshot()
        (self.base / "_maj_tmp").mkdir()
        (self.base / "_maj_tmp" / "maj.json").write_text(json.dumps({"files": ["data/a.json", "pklab.html"]}))
        (self.base / "_maj_bak").mkdir()
        updater.recover()
        self.assertEqual(self.snapshot(), before)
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

    def test_release_zip_without_digest_is_ignored(self):
        import ast
        source = Path(__file__).resolve().parents[1] / "app" / "app.py"
        tree = ast.parse(source.read_bytes())
        node = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "check_update")
        info = {}
        namespace = {"UPDATE_REPO": "o/r", "UPDATE_INFO": info, "APP_VERSION": "1.0.0", "json": json,
                     "updater": updater, "paths": paths}
        exec(compile(ast.Module(body=[node], type_ignores=[]), str(source), "exec"), namespace)
        base = "https://github.com/o/r/releases/download/v2.0.0/"
        exe = {"name": updater.EXE_NAME, "browser_download_url": base + updater.EXE_NAME, "digest": "sha256:" + "a" * 64}
        for assets, light in (([{"name": updater.ZIP_NAME, "browser_download_url": base + updater.ZIP_NAME}], False),
                              ([{"name": updater.ZIP_NAME, "browser_download_url": base + updater.ZIP_NAME,
                                 "digest": "sha1:abc"}, exe], True)):
            body = json.dumps({"tag_name": "v2.0.0", "assets": assets}).encode()
            with self.subTest(assets=len(assets)), mock.patch("urllib.request.urlopen", return_value=io.BytesIO(body)):
                result = namespace["check_update"]()
                self.assertIsNone(info["zip"])
                self.assertEqual(result["light"], light)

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


class Crash(BaseException):
    pass


class LightUpdateCrashTests(unittest.TestCase):
    NEW = {"pklab.html": b"new html", "data/a.json": b"new data", "data/new.json": b"new"}

    def setup(self, fresh):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        base = Path(directory.name)
        (base / "data").mkdir()
        if not fresh:
            (base / "pklab.html").write_bytes(b"old html")
            (base / "data" / "a.json").write_bytes(b"old data")
            (base / "data" / "gone.json").write_bytes(b"old removed")
            (base / "maj_installee.json").write_text(
                json.dumps({"version": "1.0.0", "files": ["pklab.html", "data/a.json", "data/gone.json"]}))
        return base

    @staticmethod
    def snapshot(base):
        out = {}
        for path in base.rglob("*"):
            rel = str(path.relative_to(base)).replace("\\", "/")
            if path.is_file():
                out[rel] = path.read_bytes()
            elif rel.startswith("_maj"):
                out[rel + "/"] = b""
        return out

    def state(self, base, old):
        now = self.snapshot(base)
        if now == old:
            return "old"
        maj = now.pop("maj_installee.json", None)
        if maj and json.loads(maj)["version"] == "9.9.9" and now == self.NEW:
            return "new"
        return now

    def run_injected(self, fresh, crash, target):
        base = self.setup(fresh)
        old = self.snapshot(base)
        count, dead = [0], [False]
        real = {name: getattr(os, name) for name in ("replace", "mkdir", "rmdir", "unlink", "remove", "fsync")}
        real_open = open

        def wrap(name, fn):
            def inner(*args, **kwargs):
                if name == "open":
                    mode = args[1] if len(args) > 1 else kwargs.get("mode", "r")
                    if not str(args[0]).startswith(str(base)) or "r" in mode and "+" not in mode:
                        return fn(*args, **kwargs)
                if dead[0]:
                    raise Crash()
                count[0] += 1
                if count[0] == target:
                    if crash:
                        dead[0] = True
                        raise Crash()
                    raise PermissionError("injected " + name)
                return fn(*args, **kwargs)
            return inner

        data = build_zip(self.NEW)
        patches = [mock.patch.object(paths, "UPDATABLE", True), mock.patch.object(paths, "BASE_DIR", str(base)),
                   mock.patch.object(paths, "MAJ_FILE", str(base / "maj_installee.json"))]
        for patcher in patches:
            patcher.start()
            self.addCleanup(patcher.stop)
        injected = [mock.patch("os." + name, wrap(name, fn)) for name, fn in real.items()]
        injected.append(mock.patch("builtins.open", wrap("open", real_open)))
        result = None
        with mock.patch("urllib.request.urlopen", return_value=io.BytesIO(data)):
            for patcher in injected:
                patcher.start()
            try:
                result = updater.apply_light_update("https://example.invalid/u.zip",
                                                    "sha256:" + hashlib.sha256(data).hexdigest(), "9.9.9")
            except Crash:
                result = None
            finally:
                for patcher in injected:
                    patcher.stop()
        if updater._LOCK.locked():
            updater._LOCK.release()
        updater.recover()
        first = self.state(base, old)
        updater.recover()
        return count[0], result, first, self.state(base, old)

    def test_every_failure_or_crash_point_ends_old_or_new_without_residue(self):
        for fresh in (False, True):
            for crash in (False, True):
                target = 1
                while True:
                    total, result, first, second = self.run_injected(fresh, crash, target)
                    if target > total:
                        self.assertEqual(result, {"ok": True, "version": "9.9.9"})
                        self.assertEqual(first, "new")
                        break
                    with self.subTest(fresh=fresh, crash=crash, op=target):
                        self.assertIn(first, ("old", "new"))
                        self.assertEqual(second, first)
                        if result and result.get("ok"):
                            self.assertEqual(first, "new")
                        if result and not result.get("ok"):
                            self.assertEqual(first, "old")
                    target += 1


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

    def appimage_update(self, body):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        image = Path(directory.name) / "PKLab-x86_64.AppImage"
        image.write_bytes(b"\x7fELF old")
        with mock.patch.object(paths, "UPDATABLE", False), mock.patch.object(paths, "APPIMAGE", str(image)), \
                mock.patch.object(updater, "MIN_EXE_SIZE", 1), mock.patch("urllib.request.urlopen", return_value=io.BytesIO(body)):
            result = updater.apply_exe_update("https://example.invalid/PKLab-x86_64.AppImage", "sha256:" + hashlib.sha256(body).hexdigest())
        return image, result

    def test_appimage_replaces_itself_and_stays_executable(self):
        body = b"\x7fELF" + bytes(4096)
        image, result = self.appimage_update(body)
        self.assertTrue(result["ok"], result)
        self.assertEqual(image.read_bytes(), body)
        self.assertFalse(Path(str(image) + ".new").exists())
        if os.name != "nt":
            self.assertTrue(os.stat(image).st_mode & 0o111)

    def test_appimage_refuses_a_windows_exe(self):
        image, result = self.appimage_update(b"MZ" + bytes(4096))
        self.assertFalse(result["ok"])
        self.assertEqual(image.read_bytes(), b"\x7fELF old")

    def test_appimage_restart_relaunches_the_appimage_with_a_clean_environment(self):
        env = {"APPIMAGE": "/x/P.AppImage", "APPDIR": "/tmp/.mount_x", "PKLAB_RES_DIR": "/tmp/.mount_x/usr/share/pklab", "HOME": "/h"}
        with mock.patch.object(paths, "APPIMAGE", "/x/P.AppImage"), mock.patch.dict(os.environ, env, clear=True):
            cmd, new_env = updater.restart_command()
        self.assertEqual(cmd, ["/x/P.AppImage", "--wait-pid", str(os.getpid())])
        self.assertEqual(new_env.get("HOME"), "/h")
        for key in ("APPIMAGE", "APPDIR", "PKLAB_RES_DIR"):
            self.assertNotIn(key, new_env)


if __name__ == "__main__":
    unittest.main()

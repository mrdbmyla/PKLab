import io
import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import paths
import updater


class FakeProc:
    def __init__(self, codes):
        self.codes = list(codes)
        self.killed = False

    def poll(self):
        return self.codes.pop(0) if len(self.codes) > 1 else self.codes[0]


class GuardTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name)
        self.exe = self.dir / "PKLab.exe"
        self.old = self.dir / "PKLab.exe.old"
        self.exe.write_bytes(b"MZ new")
        self.old.write_bytes(b"MZ old")
        self.launched = []
        self.clock = [1000.0]
        for patch in (mock.patch.object(paths, "BASE_DIR", str(self.dir)), mock.patch.object(paths, "APPIMAGE", ""),
                      mock.patch.object(paths, "FROZEN", True), mock.patch.object(sys, "executable", str(self.old))):
            patch.start()
            self.addCleanup(patch.stop)

    def guard(self, proc, on_tick=None):
        def popen(cmd, **kw):
            self.launched.append(cmd)
            return proc

        def sleep(seconds):
            self.clock[0] += seconds
            if on_tick:
                on_tick()

        updater.run_guard(4242, "1.0.8", popen=popen, sleep=sleep, clock=lambda: self.clock[0],
                          kill=lambda p: setattr(p, "killed", True), wait_pid=lambda pid: None)

    def assertRolledBack(self):
        self.assertEqual(self.exe.read_bytes(), b"MZ old")
        self.assertEqual(updater.rejected_version(), "1.0.8")
        self.assertEqual(self.launched, [[str(self.exe)], [str(self.exe)]])
        self.assertFalse(updater.guard_active())

    def test_new_version_crash_restores_the_old_one(self):
        self.guard(FakeProc([None, None, 1]))
        self.assertRolledBack()

    def test_new_version_that_never_confirms_is_killed_and_rolled_back(self):
        proc = FakeProc([None])
        self.guard(proc)
        self.assertTrue(proc.killed)
        self.assertRolledBack()

    def test_confirmed_start_keeps_the_new_version(self):
        proc = FakeProc([None])
        self.guard(proc, on_tick=lambda: updater.confirm_started(cleanup=False) if self.clock[0] > 1005 else None)
        self.assertEqual(self.exe.read_bytes(), b"MZ new")
        self.assertEqual(updater.rejected_version(), "")
        self.assertEqual(self.launched, [[str(self.exe)]])
        self.assertFalse(proc.killed)
        self.assertFalse(updater.guard_active())

    def test_player_closing_the_window_is_not_a_failure(self):
        self.guard(FakeProc([None, 0]))
        self.assertEqual(self.exe.read_bytes(), b"MZ new")
        self.assertEqual(updater.rejected_version(), "")

    def test_old_file_is_kept_while_the_guard_runs(self):
        updater._write_json(updater._state("maj_garde.json"), {"t": __import__("time").time(), "version": "1.0.8"})
        with mock.patch.object(sys, "executable", str(self.exe)):
            updater.cleanup_old_exe()
        self.assertTrue(self.old.exists())

    def test_guard_refuses_to_run_from_a_normal_file(self):
        with mock.patch.object(sys, "executable", str(self.exe)):
            self.guard(FakeProc([1]))
        self.assertEqual(self.launched, [])
        self.assertEqual(self.exe.read_bytes(), b"MZ new")

    def test_download_progress_is_reported(self):
        body = b"MZ" + bytes(4096)
        seen = []

        class Resp(io.BytesIO):
            headers = {"Content-Length": str(len(body))}

            def read(self, n=-1):
                seen.append(dict(updater.PROGRESS))
                return super().read(1024)

        with mock.patch.object(sys, "executable", str(self.exe)), mock.patch.object(paths, "UPDATABLE", True), \
                mock.patch.object(updater, "MIN_EXE_SIZE", 1), mock.patch("urllib.request.urlopen", return_value=Resp(body)):
            r = updater.apply_exe_update("https://example.invalid/PKLab.exe", "sha256:" + hashlib.sha256(body).hexdigest())
        self.assertTrue(r["ok"], r)
        self.assertEqual(seen[0]["total"], len(body))
        self.assertTrue(any(0 < s["done"] < len(body) for s in seen))
        self.assertEqual(json.loads(json.dumps(updater.PROGRESS))["done"], len(body))


if __name__ == "__main__":
    unittest.main()

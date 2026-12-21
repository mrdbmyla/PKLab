import ast
import unittest
from pathlib import Path
from types import SimpleNamespace

APP = Path(__file__).resolve().parents[1] / "app" / "app.py"
NAMES = {"apply_update", "_restart_after_update", "_game_busy"}


class Proc:
    def __init__(self, alive):
        self.alive = alive

    def poll(self):
        return None if self.alive else 0


def load(**extra):
    nodes = [n for n in ast.parse(APP.read_bytes()).body if isinstance(n, ast.FunctionDef) and n.name in NAMES]
    events = []
    ns = {
        "APP_VERSION": "1.0.6", "UPDATE_INFO": {}, "STATE": None, "CURRENT_EMULATOR_PROC": None, "_COOP_HUNT": None,
        "shiny4": SimpleNamespace(active=lambda: False), "paths": SimpleNamespace(APPIMAGE=""),
        "threading": SimpleNamespace(Thread=lambda target, daemon: SimpleNamespace(start=lambda: events.append("thread"))),
        "events": events,
    }
    ns.update(extra)
    exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
    return ns


class UpdateRestartTests(unittest.TestCase):
    def test_light_update_reloads_the_page_without_restarting(self):
        updater = SimpleNamespace(apply_light_update=lambda url, digest, version: {"ok": True, "version": "1.0.8"})
        ns = load(updater=updater)
        ns["UPDATE_INFO"].update(zip={"url": "u", "digest": "sha256:x", "version": "1.0.8"}, exe=None)
        r = ns["apply_update"]()
        self.assertTrue(r["ok"] and r["reload"])
        self.assertFalse(r.get("restart"))
        self.assertEqual(ns["events"], [])
        self.assertEqual(ns["APP_VERSION"], "1.0.8")

    def test_exe_update_waits_for_the_game_to_close(self):
        updater = SimpleNamespace(apply_light_update=lambda *a: {"ok": False, "needExe": True},
                                  apply_exe_update=lambda url, digest: {"ok": True, "exe": True})
        ns = load(updater=updater, CURRENT_EMULATOR_PROC=Proc(True))
        ns["UPDATE_INFO"].update(zip={"url": "u", "digest": "d", "version": "1.0.8"}, exe={"url": "e", "digest": "d", "version": "1.0.8"})
        r = ns["apply_update"]()
        self.assertTrue(r["restart"] and r["deferred"])
        self.assertEqual(ns["events"], ["thread"])

    def test_appimage_install_downloads_the_appimage_asset(self):
        got = []
        updater = SimpleNamespace(apply_light_update=lambda *a: {"ok": False, "needExe": True},
                                  apply_exe_update=lambda url, digest: got.append(url) or {"ok": True, "exe": True})
        ns = load(updater=updater, paths=SimpleNamespace(APPIMAGE="/home/a/PKLab-x86_64.AppImage"))
        ns["UPDATE_INFO"].update(zip={"url": "z", "digest": "d", "version": "1.0.8"}, exe={"url": "e", "digest": "d", "version": "1.0.8"},
                                 appimage={"url": "a", "digest": "d", "version": "1.0.8"})
        r = ns["apply_update"]()
        self.assertTrue(r["ok"] and r["restart"])
        self.assertEqual(got, ["a"])

    def test_restart_starts_only_once_no_game_is_running(self):
        proc = Proc(True)
        log = []

        def sleep(seconds):
            log.append(("sleep", seconds))
            if len(log) == 3:
                proc.alive = False

        class Exit(Exception):
            pass

        def exit_(code):
            raise Exit

        ns = load(CURRENT_EMULATOR_PROC=proc,
                  time=SimpleNamespace(sleep=sleep),
                  updater=SimpleNamespace(restart_command=lambda: (["exe"], {})),
                  subprocess=SimpleNamespace(Popen=lambda *a, **k: log.append(("popen", proc.alive))),
                  osdep=SimpleNamespace(DETACHED=0), IS_WIN=True,
                  stop_emulator=lambda: log.append(("stop",)),
                  os=SimpleNamespace(_exit=exit_))
        with self.assertRaises(Exit):
            ns["_restart_after_update"]()
        self.assertIn(("popen", False), log)
        self.assertNotIn(("popen", True), log)


if __name__ == "__main__":
    unittest.main()

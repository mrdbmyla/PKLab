import ast
import hashlib
import os
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import save_fixtures as F
import save_repair as R

APP = Path(__file__).resolve().parents[1] / "app" / "app.py"


def corrupt_gen5():
    raw = F.make_gen5("BW")
    raw[0x3400 + 0x20] ^= 0xFF
    return bytes(raw)


class RepairFileTests(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.path = os.path.join(self.dir.name, "Noire.sav")
        Path(self.path).write_bytes(corrupt_gen5())

    def tearDown(self):
        self.dir.cleanup()

    def test_diagnose_file_reports_sha256(self):
        rep = R.diagnose_file(self.path, "POKEMON B")
        self.assertEqual(rep["sha256"], hashlib.sha256(Path(self.path).read_bytes()).hexdigest())
        self.assertEqual(rep["state"], "reparable")

    def test_stale_diagnosis_is_refused(self):
        before = Path(self.path).read_bytes()
        with self.assertRaises(ValueError):
            R.repair_file(self.path, "0" * 64, ["g5_restore_4"], "POKEMON B")
        self.assertEqual(Path(self.path).read_bytes(), before)
        self.assertEqual(os.listdir(self.dir.name), ["Noire.sav"])

    def test_repair_writes_unique_backup_and_keeps_bak(self):
        before = Path(self.path).read_bytes()
        Path(self.path + ".bak").write_bytes(b"original-bak")
        sha = R.diagnose_file(self.path, "POKEMON B")["sha256"]
        res = R.repair_file(self.path, sha, ["g5_restore_4"], "POKEMON B", now=1_700_000_000)
        self.assertTrue(res["changed"])
        self.assertEqual(res["report"]["state"], "ok")
        self.assertEqual(Path(res["backup"]).read_bytes(), before)
        self.assertIn(".avant_reparation-", os.path.basename(res["backup"]))
        self.assertEqual(Path(self.path + ".bak").read_bytes(), b"original-bak")
        self.assertEqual(res["sha256"], hashlib.sha256(Path(self.path).read_bytes()).hexdigest())
        Path(self.path).write_bytes(before)
        res2 = R.repair_file(self.path, sha, ["g5_restore_4"], "POKEMON B", now=1_700_000_000)
        self.assertNotEqual(res2["backup"], res["backup"])
        self.assertEqual(Path(res["backup"]).read_bytes(), before)

    def test_missing_bak_is_created_from_original(self):
        before = Path(self.path).read_bytes()
        sha = R.diagnose_file(self.path, "POKEMON B")["sha256"]
        R.repair_file(self.path, sha, ["g5_restore_4"], "POKEMON B")
        self.assertEqual(Path(self.path + ".bak").read_bytes(), before)

    def test_failed_replace_keeps_original(self):
        before = Path(self.path).read_bytes()
        sha = R.diagnose_file(self.path, "POKEMON B")["sha256"]
        with patch.object(os, "replace", side_effect=OSError("injected")):
            with self.assertRaises(OSError):
                R.repair_file(self.path, sha, ["g5_restore_4"], "POKEMON B")
        self.assertEqual(Path(self.path).read_bytes(), before)
        self.assertFalse([n for n in os.listdir(self.dir.name) if n.startswith(".pklab-")])

    def test_concurrent_write_after_backup_is_never_overwritten(self):
        sha = R.diagnose_file(self.path, "POKEMON B")["sha256"]
        real = R._write_backup
        emulator = b"E" * len(Path(self.path).read_bytes())

        def backup_then_emulator_writes(path, raw, now=None):
            out = real(path, raw, now)
            Path(path).write_bytes(emulator)
            return out

        with patch.object(R, "_write_backup", backup_then_emulator_writes):
            with self.assertRaises(ValueError):
                R.repair_file(self.path, sha, ["g5_restore_4"], "POKEMON B")
        self.assertEqual(Path(self.path).read_bytes(), emulator)
        self.assertFalse([n for n in os.listdir(self.dir.name) if n.startswith(".pklab-")])

    def test_no_fix_chosen_is_refused(self):
        sha = R.diagnose_file(self.path, "POKEMON B")["sha256"]
        with self.assertRaises(ValueError):
            R.repair_file(self.path, sha, [], "POKEMON B")


NAMES = {"_save_identity", "_battery_save_path", "_save_editor_mutation", "_repair_context", "save_diagnose",
         "save_repair_request"}


class Proc:
    def __init__(self, alive):
        self.alive = alive

    def poll(self):
        return None if self.alive else 0


class EditorStub:
    def __getattr__(self, name):
        return getattr(F.SE, name)

    def dex(self, sv):
        return {"seen": [], "caught": [], "max": 649}

    def bag(self, sv):
        return []


def load_app(path, running=False, emulators=False):
    import threading
    nodes = [n for n in ast.parse(APP.read_bytes()).body if isinstance(n, ast.FunctionDef) and n.name in NAMES]
    events = []
    ns = {
        "_emulators_running": lambda: emulators,
        "os": os, "threading": threading, "save_repair": R, "save_editor": F.SE,
        "_SAVE_LAUNCH_LOCK": threading.Lock(), "CURRENT_EMULATOR_PROC": Proc(True) if running else None,
        "CURRENT_ENGINE_KEY": "melonds", "CURRENT_ROM_PATH": os.path.splitext(path)[0] + ".nds",
        "_TRADE_FILES": SimpleNamespace(pending=lambda p: False), "_record_save_edit": events.append,
        "_log_ignored": lambda: None, "_allowed_save": lambda p: p == path,
        "_save_rom": lambda p: (None, "Noire", "POKEMON B"), "events": events,
    }
    exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
    return ns


class AppRepairApiTests(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.path = os.path.join(self.dir.name, "Noire.sav")
        Path(self.path).write_bytes(corrupt_gen5())

    def tearDown(self):
        self.dir.cleanup()

    def test_diagnose_flags_missing_rom_and_returns_sha(self):
        ns = load_app(self.path)
        r = ns["save_diagnose"]({"path": self.path})
        self.assertTrue(r["ok"])
        self.assertEqual(r["sha256"], r["report"]["sha256"])
        self.assertIn("rom", [i["id"] for i in r["report"]["structure"]])
        self.assertFalse(ns["save_diagnose"]({"path": self.path + "x"})["ok"])

    def test_repair_goes_through_running_game_guard(self):
        ns = load_app(self.path, running=True)
        before = Path(self.path).read_bytes()
        sha = ns["save_diagnose"]({"path": self.path})["sha256"]
        r = ns["_save_editor_mutation"](ns["save_repair_request"],
                                        {"path": self.path, "sha256": sha, "fixes": ["g5_restore_4"]})
        self.assertFalse(r["ok"])
        self.assertIn("Quitte", r["error"])
        self.assertEqual(Path(self.path).read_bytes(), before)

    def test_repair_writes_backup_and_records_edit(self):
        ns = load_app(self.path)
        sha = ns["save_diagnose"]({"path": self.path})["sha256"]
        r = ns["_save_editor_mutation"](ns["save_repair_request"],
                                        {"path": self.path, "sha256": sha, "fixes": ["g5_restore_4"]})
        self.assertTrue(r["ok"], r)
        self.assertTrue(r["changed"])
        self.assertTrue(os.path.isfile(os.path.join(self.dir.name, r["backup"])))
        self.assertEqual(r["report"]["state"], "ok")
        self.assertEqual(ns["events"], [self.path])

    def test_any_running_emulator_refuses_repair(self):
        ns = load_app(self.path, emulators=True)
        before = Path(self.path).read_bytes()
        sha = ns["save_diagnose"]({"path": self.path})["sha256"]
        r = ns["_save_editor_mutation"](ns["save_repair_request"],
                                        {"path": self.path, "sha256": sha, "fixes": ["g5_restore_4"]})
        self.assertFalse(r["ok"])
        self.assertTrue("Quitte" in r["error"])
        self.assertEqual(Path(self.path).read_bytes(), before)
        self.assertEqual(os.listdir(self.dir.name), ["Noire.sav"])

    def test_emulator_check_fails_closed(self):
        node = next(n for n in ast.parse(APP.read_bytes()).body
                    if isinstance(n, ast.FunctionDef) and n.name == "_emulators_running")

        def boom():
            raise OSError("injected")

        bundles = {"melonds": {"exe_name": "melonDS.exe"}, "mgba": {"exe_name": "mGBA.exe"}}
        for is_win in (True, False):
            ns = {"IS_WIN": is_win, "EMULATOR_BUNDLES": bundles,
                  "osdep": SimpleNamespace(LINUX_EMU_NAMES={"mgba": ("mgba",)}, find_process=lambda names: boom())}
            exec(compile(ast.Module(body=[node], type_ignores=[]), "app.py", "exec"), ns)
            with patch.dict(sys.modules, {"win32ts": SimpleNamespace(WTSEnumerateProcesses=boom)}):
                self.assertTrue(ns["_emulators_running"]())
            procs = [(0, 1, "explorer.exe", None), (0, 2, "MGBA.EXE", None)]
            ns["osdep"] = SimpleNamespace(LINUX_EMU_NAMES={"mgba": ("mgba",)},
                                          find_process=lambda names: 5 if "mgba" in names else None)
            with patch.dict(sys.modules, {"win32ts": SimpleNamespace(WTSEnumerateProcesses=lambda: procs)}):
                self.assertTrue(ns["_emulators_running"]())
            with patch.dict(sys.modules, {"win32ts": SimpleNamespace(WTSEnumerateProcesses=lambda: procs[:1])}):
                ns["osdep"] = SimpleNamespace(LINUX_EMU_NAMES={"mgba": ("mgba",)}, find_process=lambda names: None)
                self.assertFalse(ns["_emulators_running"]())
                for name, found in (("RetroArch.exe", True), ("DeSmuME_0.9.13_x64.exe", True), ("desmume.exe", True),
                                    ("NO$GBA.EXE", True), ("retroarch-setup.txt", False), ("notepad.exe", False)):
                    ns["IS_WIN"] = True
                    listed = SimpleNamespace(WTSEnumerateProcesses=lambda: procs[:1] + [(0, 3, name, None)])
                    with patch.dict(sys.modules, {"win32ts": listed}):
                        self.assertEqual(ns["_emulators_running"](), found, name)
                for name, found in (("retroarch", True), ("desmume", True), ("bash", False)):
                    ns["IS_WIN"] = False
                    ns["osdep"] = SimpleNamespace(LINUX_EMU_NAMES={"mgba": ("mgba",)},
                                                  find_process=lambda names: 7 if name in names else None)
                    self.assertEqual(ns["_emulators_running"](), found, name)

    def test_normal_editing_does_not_look_for_other_emulators(self):
        for node in ast.parse(APP.read_bytes()).body:
            if isinstance(node, ast.FunctionDef) and node.name in ("save_write", "_save_editor_mutation", "save_load"):
                self.assertFalse(any(isinstance(n, ast.Name) and n.id == "_emulators_running" for n in ast.walk(node)))

    def test_gba_rom_title_reaches_editor_and_repairer(self):
        node = next(n for n in ast.parse(APP.read_bytes()).body
                    if isinstance(n, ast.FunctionDef) and n.name == "_save_rom")
        stem = os.path.join(self.dir.name, "Emeraude")
        Path(stem + ".gba").write_bytes(b"\0" * 0xA0 + b"POKEMON EMER" + b"\0" * 0x60)
        gba_title = lambda p: Path(p).read_bytes()[0xA0:0xAC].split(b"\0")[0].decode("latin-1")
        ns = {"os": os, "_ctr_saves": dict, "GBC_EXTS": (".gbc",), "GBA_RANDO_KEYS": {"POKEMON EMER": "EMERALD"},
              "randomizer": SimpleNamespace(R3=SimpleNamespace(gba_title=gba_title))}
        exec(compile(ast.Module(body=[node], type_ignores=[]), "app.py", "exec"), ns)
        self.assertEqual(ns["_save_rom"](stem + ".sav"), (stem + ".gba", "EMERALD", "POKEMON EMER"))

    def test_save_load_reports_read_only(self):
        node = next(n for n in ast.parse(APP.read_bytes()).body
                    if isinstance(n, ast.FunctionDef) and n.name == "save_load")
        Path(self.path).write_bytes(bytes(F.make_gen5("B2W2", party=[F.make_pk45(5)])))
        for title, expected in (("POKEMON B", F.SE.ROM_MISMATCH), ("POKEMON W2", None)):
            ns = {"_allowed_save": lambda p: True, "_save_rom": lambda p, t=title: (None, "W2", t),
                  "save_editor": EditorStub(), "_save_shiny_threshold": lambda rom, gen: 8, "_save_table": lambda p, g: {},
                  "_save_pockets": lambda p, sv: {}, "_save_trade_rules": lambda rom, sv: {},
                  "_mon_json": lambda m, warn, s: m, "_save_backup_info": lambda p: {"exists": False},
                  "_log_ignored": lambda: None}
            exec(compile(ast.Module(body=[node], type_ignores=[]), "app.py", "exec"), ns)
            r = ns["save_load"]({"path": self.path})
            self.assertTrue(r["ok"], r)
            self.assertEqual(r["readOnly"], expected, title)

    def test_invalid_request_is_refused(self):
        ns = load_app(self.path)
        for body in ({"path": self.path, "sha256": "x", "fixes": "g5_restore_4"},
                     {"path": self.path, "sha256": None, "fixes": []},
                     {"path": self.path, "sha256": "x", "fixes": [1]}):
            self.assertFalse(ns["save_repair_request"](body)["ok"])

    def test_routes_are_wired_with_guard(self):
        source = APP.read_text(encoding="utf-8")
        self.assertTrue('"/api/save-diagnose"' in source)
        self.assertTrue("_save_editor_mutation(save_repair_request," in source)


if __name__ == "__main__":
    unittest.main()

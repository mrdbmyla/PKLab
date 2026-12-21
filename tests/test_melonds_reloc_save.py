import ast
import json
import os
import stat
import sys
import tempfile
import threading
import time
import tomllib
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "app"))
import melonds_states
import shiny4


def touch(path, data, age):
    path.write_bytes(data)
    t = time.time() - age
    os.utime(path, (t, t))


class AdoptRelocatedSaveTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.dir = Path(work.name)
        self.sav = self.dir / "Pokemon Blanc 2.sav"
        self.stray = self.dir / "Pokemon Blanc 2.ml1.sav"

    def test_newer_state_save_becomes_the_real_save(self):
        touch(self.sav, b"A" * 512, 100)
        touch(self.stray, b"B" * 512, 10)
        self.assertTrue(melonds_states.adopt_relocated_save(self.sav))
        self.assertEqual(self.sav.read_bytes(), b"B" * 512)
        self.assertFalse(self.stray.exists())
        names = sorted(p.name for p in self.dir.iterdir())
        self.assertTrue(any(n.startswith("Pokemon Blanc 2.sav.") and n.endswith(".bak") for n in names))
        self.assertIn("Pokemon Blanc 2.ml1.sav.bak", names)
        backup = next(p for p in self.dir.iterdir() if p.name.startswith("Pokemon Blanc 2.sav."))
        self.assertEqual(backup.read_bytes(), b"A" * 512)

    def test_missing_main_save_is_restored(self):
        touch(self.stray, b"B" * 512, 10)
        self.assertTrue(melonds_states.adopt_relocated_save(self.sav))
        self.assertEqual(self.sav.read_bytes(), b"B" * 512)

    def test_readonly_stray_restores_writable_save_and_is_archived(self):
        touch(self.stray, b"B" * 512, 10)
        stamp = self.stray.stat().st_mtime_ns
        self.stray.chmod(stat.S_IREAD)
        messages = []
        self.assertTrue(melonds_states.adopt_relocated_save(self.sav, log=messages.append))
        self.assertFalse(list(self.dir.glob("*.tmp")))
        self.assertTrue(self.sav.stat().st_mode & stat.S_IWRITE)
        self.assertEqual(self.sav.stat().st_mtime_ns, stamp)
        self.assertEqual(self.sav.read_bytes(), b"B" * 512)
        self.assertEqual(Path(f"{self.stray}.bak").read_bytes(), b"B" * 512)
        self.assertFalse(self.stray.exists())
        self.assertEqual(messages, [])

    def test_readonly_stray_preserves_replace_error_and_cleans_temp(self):
        touch(self.sav, b"A" * 512, 100)
        touch(self.stray, b"B" * 512, 10)
        self.stray.chmod(stat.S_IREAD)
        with patch("melonds_states.os.replace", side_effect=OSError("replace failed")):
            with self.assertRaisesRegex(OSError, "replace failed"):
                melonds_states.adopt_relocated_save(self.sav)
        self.assertFalse(list(self.dir.glob("*.tmp")))
        self.assertFalse(self.stray.stat().st_mode & stat.S_IWRITE)
        self.assertEqual(self.sav.read_bytes(), b"A" * 512)

    def test_cleanup_error_does_not_mask_link_error(self):
        touch(self.stray, b"B" * 512, 10)
        with patch("melonds_states.os.link", side_effect=OSError("link failed")), \
                patch("melonds_states.os.remove", side_effect=PermissionError("cleanup failed")):
            with self.assertRaisesRegex(OSError, "link failed"):
                melonds_states.adopt_relocated_save(self.sav)

    def test_older_stray_is_only_set_aside(self):
        touch(self.sav, b"A" * 512, 10)
        touch(self.stray, b"B" * 512, 100)
        self.assertFalse(melonds_states.adopt_relocated_save(self.sav))
        self.assertEqual(self.sav.read_bytes(), b"A" * 512)
        self.assertFalse(self.stray.exists())
        self.assertTrue((self.dir / "Pokemon Blanc 2.ml1.sav.bak").exists())

    def test_size_mismatch_or_empty_is_left_untouched(self):
        touch(self.sav, b"A" * 512, 100)
        touch(self.stray, b"B" * 256, 10)
        self.assertFalse(melonds_states.adopt_relocated_save(self.sav))
        self.assertEqual(self.sav.read_bytes(), b"A" * 512)
        self.assertTrue(self.stray.exists())
        touch(self.stray, b"", 5)
        self.assertFalse(melonds_states.adopt_relocated_save(self.sav))
        self.assertTrue(self.stray.exists())

    def test_nothing_to_do(self):
        touch(self.sav, b"A" * 512, 10)
        self.assertFalse(melonds_states.adopt_relocated_save(self.sav))
        self.assertFalse(melonds_states.adopt_relocated_save(None))

    def test_invalid_newest_does_not_hide_valid_candidate(self):
        touch(self.sav, b"A"*512, 100)
        touch(self.stray, b"B"*512, 10)
        empty = self.sav.with_suffix(".ml2.sav")
        touch(empty, b"", 5)
        self.assertTrue(melonds_states.adopt_relocated_save(self.sav))
        self.assertEqual(self.sav.read_bytes(), b"B"*512)
        self.assertEqual(empty.read_bytes(), b"")

    def test_concurrent_candidates_and_suspect_dates_are_preserved(self):
        touch(self.sav, b"A"*512, 100)
        touch(self.stray, b"B"*512, 10)
        second = self.sav.with_suffix(".ml2.sav")
        touch(second, b"C"*512, 5)
        self.assertFalse(melonds_states.adopt_relocated_save(self.sav))
        self.assertEqual(second.read_bytes(), b"C"*512)
        second.unlink()
        touch(self.stray, b"B"*512, -100)
        self.assertFalse(melonds_states.adopt_relocated_save(self.sav))
        stamp = self.sav.stat().st_mtime_ns
        os.utime(self.stray, ns=(stamp, stamp))
        self.assertFalse(melonds_states.adopt_relocated_save(self.sav))
        self.assertEqual(self.stray.read_bytes(), b"B"*512)
        self.assertEqual(self.sav.read_bytes(), b"A"*512)

    def test_missing_main_rejects_truncated_file(self):
        touch(self.stray, b"B"*511, 10)
        self.assertFalse(melonds_states.adopt_relocated_save(self.sav))
        self.assertFalse(self.sav.exists())
        self.assertTrue(self.stray.exists())

    def test_existing_backups_survive(self):
        touch(self.sav, b"A"*512, 100)
        touch(self.stray, b"B"*512, 10)
        backups = [Path(f"{self.sav}.{int(self.sav.stat().st_mtime)}.bak"), Path(f"{self.stray}.bak")]
        for path in backups:
            path.write_bytes(b"old")
        self.assertTrue(melonds_states.adopt_relocated_save(self.sav))
        self.assertEqual([p.read_bytes() for p in backups], [b"old", b"old"])
        self.assertCountEqual([p.read_bytes() for p in self.dir.glob("*.bak")],
                              [b"old", b"old", b"A"*512, b"B"*512])

    def test_change_during_copy_aborts_before_replace(self):
        for target in (self.sav, self.stray):
            touch(self.sav, b"A"*512, 100)
            touch(self.stray, b"B"*512, 10)
            utime = os.utime

            def change(path, *args, **kwargs):
                utime(path, *args, **kwargs)
                if str(path).endswith(".tmp"):
                    touch(target, b"C"*512, 1)

            with patch("melonds_states.os.utime", side_effect=change):
                with self.assertRaises(OSError):
                    melonds_states.adopt_relocated_save(self.sav)
            self.assertEqual(target.read_bytes(), b"C"*512)
            self.assertEqual(self.sav.read_bytes(), (b"C" if target == self.sav else b"A")*512)
            self.assertTrue(self.stray.exists())
            self.assertFalse(list(self.dir.glob("*.tmp")))

    def test_busy_or_failed_replace_keeps_both_files(self):
        touch(self.sav, b"A"*512, 100)
        touch(self.stray, b"B"*512, 10)
        with self.assertRaises(OSError):
            melonds_states.adopt_relocated_save(self.sav, busy=lambda: True)
        with patch("melonds_states.os.replace", side_effect=PermissionError):
            with self.assertRaises(PermissionError):
                melonds_states.adopt_relocated_save(self.sav)
        self.assertEqual(self.sav.read_bytes(), b"A"*512)
        self.assertEqual(self.stray.read_bytes(), b"B"*512)
        self.assertFalse(list(self.dir.glob("*.tmp")))

    def test_archive_failure_reports_successful_adoption(self):
        touch(self.sav, b"A"*512, 100)
        touch(self.stray, b"B"*512, 10)
        messages = []
        with patch.object(Path, "unlink", side_effect=PermissionError("archive")):
            self.assertTrue(melonds_states.adopt_relocated_save(self.sav, log=messages.append))
        self.assertIn("archive", " ".join(messages))
        self.assertEqual(self.sav.read_bytes(), b"B"*512)
        self.assertTrue(self.stray.exists())

    def test_process_query_failure_after_replace_does_not_hide_adoption(self):
        touch(self.sav, b"A"*512, 100)
        touch(self.stray, b"B"*512, 10)
        messages = []
        busy = Mock(side_effect=[False, False, RuntimeError("WTS")])
        self.assertTrue(melonds_states.adopt_relocated_save(self.sav, log=messages.append, busy=busy))
        self.assertIn("WTS", " ".join(messages))
        self.assertEqual(self.sav.read_bytes(), b"B"*512)
        self.assertTrue(self.stray.exists())


class MelondsConfigTests(unittest.TestCase):
    def test_prepare_disables_relocation_in_all_four_instances(self):
        with tempfile.TemporaryDirectory() as work, patch.dict(os.environ, PKLAB_BASE_DIR=work), patch.dict(shiny4.KEYS):
            root = Path(work)
            exe = root / "melonDS.exe"
            exe.write_bytes(b"fixture")
            (root / "melonDS.toml").write_text("[Savestate]\nRelocSRAM = true\n", encoding="utf-8")
            (root / "game.sav").write_bytes(b"original")
            _, folders = shiny4.prepare(work, str(exe), str(root / "game.nds"), None)
            self.assertEqual(len(set(folders)), 4)
            for folder in folders:
                config = tomllib.loads(Path(folder, "melonDS.toml").read_text(encoding="utf-8"))
                self.assertIs(config["Savestate"]["RelocSRAM"], False)
                self.assertEqual(Path(config["Instance0"]["SaveFilePath"]), Path(folder))
                self.assertEqual(Path(folder, "game.sav").read_bytes(), b"original")

    def test_launch_recovers_under_lock_after_stop_before_spawn(self):
        names = {"launch_emulator", "_launch_emulator", "_battery_save_path"}
        nodes = [n for n in ast.parse((ROOT / "app/app.py").read_bytes()).body
                 if isinstance(n, ast.FunctionDef) and n.name in names]
        with tempfile.TemporaryDirectory() as work:
            rom = Path(work, "test.nds")
            rom.write_bytes(b"fixture")
            touch(rom.with_suffix(".sav"), b"A"*512, 100)
            touch(rom.with_suffix(".ml1.sav"), b"B"*512, 50)
            lock = threading.Lock()
            events = []
            state = Mock()

            def recover(path, **kwargs):
                events.append(("recover", lock.locked(), path))
                return melonds_states.adopt_relocated_save(path, **kwargs)

            ns = dict(os=os, Path=Path, BASE_DIR=work, IS_WIN=True, _SAVE_LAUNCH_LOCK=lock,
                      EMULATOR_BUNDLES={"melonds": {"needs_script": False}},
                      _path_in_test_library=lambda _: True, _TRADE_FILES=Mock(pending=lambda _: None),
                      _ensure_bundled_extracted=lambda _: "melonDS.exe", bw2_coop_patch=Mock(for_launch=lambda *_: None),
                      _ml1_main_ram=None, _kill_stale_emulator=Mock(), _stop_emulator=lambda **kw: events.append("stop"),
                      STATE=state, _EMBED_OVERLAY=False, gen4_maps=Mock(REPO_BY_GAME=[]), gen5_maps=Mock(GAMES=[]),
                      load_rom_side_data=Mock(), _melonds_jit=Mock(), _ensure_melonds_keyboard_defaults=lambda *a, **k: True,
                      melonds_states=Mock(adopt_relocated_save=recover), _melonds_running=lambda: False,
                      CURRENT_EMULATOR_PROC=None, osdep=Mock())
            ns["osdep"].popen_emulator.side_effect = OSError("spawn")
            exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
            launch = ns["launch_emulator"]
            self.assertEqual(launch("melonds", str(rom)), (False, "spawn"))
            self.assertEqual(events, ["stop", ("recover", True, str(rom.with_suffix(".sav")))])
            self.assertEqual(rom.with_suffix(".sav").read_bytes(), b"B"*512)
            touch(rom.with_suffix(".ml1.sav"), b"C"*512, 5)
            ns["_melonds_running"] = lambda: True
            ok, error = launch("melonds", str(rom))
            self.assertFalse(ok)
            self.assertIn("encore actif", error)
            self.assertIn("encore actif", str(state.log.call_args))
            self.assertEqual(rom.with_suffix(".sav").read_bytes(), b"B"*512)
            ns["osdep"].popen_emulator.assert_called_once()

    def test_main_config_disables_separate_savefiles(self):
        app = ROOT / "app" / "app.py"
        names = {"_ensure_melonds_keyboard_defaults", "_toml_line_key", "_toml_force", "_atomic_write_text"}
        nodes = [n for n in ast.parse(app.read_bytes()).body if isinstance(n, ast.FunctionDef) and n.name in names]
        ns = dict(os=os, json=json, tempfile=tempfile, tomllib=tomllib, MELONDS_FPS=(60, 120, 30),
                  MELONDS_KEYBOARD_DEFAULTS={"A": 1}, _log_ignored=lambda: None)
        exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
        with tempfile.TemporaryDirectory() as work:
            Path(work, "melonDS.toml").write_text("[Savestate]\nRelocSRAM = true\n", encoding="utf-8")
            self.assertTrue(ns["_ensure_melonds_keyboard_defaults"](work))
            config = tomllib.loads(Path(work, "melonDS.toml").read_text(encoding="utf-8"))
            self.assertIs(config["Savestate"]["RelocSRAM"], False)

    def test_shiny4_and_launch_use_the_fix(self):
        shiny = (ROOT / "app" / "shiny4.py").read_text(encoding="utf-8")
        self.assertIn('_force(lines, "[Savestate]", "RelocSRAM", "false")', shiny)
        app = (ROOT / "app" / "app.py").read_text(encoding="utf-8")
        self.assertIn("melonds_states.adopt_relocated_save(", app)


if __name__ == "__main__":
    unittest.main()

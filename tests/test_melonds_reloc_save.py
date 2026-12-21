import ast
import json
import os
import sys
import tempfile
import time
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "app"))
import melonds_states


def touch(path, data, age):
    path.write_bytes(data)
    t = time.time() - age
    os.utime(path, (t, t))


class AdoptRelocatedSaveTests(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp())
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


class MelondsConfigTests(unittest.TestCase):
    def test_main_config_disables_separate_savefiles(self):
        app = ROOT / "app" / "app.py"
        names = {"_ensure_melonds_keyboard_defaults", "_toml_line_key", "_toml_force", "_atomic_write_text"}
        nodes = [n for n in ast.parse(app.read_bytes()).body if isinstance(n, ast.FunctionDef) and n.name in names]
        ns = dict(os=os, json=json, tempfile=tempfile, tomllib=tomllib, MELONDS_FPS=(60, 120, 30),
                  MELONDS_KEYBOARD_DEFAULTS={"A": 1}, _log_ignored=lambda: None, cap_color=__import__("cap_color"))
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

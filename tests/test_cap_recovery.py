import os
from pathlib import Path
import sys
import tempfile
import tomllib
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import cap_color as cap


def write(path, data, stamp):
    path.write_bytes(data)
    os.utime(path, (stamp, stamp))
    return path


class Recovery(unittest.TestCase):
    def test_recent_rom_preserves_other_paths_and_settings(self):
        config = self.base / "melonDS.toml"
        for array in ('["D:/normal.nds", "C:/cache/$pklab-cap-abc/game.nds"]',
                      '[\n    "C:/cache\\\\$pklab-cap-abc\\\\game.nds",\n    "D:/normal.nds",\n]'):
            config.write_text('# titre\nRecentROM = ' + array + '\n[Instance0]\nVolume = 0\n', encoding="utf-8")
            cap.clean_recent(config)
            raw = config.read_text(encoding="utf-8")
            self.assertEqual(tomllib.loads(raw), {"RecentROM": ["D:/normal.nds"], "Instance0": {"Volume": 0}})
            self.assertTrue(raw.startswith("# titre"))
        raw = 'RecentROM = ["$pklab-cap-abc/x.nds"\n'
        config.write_text(raw)
        cap.clean_recent(config)
        self.assertEqual(config.read_text(), raw)

    def test_melonds_config_write_drops_cap_recent_roms(self):
        import ast
        import json
        names = {"_ensure_melonds_keyboard_defaults", "_toml_line_key", "_toml_force", "_atomic_write_text"}
        source = ast.parse((Path(__file__).resolve().parents[1] / "app" / "app.py").read_bytes())
        ns = dict(os=os, json=json, tempfile=tempfile, cap_color=cap, MELONDS_FPS=(60.0, 1000.0, 30.0),
                  MELONDS_KEYBOARD_DEFAULTS={"A": 1}, _log_ignored=lambda: None)
        exec(compile(ast.Module([n for n in source.body if getattr(n, "name", "") in names], []), "app.py", "exec"), ns)
        config = self.base / "melonDS.toml"
        config.write_text('RecentROM = ["D:/a.nds", "C:/x/$pklab-cap-abcdefgh/a.nds"]\n[Instance0]\n', encoding="utf-8")
        self.assertTrue(ns["_ensure_melonds_keyboard_defaults"](str(self.base), state_dir=self.base))
        self.assertEqual(tomllib.loads(config.read_text(encoding="utf-8"))["RecentROM"], ["D:/a.nds"])

    def test_startup_recovers_orphans_before_the_emulator_threads(self):
        import ast
        source = ast.parse((Path(__file__).resolve().parents[1] / "app" / "app.py").read_bytes())
        main = next(n for n in source.body if getattr(n, "name", "") == "main")
        calls = [n for n in ast.walk(main) if isinstance(n, ast.Call) and isinstance(n.func, ast.Attribute)]
        recover = [n for n in calls if n.func.attr == "recover_orphans" and getattr(n.func.value, "id", "") == "cap_color"]
        state = [n for n in ast.walk(main) if isinstance(n, ast.Call) and getattr(n.func, "id", "") == "State"]
        self.assertEqual(len(recover), 1)
        self.assertEqual(ast.unparse(recover[0].args[0]), "BASE_DIR")
        self.assertLess(recover[0].lineno, state[0].lineno)

    def test_restart_recovers_then_removes_only_cap_files(self):
        write(self.folder / "game.2.ml1.sav", b"ZZZZ", 300)
        other = self.base / "bw2-other"
        other.mkdir()
        unknown = self.base / "$pklab-cap-abcdefgh"
        unknown.mkdir()
        stray = write(unknown / "lost.sav", b"kept", 300)
        legacy = self.base / "$pklab-cap-12345678"
        legacy.mkdir()
        (legacy / "cap.bps").touch()
        cap.recover_orphans(self.base)
        self.assertEqual(self.sav.read_bytes(), b"ZZZZ")
        self.assertFalse(self.folder.exists())
        self.assertFalse(legacy.exists())
        self.assertTrue(other.is_dir())
        self.assertEqual(stray.read_bytes(), b"kept")

    def test_restart_retries_after_io_failure(self):
        stray = write(self.folder / self.sav.name, b"ZZZZ", 300)
        with patch("os.replace", side_effect=OSError):
            cap.recover_orphans(self.base)
        self.assertEqual(stray.read_bytes(), b"ZZZZ")
        cap.recover_orphans(self.base)
        self.assertEqual(self.sav.read_bytes(), b"ZZZZ")

    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.base = Path(root.name)
        self.rom = self.base / "game.2.nds"
        data = bytearray(512)
        data[12:15] = b"ADA"
        data[0x15c:0x15e] = b"\x56\xcf"
        self.rom.write_bytes(data)
        self.sav = write(self.rom.with_suffix(".sav"), b"AAAA", 100)
        with patch.object(cap, "nds", return_value={400: 123}):
            self.job = cap.prepare(self.rom, self.base, "melonds", "red")
        self.folder = Path(self.job.name)

    def test_newest_matching_save_adopted_all_others_kept(self):
        write(self.folder / self.sav.name, b"BBBB", 200)
        write(self.folder / "game.2.ml1.sav", b"CCCC", 300)
        write(self.folder / "game.2.ml9.sav", b"D", 400)
        write(self.folder / "other.sav", b"EEEE", 500)
        write(self.base / "game.2.sav.casquette-recuperee", b"prior", 10)
        self.job.cleanup()
        self.assertEqual(self.sav.read_bytes(), b"CCCC")
        self.assertEqual(self.sav.stat().st_mtime, 300)
        self.assertEqual([p.read_bytes() for p in self.base.glob("*.bak")], [b"AAAA"])
        self.assertCountEqual([p.read_bytes() for p in self.base.glob("*.casquette-recuperee*")],
                              [b"BBBB", b"D", b"EEEE", b"prior"])
        self.assertFalse(self.folder.exists())

    def test_missing_older_and_empty_never_replace(self):
        for stamp, value in ((10, b"BBBB"), (100, b"CCCC"), (200, b""), (300, b"DDDD")):
            write(self.folder / f"game.2.ml{stamp//100}.sav", value, stamp)
        self.sav.unlink()
        self.job.cleanup()
        self.assertFalse(self.sav.exists())
        self.assertCountEqual([p.read_bytes() for p in self.base.glob("*.casquette-recuperee*")],
                              [b"BBBB", b"CCCC", b"", b"DDDD"])

    def test_failure_retains_source_then_retry(self):
        stray = write(self.folder / self.sav.name, b"BBBB", 200)
        with patch("os.fsync", side_effect=OSError("disk full")), self.assertRaises(OSError):
            self.job.cleanup()
        self.assertEqual(self.sav.read_bytes(), b"AAAA")
        self.assertEqual(stray.read_bytes(), b"BBBB")
        self.job.cleanup()
        self.assertEqual(self.sav.read_bytes(), b"BBBB")

    def test_old_sav_is_preserved_beside_original(self):
        write(self.folder / self.sav.name, b"BBBB", 90)
        self.job.cleanup()
        self.assertEqual(self.sav.read_bytes(), b"AAAA")
        self.assertEqual(Path(str(self.sav)+".casquette-recuperee").read_bytes(), b"BBBB")

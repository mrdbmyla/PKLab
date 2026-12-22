import json
import os
import sys
import tempfile
import threading
import time
import types
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import app
import shiny4

ROOT = Path(__file__).resolve().parents[1]


class Proc:
    def __init__(self, pid):
        self.pid = pid

    def poll(self):
        return None


class MgbaCase(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        for target in (shiny4.S, shiny4.KEYS):
            saved = dict(target)
            self.addCleanup(lambda t=target, s=saved: (t.clear(), t.update(s)))
        self.home = self.root / "mgba"
        self.home.mkdir()
        self.exe = self.home / "mGBA.exe"
        self.exe.write_bytes(b"exe")
        (self.home / "portable.ini").touch()
        (self.home / "config.ini").write_text(
            "[ports.qt]\nvideoSync=1\naudioSync=0\nfpsTarget=240\nautosave=1\nsavegamePath=C:/autre\n\n[gba.input.QT_K]\nkeyA=74\nkeyUp=87\n", "utf-8")
        self.rom = self.root / "Emeraude.gba"
        self.rom.write_bytes(b"rom")
        self.rom.with_suffix(".sav").write_bytes(b"sauvegarde")
        self.state = self.root / "Emeraude.ss1"
        self.state.write_bytes(b"etat")
        self.script = self.root / "pont.lua"
        self.script.write_text('local f = io.open("C:/pkmn/gen3_raw.json", "w")\n', "utf-8")
        self.set("BASE_DIR", str(self.root))
        self.set("GEN3_RAW_PATH", str(self.root / "gen3_raw.json"))
        self.set("_MGBA_SOCIAL_INPUT_LOCK", str(self.root / "mgba_social_input.lock"))

    def set(self, name, value, on=app):
        patch = mock.patch.object(on, name, value)
        patch.start()
        self.addCleanup(patch.stop)
        return value

    def prepare(self):
        stem, dirs = shiny4.prepare_mgba(str(self.root), str(self.exe), str(self.rom), str(self.state), str(self.script))
        self.assertEqual("Emeraude", stem)
        return [Path(d) for d in dirs]

    def hunt(self):
        dirs = self.prepare()
        shiny4.S.update(active=True, engine="mgba", kept=None, dirs=[str(d) for d in dirs], procs=[Proc(11 + i) for i in range(4)],
                        hwnds=[1, 2, 3, 4], stem="Emeraude", rom=str(self.rom), slots=[{} for _ in range(4)])
        self.set("CURRENT_ENGINE_KEY", "mgba")
        return dirs

    def snapshot(self, folder, **raw):
        (folder / "gen3_raw.json").write_text(json.dumps(raw), "utf-8")


class PrepareTests(MgbaCase):
    def test_every_window_owns_its_files(self):
        dirs = self.prepare()
        self.assertEqual(4, len(set(dirs)))
        for d in dirs:
            here = str(d).replace("\\", "/")
            config = (d / "config.ini").read_text("utf-8")
            self.assertTrue((d / "portable.ini").is_file())
            self.assertIn(f"savegamePath = {here}\n", config)
            self.assertIn(f"savestatePath = {here}\n", config)
            self.assertIn("autosave = 0\n", config)
            for line in ("audioSync = 1\n", "videoSync = 0\n", "fpsTarget = 60\n"):
                self.assertIn(line, config)
            self.assertNotIn("C:/autre", config)
            self.assertIn(f'"{here}/gen3_raw.json"', (d / "pont.lua").read_text("utf-8"))
            self.assertEqual(b"sauvegarde", (d / "Emeraude.sav").read_bytes())
            self.assertEqual(b"etat", (d / "Emeraude.ss1").read_bytes())
        (dirs[0] / "Emeraude.sav").write_bytes(b"autre")
        self.assertEqual(b"sauvegarde", self.rom.with_suffix(".sav").read_bytes())
        self.assertEqual(b"sauvegarde", (dirs[1] / "Emeraude.sav").read_bytes())

    def test_only_the_first_window_has_sound(self):
        self.assertEqual([False, True, True, True],
                         ["mute = 1\n" in (d / "config.ini").read_text("utf-8") for d in self.prepare()])

    def test_old_hunt_files_are_removed(self):
        d = self.prepare()[2]
        for name in ("gen3_raw.json", "mgba_social_input.lock", "Rubis.sav"):
            (d / name).write_text("vieux", "utf-8")
        self.prepare()
        self.assertEqual({"mGBA.exe", "config.ini", "portable.ini", "pont.lua", "Emeraude.sav", "Emeraude.ss1"},
                         {p.name for p in d.iterdir()})

    def test_player_keys_are_used_and_missing_ones_are_mgba_defaults(self):
        self.prepare()
        self.assertEqual((74, 87, 0x41, 0x53), tuple(shiny4.KEYS[k] for k in ("A", "Up", "L", "R")))
        self.assertNotIn("X", shiny4.KEYS)

    def test_player_config_is_never_written(self):
        before = (self.home / "config.ini").read_bytes()
        self.prepare()
        self.assertEqual(before, (self.home / "config.ini").read_bytes())


class LaunchTests(MgbaCase):
    def launch(self, state):
        calls = []

        def popen(args, **kw):
            calls.append((args, kw["cwd"]))
            return Proc(100 + len(calls))
        user = mock.Mock()
        with mock.patch.object(shiny4.subprocess, "Popen", popen), \
                mock.patch.object(shiny4.subprocess, "STARTUPINFO", mock.Mock, create=True), \
                mock.patch.object(shiny4, "stop"), mock.patch.object(shiny4, "_tops", lambda pid: [pid]), \
                mock.patch.object(shiny4, "_make_child"), mock.patch.object(shiny4, "_u", lambda: user), \
                mock.patch.object(shiny4, "frame_pad", lambda h: (0, 0)), mock.patch.object(shiny4, "tile"), \
                mock.patch.object(shiny4.threading, "Thread"):
            self.assertEqual((True, None), shiny4.launch(
                str(self.rom), 9, lambda: (0, 0, 800, 600), str(self.root), str(self.exe), state,
                engine="mgba", script=str(self.script)))
        return calls

    def test_each_window_starts_from_its_copy_of_the_state(self):
        for i, (args, cwd) in enumerate(self.launch(str(self.state))):
            d = str(self.root / "shiny4" / f"mgba{i + 1}")
            self.assertEqual(d, cwd)
            self.assertEqual([os.path.join(d, "mGBA.exe"), str(self.rom), "--script", os.path.join(d, "pont.lua"),
                              "-t", os.path.join(d, "Emeraude.ss1")], args)
        self.assertEqual("gba", shiny4.S["layout"])

    def test_no_state_means_no_state_argument(self):
        self.assertTrue(all("-t" not in args for args, _ in self.launch(None)))


class BridgeTests(MgbaCase):
    def answer(self, dirs, reply):
        seen = {i: [] for i in range(4)}
        stop = threading.Event()

        def bridge():
            while not stop.is_set():
                for i, d in enumerate(dirs):
                    ask = d / os.path.basename(app.GEN3_CHEAT_REQUEST_PATH)
                    try:
                        text = ask.read_text("utf-8")
                        ask.unlink()
                    except OSError:
                        continue
                    seen[i].append(text)
                    (d / os.path.basename(app.GEN3_CHEAT_RESULT_PATH)).write_text(reply(i), "utf-8")
                time.sleep(0.01)
        thread = threading.Thread(target=bridge)
        thread.start()
        self.addCleanup(lambda: (stop.set(), thread.join()))
        return seen

    def test_reset_gives_each_window_its_own_luck(self):
        dirs = self.hunt()
        seen = self.answer(dirs, lambda i: "ok:3005d80")
        app._shiny4_mgba_load([str(d) for d in dirs], lambda: True)
        self.assertTrue(all(len(v) == 2 and v[0].startswith("loadseed:") and v[1].startswith("reseed:") for v in seen.values()))
        for turn in (0, 1):
            self.assertEqual(4, len({v[turn] for v in seen.values()}))

    def test_a_window_without_new_luck_is_logged(self):
        dirs = self.hunt()
        self.answer(dirs, lambda i: "error:hasard inconnu" if i == 2 else "ok:1")
        logs = []
        self.set("STATE", types.SimpleNamespace(log=logs.append))
        app._shiny4_mgba_load([str(d) for d in dirs], lambda: True)
        self.assertEqual(2, len(logs))
        self.assertIn("[3]", logs[0])

    def test_each_window_is_read_from_its_folder(self):
        dirs = self.hunt()
        self.set("finalize_gen2_mon", lambda m: m)
        for i, d in enumerate(dirs):
            self.snapshot(d, gen=2, player=[{"species": 25, "level": 5, "ivs": {"atk": 1, "def": 2, "spe": 3, "spa": 4}}],
                          enemy=[{"species": 129, "level": 10 + i, "shiny": i == 2, "ivs": {"atk": i, "def": 10, "spe": 10, "spa": 10}}])
        got = [app._shiny4_read_mgba(11 + i) for i in range(4)]
        self.assertEqual([10, 11, 12, 13], [g["foes"][0]["level"] for g in got])
        self.assertEqual([False, False, True, False], [g["foes"][0]["shiny"] for g in got])
        self.assertEqual(4, len({g["foes"][0]["pid"] for g in got}))
        self.assertTrue(all(g["ready"] for g in got))

    def test_a_frozen_or_missing_window_is_not_ready(self):
        dirs = self.hunt()
        self.snapshot(dirs[0], gen=2, player=[], enemy=[])
        os.utime(dirs[0] / "gen3_raw.json", (1, 1))
        for i in range(2):
            self.assertEqual({"party": [], "foes": [], "ready": False}, app._shiny4_read_mgba(11 + i))

    def test_bridge_files_follow_the_kept_window(self):
        dirs = self.hunt()
        path = str(self.root / "gen3_raw.json")
        self.assertEqual(str(dirs[0] / "gen3_raw.json"), app._bridge_file(path))
        shiny4.S.update(active=False, kept={"dir": str(dirs[2])})
        self.assertEqual(str(dirs[2] / "gen3_raw.json"), app._bridge_file(path))
        shiny4.S["kept"] = None
        self.assertEqual(path, app._bridge_file(path))
        shiny4.S.update(engine="melonds", kept={"dir": str(dirs[2])})
        self.assertEqual(path, app._bridge_file(path))

    def test_chat_typing_blocks_the_four_windows(self):
        dirs = self.hunt()
        app._set_mgba_input_lock(True)
        self.assertTrue(all((d / "mgba_social_input.lock").is_file() for d in dirs))
        app._set_mgba_input_lock(False)
        self.assertFalse(any((d / "mgba_social_input.lock").exists() for d in dirs))

    def test_a_new_pad_never_restarts_the_hunt(self):
        self.hunt()
        self.set("CURRENT_EMULATOR_PROC", Proc(11))
        self.set("CURRENT_ROM_PATH", str(self.rom))
        save = self.set("send_save_state_hotkey", mock.Mock(return_value=False))
        self.assertFalse(app._restart_for_pad())
        save.assert_not_called()


class AvailabilityTests(MgbaCase):
    def test_supported_games(self):
        self.set("AZAHAR_DIR", str(self.root / "sans azahar"))
        for engine, key, expected in (("mgba", "EMERALD", True), ("mgba", "CRYSTAL", True), ("mgba", "RED", False),
                                      ("mgba", None, False), ("azahar", "POKEMON X", False), ("melonds", None, True)):
            with mock.patch.object(app.rom_finder, "identify", lambda rom, k=key, e=engine: (e, k) if k else None):
                self.assertEqual(expected, app._shiny4_supported(engine, str(self.rom)), (engine, key))
        self.assertFalse(app._shiny4_supported("melonds", None))

    def test_mgba_game_names_exist(self):
        self.assertLessEqual(app.SHINY4_MGBA_GAMES, set(app.social_progress.GAMES)
                             if hasattr(app, "social_progress") else app.SHINY4_MGBA_GAMES)


class SpeedTests(MgbaCase):
    def test_speed_comes_back_after_quit(self):
        proc = Proc(5)
        self.set("CURRENT_EMULATOR_PROC", proc)
        self.set("CURRENT_CANVAS_HWND", 7)
        self.set("CURRENT_SPEED", 1)
        self.set("STATE", None)
        asked = []
        results = [False, True]
        self.set("set_emulator_speed", lambda s: asked.append(s) or results.pop(0))
        with mock.patch.object(app.time, "sleep"):
            app._shiny4_speed_back(proc, 5)
        self.assertEqual([5, 5], asked)

    def test_speed_comes_back_without_a_team(self):
        proc = Proc(5)
        for name, value in (("CURRENT_EMULATOR_PROC", proc), ("CURRENT_CANVAS_HWND", 7), ("CURRENT_SPEED", 1),
                            ("CURRENT_ENGINE_KEY", "mgba"), ("STATE", types.SimpleNamespace(last_player_entries=[]))):
            self.set(name, value)
        change = self.set("set_emulator_speed", mock.Mock(return_value=True))
        with mock.patch.object(app.time, "time", side_effect=range(0, 2000, 10)), mock.patch.object(app.time, "sleep"):
            app._shiny4_speed_back(proc, 5)
        change.assert_called_once_with(5)

    def test_a_speed_chosen_meanwhile_wins(self):
        proc = Proc(5)
        self.set("CURRENT_EMULATOR_PROC", proc)
        self.set("CURRENT_CANVAS_HWND", 7)
        self.set("CURRENT_SPEED", 2)
        change = self.set("set_emulator_speed", mock.Mock())
        app._shiny4_speed_back(proc, 5)
        change.assert_not_called()


class LuaTests(unittest.TestCase):
    def test_bridges_offer_the_seed_commands(self):
        for name in ("mgba_gen3_bridge.lua", "mgba_gen2_bridge.lua"):
            text = (ROOT / name).read_text("utf-8")
            self.assertTrue('cheatKey:match("^(%a+)seed:(%x+)$")' in text, name)
            self.assertTrue('"frame":%d' in text, name)


if __name__ == "__main__":
    unittest.main()

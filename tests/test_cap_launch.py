import ast
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "app"))
import cap_color


class LaunchTests(unittest.TestCase):
    def test_stop_recovers_only_after_exit(self):
        source = ast.parse((ROOT / "app/app.py").read_bytes())
        node = next(n for n in source.body if getattr(n, "name", "") == "_stop_emulator")
        code = compile(ast.Module([node], []), "app.py", "exec")
        for result in (None, 0):
            proc = Mock()
            proc.poll.return_value = result
            env = dict(CURRENT_EMULATOR_PROC=proc, IS_WIN=True, _COOP_HUNT=None, _SOCIAL_GAME_LAYOUT=None,
                       _MELONDS_INPUT_LOCKS=[], _AZAHAR_INPUT_LOCKS=[], cap_color=cap_color)
            for name in next(x for x in code.co_consts if hasattr(x, "co_names")).co_names:
                env.setdefault(name, Mock())
            exec(code, env)
            env["_stop_emulator"]()
            self.assertEqual(proc.cap_folder.cleanup.call_count, int(result is not None))

    @classmethod
    def setUpClass(cls):
        source = ast.parse((ROOT / "app/app.py").read_bytes())
        cls.code = compile(ast.Module([node for node in source.body if getattr(node, "name", "") in
                                       ("launch_emulator", "_launch_emulator", "_discard_cap_folder")], []), "app.py", "exec")

    def launch(self, engine, color, setup=None, expect=(True, None)):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        path = Path(root.name, "game.nds" if engine == "melonds" else "game.gba")
        path.touch()
        temp = Path(root.name, "temporary")
        env = dict(os=os, Path=Path, IS_WIN=True, BASE_DIR=root.name, STATE=None, GBC_EXTS=(".gbc",),
                   EMULATOR_BUNDLES={engine: {"needs_script": engine == "mgba", "label": "test"}},
                   _EMBED_OVERLAY=False, _SAVE_LAUNCH_LOCK=__import__("threading").RLock(),
                   cap_color=Mock(wraps=cap_color), gen4_maps=Mock(REPO_BY_GAME={}), gen5_maps=Mock(GAMES={}))
        for name in self.code.co_names:
            env.setdefault(name, Mock())
        for sub in self.code.co_consts:
            for name in getattr(sub, "co_names", ()):
                if name not in ("str", "Exception", "OSError", "ValueError"):
                    env.setdefault(name, Mock())
        env["cap_color"].prepare.return_value = Mock()
        env["cap_color"].prepare.return_value.name = str(temp)
        env["_battery_save_path"].return_value = None
        env["bw2_coop_patch"].for_launch.return_value = None
        env["_ensure_bundled_extracted"].return_value = "exe"
        env["_bridge_script"].return_value = "bridge"
        env.setdefault("_melonds_custom_save_path", Mock()).return_value = False
        if setup:
            setup(env)
        exec(self.code, env)
        self.assertEqual(env["launch_emulator"](engine, str(path), cap=color), expect)
        if expect != (True, None):
            return env, None, path, temp
        self.assertEqual(env["CURRENT_ROM_PATH"], str(path))
        return env, env["osdep"].popen_emulator.call_args.args[0], path, temp

    def test_unexpected_prepare_error_launches_without_cap(self):
        def broken(env):
            env["cap_color"].prepare.side_effect = AttributeError("TexSet")
        for engine, name in (("melonds", "game.nds"), ("mgba", "game.gba")):
            env, args, path, _ = self.launch(engine, "blue", broken)
            self.assertEqual(args[:2], ["exe", str(path)])
            self.assertNotIn("--patch", args)
            self.assertNotIn("cap_folder", vars(env["CURRENT_EMULATOR_PROC"]))

    def test_custom_save_path_launches_without_cap(self):
        def custom(env):
            env["_melonds_custom_save_path"].return_value = True
        env, args, path, _ = self.launch("melonds", "blue", custom)
        self.assertEqual(args, ["exe", str(path)])
        env["cap_color"].prepare.assert_not_called()
        self.assertIsNone(env["_ensure_melonds_keyboard_defaults"].call_args.kwargs["save_dir"])

    def test_config_failure_removes_the_prepared_copy(self):
        def refuse(env):
            env["_ensure_melonds_keyboard_defaults"].return_value = False
        env, _, _, _ = self.launch("melonds", "blue", refuse, (False, "Impossible de préparer les états rapides de melonDS"))
        env["cap_color"].prepare.return_value.cleanup.assert_called_once()
        env["osdep"].popen_emulator.assert_not_called()

    def test_custom_save_path_detection(self):
        source = ast.parse((ROOT / "app/app.py").read_bytes())
        node = next(n for n in source.body if getattr(n, "name", "") == "_melonds_custom_save_path")
        env = {"os": os}
        exec(compile(ast.Module([node], []), "app.py", "exec"), env)
        folder = Path(tempfile.mkdtemp())
        self.addCleanup(__import__("shutil").rmtree, folder)
        config = folder / "melonDS.toml"
        self.assertFalse(env["_melonds_custom_save_path"](str(folder)))
        for text, custom in (('[Instance0]\nSaveFilePath = ""\n', False),
                             ('[Instance0]\nSaveFilePath = "D:/a"\nPKLabSavePath = "D:/a"\n', False),
                             ('[Instance0]\nSaveFilePath = "D:/mine"\n', True),
                             ('[Instance0]\nSaveFilePath = "D:/mine"\nPKLabSavePath = "D:/a"\n', True),
                             ('[Instance0\n', False)):
            config.write_text(text, encoding="utf-8")
            self.assertEqual(env["_melonds_custom_save_path"](str(folder)), custom, text)

    def test_ds_redirects_battery_to_original_only(self):
        env, args, path, temp = self.launch("melonds", "blue")
        self.assertEqual(args, ["exe", str(temp / path.name)])
        self.assertEqual(env["_ensure_melonds_keyboard_defaults"].call_args.kwargs["save_dir"], path.parent)
        self.assertNotIn("bw2_folder", vars(env["CURRENT_EMULATOR_PROC"]))

    def test_mgba_retains_path_and_script(self):
        _, args, path, temp = self.launch("mgba", "blue")
        self.assertEqual(args, ["exe", str(path), "--patch", str(temp / "cap.bps"), "--script", "bridge"])

    def test_original_no_patch_or_redirect(self):
        env, args, path, _ = self.launch("melonds", "")
        self.assertEqual(args, ["exe", str(path)])
        env["cap_color"].prepare.assert_not_called()
        self.assertIsNone(env["_ensure_melonds_keyboard_defaults"].call_args.kwargs["save_dir"])

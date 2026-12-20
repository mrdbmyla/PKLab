import ast
import re
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock


def launch_function():
    source = Path(__file__).resolve().parents[1] / "app" / "app.py"
    tree = ast.parse(source.read_bytes())
    return next(node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name == "_launch_emulator")


def first_line(function, match):
    return min((node.lineno for node in ast.walk(function) if match(node)), default=None)


def calls(name):
    def match(node):
        return isinstance(node, ast.Call) and (
            getattr(node.func, "id", None) == name or getattr(node.func, "attr", None) == name)
    return match


def assigns(name):
    return lambda node: isinstance(node, ast.Assign) and any(getattr(t, "id", None) == name for t in node.targets)


class LaunchOrderTests(unittest.TestCase):
    def test_old_game_is_stopped_and_forgotten_before_the_new_rom_becomes_current(self):
        function = launch_function()
        stop = first_line(function, calls("_stop_emulator"))
        redetect = first_line(function, calls("request_redetect"))
        self.assertIsNotNone(redetect)
        for name in ("CURRENT_ROM_PATH", "CURRENT_ENGINE_KEY"):
            self.assertLess(stop, first_line(function, assigns(name)), name)
            self.assertLess(redetect, first_line(function, assigns(name)), name)
        self.assertLess(stop, redetect)


class CoopLaunchTests(unittest.TestCase):
    def test_refuses_legacy_state_instead_of_using_shared_session_transport(self):
        state = {"host": "host", "guest": "guest", "automatic_transport": True, "live_wins": []}
        social = SimpleNamespace(me="host", coop_transport=Mock(return_value=(None, None)))
        prepare_emulator = Mock(return_value=None)
        namespace = {
            "os": SimpleNamespace(path=SimpleNamespace(isfile=lambda path: True, basename=lambda path: path)),
            "re": re, "IS_WIN": True, "EMULATOR_BUNDLES": {"melonds": {"exe_name": "melonDS.exe"}},
            "_path_in_test_library": lambda path: True, "_battery_save_path": lambda engine, path: None,
            "shiny4": SimpleNamespace(active=lambda: False), "SOCIAL": social,
            "_coop_identity": lambda path: ("W2", "melonds"), "BW2_REVISIONS": {"W2"},
            "BW2Story": lambda client, session, path: SimpleNamespace(_state=lambda: state),
            "_ensure_bundled_extracted": prepare_emulator,
        }
        node = launch_function()
        exec(compile(ast.Module(body=[node], type_ignores=[]), "app.py", "exec"), namespace)

        result = namespace[node.name]("melonds", "white2.nds", False, coop_session="a" * 32)

        social.coop_transport.assert_not_called()
        prepare_emulator.assert_not_called()
        self.assertEqual(result, (False, "coop_transport_unsupported"))


if __name__ == "__main__":
    unittest.main()

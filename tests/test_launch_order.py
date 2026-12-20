import ast
import unittest
from pathlib import Path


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


if __name__ == "__main__":
    unittest.main()

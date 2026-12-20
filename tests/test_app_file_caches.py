import ast
import builtins
import json
import os
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import Mock


SOURCE = Path(__file__).resolve().parents[1] / "app" / "app.py"


def extract(name, namespace):
    tree = ast.parse(SOURCE.read_bytes())
    node = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == name)
    exec(compile(ast.Module(body=[node], type_ignores=[]), str(SOURCE), "exec"), namespace)
    return namespace[name]


class AppFileCacheTests(unittest.TestCase):
    def test_season_choices_are_cached_and_set_updates_the_cache(self):
        with tempfile.TemporaryDirectory() as directory:
            path = str(Path(directory) / "season.json")
            Path(path).write_text('{"B2": 1}', encoding="utf-8")
            opened = Mock(wraps=builtins.open)
            namespace = {"SEASON5_PATH": path, "_SEASON5_CACHE": None,
                         "_SEASON5_LOCK": threading.RLock(), "json": json, "os": os, "open": opened}
            choices = extract("_season5_choices", namespace)
            set_choice = extract("_set_season5", namespace)
            self.assertEqual(choices(), {"B2": 1})
            self.assertEqual(choices(), {"B2": 1})
            self.assertEqual(opened.call_count, 1)
            set_choice("B2", 3)
            self.assertEqual(choices(), {"B2": 3})

    def test_exp_all_games_are_cached_and_remember_updates_the_cache(self):
        with tempfile.TemporaryDirectory() as directory:
            path = str(Path(directory) / "multi_exp.json")
            Path(path).write_text('["B2"]', encoding="utf-8")
            opened = Mock(wraps=builtins.open)
            namespace = {"EXP_ALL_PATH": path, "_EXP_ALL_CACHE": None,
                         "_EXP_ALL_LOCK": threading.RLock(), "json": json, "os": os, "open": opened}
            games = extract("_exp_all_games", namespace)
            remember = extract("_remember_exp_all", namespace)
            self.assertEqual(games(), {"B2"})
            self.assertEqual(games(), {"B2"})
            self.assertEqual(opened.call_count, 1)
            remember("B2", False)
            remember("B4", True)
            self.assertEqual(games(), {"B4"})


if __name__ == "__main__":
    unittest.main()

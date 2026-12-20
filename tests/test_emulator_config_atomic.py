import ast
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch


SOURCE = Path(__file__).resolve().parents[1] / "app" / "app.py"


class InterruptedWriter:
    def __init__(self, file):
        self.file = file

    def write(self, text):
        self.file.write(text[:len(text) // 2])
        raise OSError("interrupted write")

    def writelines(self, lines):
        self.write("".join(lines))

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.file.close()


def interrupted_open(path, mode="r", **kwargs):
    file = open(path, mode, **kwargs)
    return InterruptedWriter(file) if mode == "w" else file


class EmulatorConfigAtomicTests(unittest.TestCase):
    def setUp(self):
        names = {"_ini_set", "_ensure_melonds_keyboard_defaults", "_toml_line_key", "_toml_force",
                 "_atomic_write_text"}
        nodes = [node for node in ast.parse(SOURCE.read_bytes()).body
                 if isinstance(node, ast.FunctionDef) and node.name in names]
        self.logged = Mock()
        self.namespace = {
            "os": os, "tempfile": tempfile, "_log_ignored": self.logged,
            "MELONDS_FPS": (60, 120, 30), "MELONDS_KEYBOARD_DEFAULTS": {"A": 88},
        }
        exec(compile(ast.Module(body=nodes, type_ignores=[]), str(SOURCE), "exec"), self.namespace)

    def test_interrupted_ini_write_preserves_original(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "config.ini"
            original = b"[ports.qt]\nmute=1\n"
            path.write_bytes(original)
            with patch.dict(self.namespace, open=interrupted_open):
                self.namespace["_ini_set"](path, "[ports.qt]", {"mute": "0"})
            self.assertEqual(path.read_bytes(), original)
            self.assertEqual(list(Path(work).iterdir()), [path])

    def test_interrupted_toml_write_preserves_original(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "melonDS.toml"
            original = b"[Instance0.Audio]\nVolume = 10\n"
            path.write_bytes(original)
            with patch.dict(self.namespace, open=interrupted_open):
                self.assertFalse(self.namespace["_ensure_melonds_keyboard_defaults"](work))
            self.logged.assert_called_once()
            self.assertEqual(path.read_bytes(), original)
            self.assertEqual(list(Path(work).iterdir()), [path])

import ast
import os
import shutil
import tempfile
import threading
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

APP = Path(__file__).resolve().parents[1] / "app" / "app.py"


def load():
    names = {"_shiny4_sync_pairs", "_shiny4_mtime"}
    nodes = [n for n in ast.parse(APP.read_bytes()).body if isinstance(n, ast.FunctionDef) and n.name in names]
    space = {"os": os, "shutil": shutil, "melonds_states": SimpleNamespace(seal=lambda path: None), "threading": threading}
    exec(compile(ast.Module(body=nodes, type_ignores=[]), str(APP), "exec"), space)
    return space["_shiny4_sync_pairs"]


class KeptCopyTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.src, self.dst = Path(folder.name) / "kept.sav", Path(folder.name) / "game.sav"
        self.dst.write_bytes(b"old")
        self.kept = {"pairs": [(str(self.src), str(self.dst))], "seen": {}, "backed": set()}

    def test_the_copy_is_on_disk_before_it_replaces_the_save(self):
        self.src.write_bytes(b"new save")
        order = []
        real = os.replace
        with mock.patch.object(os, "fsync", lambda _fd: order.append("fsync")), \
                mock.patch.object(os, "replace", lambda a, b: (order.append("replace"), real(a, b))):
            load()(self.kept)
        self.assertEqual(order, ["fsync", "replace"])
        self.assertEqual(self.dst.read_bytes(), b"new save")

    def test_an_empty_file_never_replaces_the_save(self):
        self.src.write_bytes(b"")
        load()(self.kept)
        self.assertEqual(self.dst.read_bytes(), b"old")
        self.src.write_bytes(b"new save")
        load()(self.kept)
        self.assertEqual(self.dst.read_bytes(), b"new save")


if __name__ == "__main__":
    unittest.main()

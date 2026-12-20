import ast
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


def atomic_writer():
    source = Path(__file__).resolve().parents[1] / "app" / "app.py"
    tree = ast.parse(source.read_bytes())
    node = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "_atomic_write_text")
    namespace = {"os": os, "tempfile": tempfile}
    exec(compile(ast.Module(body=[node], type_ignores=[]), str(source), "exec"), namespace)
    return namespace[node.name]


class MgbaAtomicBridgeTests(unittest.TestCase):
    def test_request_is_replaced_atomically_after_it_is_fully_written(self):
        write = atomic_writer()
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "request.txt"
            path.write_text("old", encoding="utf-8")
            real_replace = os.replace
            seen = []

            def replace(source, target):
                seen.append((Path(source).read_text(encoding="utf-8"), Path(target).read_text(encoding="utf-8")))
                return real_replace(source, target)

            with patch("os.replace", side_effect=replace):
                write(str(path), "cheat=apply")
            self.assertEqual(seen, [("cheat=apply", "old")])
            self.assertEqual(path.read_text(encoding="utf-8"), "cheat=apply")
            self.assertEqual(list(Path(directory).iterdir()), [path])


if __name__ == "__main__":
    unittest.main()

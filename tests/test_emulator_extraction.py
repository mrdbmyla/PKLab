import ast
import os
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


SOURCE = Path(__file__).resolve().parents[1] / "app" / "app.py"


class EmulatorExtractionTests(unittest.TestCase):
    def test_interrupted_executable_copy_is_not_reused(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            bundle = root / "bundle"
            bundle.mkdir()
            name = "emulator.exe"
            data = b"placeholder binary, never executed"
            (bundle / name).write_bytes(data)
            stable = root / "stable"
            target = stable / name
            namespace = {
                "os": os, "shutil": shutil, "tempfile": tempfile,
                "_resource_path": lambda file: root / file,
            }
            tree = ast.parse(SOURCE.read_bytes())
            node = next(n for n in tree.body if isinstance(n, ast.FunctionDef)
                        and n.name == "_ensure_file_extracted")
            exec(compile(ast.Module(body=[node], type_ignores=[]), str(SOURCE), "exec"), namespace)
            extract = namespace[node.name]

            def interrupted_copy(source, destination):
                Path(destination).write_bytes(Path(source).read_bytes()[:len(data) // 2])
                raise OSError("interrupted copy")

            with patch.object(shutil, "copy2", side_effect=interrupted_copy):
                with self.assertRaisesRegex(OSError, "interrupted copy"):
                    extract(stable, name, bundle.name)
            self.assertFalse(target.exists())
            self.assertEqual(list(stable.iterdir()), [])
            self.assertEqual(Path(extract(stable, name, bundle.name)), target)
            self.assertEqual(target.read_bytes(), data)
            self.assertEqual(list(stable.iterdir()), [target])

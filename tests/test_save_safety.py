import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import save_editor


class SaveSafetyTests(unittest.TestCase):
    def test_failed_replace_preserves_original_and_cleans_temp(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.sav"
            path.write_bytes(b"original")
            save = type("Save", (), {"gen": 2, "finish": lambda self: b"modified"})()
            with patch.object(os, "replace", side_effect=OSError("injected")):
                with self.assertRaises(OSError):
                    save_editor.write_save(save, str(path))
            self.assertEqual(path.read_bytes(), b"original")
            self.assertEqual(sorted(p.name for p in Path(directory).iterdir()), ["test.sav"])

    def test_success_preserves_original_backup(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.sav"
            path.write_bytes(b"original")
            save = type("Save", (), {"gen": 2, "finish": lambda self: b"modified"})()
            save_editor.write_save(save, str(path))
            self.assertEqual(path.read_bytes(), b"modified")
            self.assertEqual(Path(str(path) + ".bak").read_bytes(), b"original")


if __name__ == "__main__":
    unittest.main()

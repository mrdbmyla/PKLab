import ast
import os
import re
import tempfile
import unittest
from pathlib import Path

APP = Path(__file__).resolve().parents[1] / "app" / "app.py"


class AzaharSpeedConfigTests(unittest.TestCase):
    def test_vsync_is_off_so_speed_steps_are_not_capped(self):
        names = {"_prepare_azahar_config", "_ini_set", "_ini_has", "_atomic_write_text"}
        nodes = [n for n in ast.parse(APP.read_bytes()).body if isinstance(n, ast.FunctionDef) and n.name in names]
        self.assertEqual({n.name for n in nodes}, names)
        with tempfile.TemporaryDirectory() as work:
            ns = {"os": os, "re": re, "tempfile": tempfile, "AZAHAR_DIR": work, "IS_WIN": True, "_azahar_any_controller": lambda ini: None}
            exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
            ini = Path(work, "user", "config", "qt-config.ini")
            ini.parent.mkdir(parents=True)
            ini.write_text("[Renderer]\nuse_vsync\\default=true\nuse_vsync=true\n", encoding="utf-8")
            ns["_prepare_azahar_config"]()
            text = ini.read_text(encoding="utf-8")
            self.assertIn("use_vsync\\default=false", text)
            self.assertIn("use_vsync=false", text)
            self.assertNotIn("use_vsync=true", text)


if __name__ == "__main__":
    unittest.main()

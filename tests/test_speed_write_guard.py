import ast
import struct
import unittest
from pathlib import Path

APP = Path(__file__).resolve().parents[1] / "app" / "app.py"


def load():
    tree = ast.parse(APP.read_bytes())
    nodes = [n for n in tree.body if isinstance(n, (ast.FunctionDef, ast.ClassDef)) and n.name in ("_write_speed", "_SpeedTargetLost")]
    ns = {"struct": struct, "SPEED_STEPS": (1, 2, 5, 10, 20, 100)}
    exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
    return ns


class FakePm:
    def __init__(self, value):
        self.data = value
        self.writes = 0

    def read_bytes(self, addr, size):
        return self.data[:size]

    def write_bytes(self, addr, data, size):
        self.writes += 1
        self.data = data


class SpeedWriteGuardTests(unittest.TestCase):
    def test_writes_only_over_a_known_speed_value(self):
        ns = load()
        pm = FakePm(struct.pack("<d", 60.0))
        t = {"fmt": "<d", "base": 60.0, "addr": 0x1000, "pm": pm}
        ns["_write_speed"](t, 5)
        self.assertEqual(pm.data, struct.pack("<d", 300.0))
        pm.data = struct.pack("<d", 1234.5)
        with self.assertRaises(Exception):
            ns["_write_speed"](t, 5)
        self.assertEqual(pm.data, struct.pack("<d", 1234.5))
        self.assertEqual(pm.writes, 1)

    def test_keep_speed_forgets_a_lost_target(self):
        text = APP.read_text(encoding="utf-8")
        keep = text.split("def keep_emulator_speed():", 1)[1].split("\ndef ", 1)[0]
        self.assertIn("_SpeedTargetLost", keep)
        self.assertIn("_forget_speed_target()", keep)
        self.assertIn("X4_SPEED.pop", keep)


if __name__ == "__main__":
    unittest.main()

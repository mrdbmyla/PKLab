import ast
import io
import json
import unittest
from pathlib import Path

APP = Path(__file__).resolve().parents[1] / "app" / "app.py"


def method(name):
    tree = ast.parse(APP.read_bytes())
    for node in ast.walk(tree):
        if isinstance(node, ast.ClassDef):
            for item in node.body:
                if isinstance(item, ast.FunctionDef) and item.name == name:
                    return item
    raise LookupError(name)


def function(name):
    tree = ast.parse(APP.read_bytes())
    return next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == name)


class FakeRfile(io.BytesIO):
    def read(self, n=-1):
        if n is None or n < 0:
            raise AssertionError("unbounded read")
        return super().read(n)


class HttpBodyLimitTests(unittest.TestCase):
    def setUp(self):
        ns = {"json": json, "_log_ignored": lambda: None}
        exec(compile(ast.Module(body=[method("_read_json_body")], type_ignores=[]), "app.py", "exec"), ns)
        self.read = ns["_read_json_body"]

    def call(self, length, body=b'{"a": 1}'):
        self_ = type("H", (), {})()
        self_.headers = {"Content-Length": length}
        self_.rfile = FakeRfile(body)
        return self.read(self_)

    def test_valid_body(self):
        self.assertEqual(self.call(str(len(b'{"a": 1}'))), {"a": 1})

    def test_bad_lengths_never_read_unbounded(self):
        for length in ("-1", "abc", str(1 << 40), ""):
            with self.subTest(length=length):
                self.assertEqual(self.call(length), {})

    def test_menu_command_only_accepts_enabled_menu_ids(self):
        tree = [{"label": "File", "items": [{"label": "Open", "id": 40, "disabled": False},
                                            {"label": "Off", "id": 41, "disabled": True}]},
                {"separator": True}]
        posted = []
        user32 = type("U", (), {"IsWindow": staticmethod(lambda h: True),
                                "PostMessageW": staticmethod(lambda *a: posted.append(a[2]))})
        ns = {"CURRENT_ENGINE_KEY": "mgba", "CURRENT_CANVAS_HWND": 5, "CURRENT_EMBEDDED_HMENU": 9,
              "_user32": lambda: user32, "WM_COMMAND": 0x111, "get_embedded_menu": lambda: tree}
        nodes = [function("send_embedded_menu_command")]
        if any(isinstance(n, ast.FunctionDef) and n.name == "_menu_ids" for n in ast.parse(APP.read_bytes()).body):
            nodes.insert(0, function("_menu_ids"))
        exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
        send = ns["send_embedded_menu_command"]
        self.assertTrue(send(40))
        self.assertFalse(send(41))
        self.assertFalse(send(999))
        self.assertEqual(posted, [40])


if __name__ == "__main__":
    unittest.main()

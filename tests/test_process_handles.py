import ast
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import nds_mem

APP = Path(__file__).resolve().parents[1] / "app" / "app.py"


def load(names, namespace):
    tree = ast.parse(APP.read_bytes())
    nodes = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in names]
    exec(compile(ast.Module(body=nodes, type_ignores=[]), str(APP), "exec"), namespace)
    return namespace


class FakePm:
    def __init__(self):
        self.closed = 0

    def close_process(self):
        self.closed += 1


class NdsMemoryCloseTests(unittest.TestCase):
    def test_close_releases_the_handle_once(self):
        mem = nds_mem.NdsMemory("melonDS.exe", 1)
        pm = mem.pm = FakePm()
        mem.close()
        mem.close()
        self.assertEqual(pm.closed, 1)
        self.assertIsNone(mem.pm)


class Shiny4ReaderHandleTests(unittest.TestCase):
    def setUp(self):
        self.created = []
        self.clock = [100.0]
        test = self

        class Memory:
            def __init__(self, name, pid):
                self.pid, self.pm = pid, FakePm()
                test.created.append(self)

            def attach(self):
                pass

            def close(self):
                self.pm.closed += 1

        self.ns = load({"_shiny4_read", "_shiny4_forget"}, {
            "SHINY4_READERS": {}, "SHINY4_RETRY": {}, "NdsMemory": Memory,
            "NdsReader": SimpleNamespace(find_main_ram=lambda mem: None, locate=lambda mem, found: None),
            "time": SimpleNamespace(time=lambda: self.clock[0]), "_shiny4_mon": lambda m: m})

    def test_failed_attach_closes_the_process_handle(self):
        self.assertEqual(self.ns["_shiny4_read"](7)["ready"], False)
        self.assertEqual([m.pm.closed for m in self.created], [1])

    def test_retries_are_spaced_while_the_game_is_not_found(self):
        for _ in range(4):
            self.ns["_shiny4_read"](7)
            self.clock[0] += 0.25
        self.assertEqual(len(self.created), 1)
        self.clock[0] += 1.0
        self.ns["_shiny4_read"](7)
        self.assertEqual(len(self.created), 2)

    def test_forget_closes_kept_readers(self):
        pm = FakePm()
        self.ns["SHINY4_READERS"].update({7: SimpleNamespace(mem=SimpleNamespace(close=lambda: pm.close_process()))})
        self.ns["_shiny4_forget"]()
        self.assertEqual(pm.closed, 1)
        self.assertEqual(self.ns["SHINY4_READERS"], {})


if __name__ == "__main__":
    unittest.main()

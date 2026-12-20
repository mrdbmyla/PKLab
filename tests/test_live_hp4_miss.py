import ast
import struct
import unittest
from pathlib import Path
from types import SimpleNamespace


def live_hp4_function(clock):
    source = Path(__file__).resolve().parents[1] / "app" / "nds_reader.py"
    tree = ast.parse(source.read_bytes())
    cls = next(n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == "NdsReader")
    method = next(n for n in cls.body if isinstance(n, ast.FunctionDef) and n.name == "_apply_live_hp4")
    namespace = {"struct": struct, "time": SimpleNamespace(time=lambda: clock[0]),
                 "NDS_RAM": 0x02000000, "NDS_RAM_SIZE": 16}
    exec(compile(ast.Module(body=[method], type_ignores=[]), str(source), "exec"), namespace)
    return namespace[method.name]


class LiveHp4MissTests(unittest.TestCase):
    def test_failed_pid_lookup_stops_scanning_after_three_attempts(self):
        clock = [10.0]
        apply = live_hp4_function(clock)

        class FakeReader:
            def __init__(self):
                self.live_hp = {}
                self.live_miss = {}
                self.live_scan_at = 0.0
                self.reads = 0

            def host(self, address):
                return address

            def _live_at4(self, base, mon):
                return None

            def read(self, address, length):
                return bytes(length)

            class pm:
                reads = 0

                @classmethod
                def read_bytes(cls, address, length):
                    cls.reads += 1
                    return bytes(length)

        reader = FakeReader()
        mon = {"pid": 0x12345678}
        for _ in range(5):
            apply(reader, [mon])
            clock[0] += 2
        self.assertEqual(reader.live_miss[mon["pid"]], 3)
        self.assertEqual(reader.pm.reads, 3)


if __name__ == "__main__":
    unittest.main()

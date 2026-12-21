import ast
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "app"))
import osdep

NAMES = ("_write_emulator_pid_file", "_read_emulator_pid_file", "_kill_stale_emulator", "_clear_emulator_pid_file")


def load(path, killed):
    tree = ast.parse((ROOT / "app" / "app.py").read_bytes())
    nodes = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in NAMES]
    fake = type("O", (), {"process_start": staticmethod(osdep.process_start),
                          "kill_pid": staticmethod(lambda pid, name: killed.append((pid, name)))})
    ns = {"os": os, "osdep": fake, "EMULATOR_PID_FILE": path, "_log_ignored": lambda: None}
    exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
    return ns


class EmulatorPidFileTests(unittest.TestCase):
    def test_process_start_is_stable_and_specific(self):
        me = osdep.process_start(os.getpid())
        self.assertIsNotNone(me)
        self.assertEqual(me, osdep.process_start(os.getpid()))
        child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(5)"])
        try:
            time.sleep(0.05)
            self.assertNotEqual(osdep.process_start(child.pid), me)
        finally:
            child.kill()
            child.wait()
        self.assertIsNone(osdep.process_start(2 ** 30))

    def test_stale_kill_requires_matching_start_time(self):
        path = os.path.join(tempfile.mkdtemp(), ".emulator_pid")
        killed = []
        ns = load(path, killed)
        ns["_write_emulator_pid_file"](os.getpid(), "melonDS.exe")
        self.assertEqual(ns["_read_emulator_pid_file"]()[:2], (os.getpid(), "melonDS.exe"))
        ns["_kill_stale_emulator"]()
        self.assertEqual(killed, [(os.getpid(), "melonDS.exe")])
        with open(path, "w") as f:
            f.write(f"{os.getpid()}:melonDS.exe:12345")
        ns["_kill_stale_emulator"]()
        self.assertEqual(len(killed), 1)
        self.assertFalse(os.path.exists(path))


if __name__ == "__main__":
    unittest.main()

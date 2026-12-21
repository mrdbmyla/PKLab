import ast
import struct
import unittest
from pathlib import Path

APP = Path(__file__).resolve().parents[1] / "app" / "app.py"


def load(names, ns):
    tree = ast.parse(APP.read_bytes())
    nodes = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in names]
    exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
    return ns


class _Stop(Exception):
    pass


class BackgroundLoopTests(unittest.TestCase):
    def test_pad_loop_survives_a_failing_rescan(self):
        calls = {"pads": 0, "sleep": 0}

        def pads(api):
            calls["pads"] += 1
            if calls["pads"] == 2:
                return {1}
            if calls["pads"] == 3:
                raise OSError("pad")
            return set()

        def sleep(_):
            calls["sleep"] += 1
            if calls["sleep"] > 6:
                raise _Stop

        proc = type("P", (), {"poll": lambda self: None})()
        ns = {"IS_WIN": False, "connected_pads": pads, "time": type("T", (), {"sleep": staticmethod(sleep), "time": staticmethod(lambda: 100.0)}),
              "PAD_STATE": {"restarting": False, "last": 0.0}, "CURRENT_EMULATOR_PROC": proc, "CURRENT_ENGINE_KEY": "melonds",
              "PAD_RESTART_ENGINES": ("melonds",), "_restart_for_pad": lambda: None, "_speed_log": lambda m: None,
              "_log_ignored": lambda: None, "_pad_api": lambda: {}}
        load(("_pad_hotplug_loop",), ns)
        with self.assertRaises(_Stop):
            ns["_pad_hotplug_loop"]()
        self.assertFalse(ns["PAD_STATE"]["restarting"])

    def test_shiny4_hunt_resets_its_flag_after_an_error(self):
        clock = [0.0]

        def now():
            clock[0] += 400
            return clock[0]

        def mems():
            raise RuntimeError("mems")

        shiny4 = type("S", (), {"active": staticmethod(lambda: True), "S": {"gen": 1}})
        ns = {"struct": struct, "shiny4": shiny4, "SHINY4_RNG": {}, "SHINY4_RNG_HUNT": {"gen": 1}, "STATE": None,
              "_shiny4_rng_load": lambda: {}, "_shiny4_mems": mems, "_log_ignored": lambda: None,
              "time": type("T", (), {"sleep": staticmethod(lambda s: None), "time": staticmethod(now)})}
        load(("_shiny4_hunt", "_shiny4_hunt_scan"), ns)
        ns["_shiny4_hunt"](1, "B2", 8)
        self.assertIsNone(ns["SHINY4_RNG_HUNT"]["gen"])

    def test_speed_watchdog_reset_is_guarded(self):
        text = APP.read_text(encoding="utf-8")
        loop = text.split("def _speed_watchdog_loop():", 1)[1].split("\ndef ", 1)[0]
        block = loop[loop.index("if bad:"):]
        self.assertLess(block.index("try:"), block.index("set_emulator_speed(1)"))


if __name__ == "__main__":
    unittest.main()

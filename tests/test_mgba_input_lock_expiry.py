import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class MgbaInputLockExpiryTests(unittest.TestCase):
    def test_lua_ignores_a_stale_social_lock(self):
        for name in ("mgba_gen2_bridge.lua", "mgba_gen3_bridge.lua"):
            text = (ROOT / name).read_text(encoding="utf-8")
            block = text.split("local socialInputLocked = false", 1)[1].split('callbacks:add("keysRead"', 1)[0]
            with self.subTest(name=name):
                self.assertIn("os.time()", block)
                self.assertRegex(block, r"<=\s*5")

    def test_app_refreshes_and_clears_the_lock(self):
        text = (ROOT / "app" / "app.py").read_text(encoding="utf-8")
        setter = text.split("def _set_mgba_input_lock(locked):", 1)[1].split("\ndef ", 1)[0]
        self.assertIn("time.time()", setter)
        loop = text.split("def poll_loop(state):", 1)[1].split("\ndef ", 1)[0]
        self.assertIn("_refresh_mgba_input_lock()", loop)
        main = text.split("def main():", 1)[1]
        self.assertRegex(main[:main.index("state = State()")], r"_set_mgba_input_lock\(False\)")


if __name__ == "__main__":
    unittest.main()

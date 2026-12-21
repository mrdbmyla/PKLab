import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class MgbaRealtimeCapTests(unittest.TestCase):
    def test_snapshots_and_lock_checks_are_capped_per_second(self):
        for name in ("mgba_gen2_bridge.lua", "mgba_gen3_bridge.lua"):
            text = (ROOT / name).read_text(encoding="utf-8")
            snap = text.split("local frameCount = 0", 1)[1].split("\nend)", 1)[0]
            lock = text.split("local socialInputLocked = false", 1)[1].split('callbacks:add("keysRead"', 1)[0]
            with self.subTest(name=name):
                self.assertRegex(snap, r"realtimeBudget\(PUBLISH_BUDGET\)")
                self.assertRegex(lock, r"realtimeBudget\(LOCK_BUDGET\)")
                self.assertRegex(text, r"PUBLISH_BUDGET = \{per = 8")
                self.assertRegex(text, r"LOCK_BUDGET = \{per = 15")
                self.assertIsNone(re.search(r"os\.clock\(\)", snap + lock))


if __name__ == "__main__":
    unittest.main()

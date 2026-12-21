import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class MgbaBagMissTests(unittest.TestCase):
    def test_failed_bag_scan_is_not_repeated_every_snapshot(self):
        text = (ROOT / "mgba_gen3_bridge.lua").read_text(encoding="utf-8")
        body = text.split("local function resolveBag(", 1)[1].split("\nend", 1)[0]
        scan = body.index("for addr = 0x03000000, 0x03007FFC, 4 do")
        self.assertLess(body.index("bagMiss.sb1 == saveBlock1"), scan)
        self.assertIn("bagMiss = {sb1 = saveBlock1, at = os.time()}", body[scan:])


if __name__ == "__main__":
    unittest.main()

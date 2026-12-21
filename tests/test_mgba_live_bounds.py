import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class LiveBoundsTests(unittest.TestCase):
    def test_gen3_peek_and_swap_are_bounded(self):
        text = (ROOT / "mgba_gen3_bridge.lua").read_text(encoding="utf-8")
        body = text[text.index("local function liveRequest"):text.index("local function runCheat")]
        self.assertIn("0x02040000", text)
        self.assertIn("0x03008000", text)
        peek = body[body.index('"^peek:'):body.index('"^swap:')]
        swap = body[body.index('"^swap:'):]
        self.assertRegex(peek, r"liveRange\(")
        self.assertRegex(peek, r"0x1000")
        self.assertRegex(swap, r"liveRange\(")
        self.assertRegex(swap, r"#new\s*%\s*2")
        self.assertIsNone(re.search(r"return true, livePeek\(tonumber", body))


if __name__ == "__main__":
    unittest.main()

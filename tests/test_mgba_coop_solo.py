import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class MgbaCoopSoloTests(unittest.TestCase):
    def test_gen3_skips_player_look_search_without_coop_session(self):
        text = (ROOT / "mgba_gen3_bridge.lua").read_text(encoding="utf-8")
        step = text.split("local function coopStep()", 1)[1].split("\nend", 1)[0]
        self.assertIn("coop.stamp == nil", step)
        self.assertLess(step.index("coop.stamp == nil"), step.index("coopTrack("))
        self.assertLess(step.index("coopRead()"), step.index("coop.stamp == nil"))


if __name__ == "__main__":
    unittest.main()

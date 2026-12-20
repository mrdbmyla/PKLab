import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


class MgbaLuaScheduleTests(unittest.TestCase):
    def test_social_input_lock_is_checked_every_four_frames(self):
        for name in ("mgba_gen2_bridge.lua", "mgba_gen3_bridge.lua"):
            text = (ROOT / name).read_text(encoding="utf-8")
            block = text.split("local socialInputLocked = false", 1)[1].split('callbacks:add("keysRead"', 1)[0]
            self.assertRegex(block, r"socialFrameCount\s*%\s*4\s*==\s*0", name)

    def test_snapshots_are_scheduled_by_frames_not_process_cpu_time(self):
        for name in ("mgba_gen2_bridge.lua", "mgba_gen3_bridge.lua"):
            text = (ROOT / name).read_text(encoding="utf-8")
            block = text.split("local frameCount = 0", 1)[1].split("\nend)", 1)[0]
            self.assertIn("frameCount % 15 == 0", block, name)
            self.assertNotIn("os.clock()", block, name)


if __name__ == "__main__":
    unittest.main()

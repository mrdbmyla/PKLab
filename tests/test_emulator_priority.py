import unittest
from pathlib import Path

APP = Path(__file__).resolve().parents[1] / "app" / "app.py"


class EmulatorPriorityTests(unittest.TestCase):
    def test_only_uncapped_speed_lowers_priority(self):
        text = APP.read_text(encoding="utf-8")
        body = text.split("def set_emulator_speed(speed):", 1)[1].split("\ndef ", 1)[0]
        self.assertIn("_set_emulator_priority(speed >= 100)", body)
        self.assertNotIn("_set_emulator_priority(speed > 1)", body)


if __name__ == "__main__":
    unittest.main()

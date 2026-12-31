import re
import unittest
from pathlib import Path

CSS = (Path(__file__).resolve().parents[1] / "data" / "social.css").read_text(encoding="utf-8")


class FriendCardButtons(unittest.TestCase):
    def test_long_labels_wrap_inside_the_button(self):
        rule = re.search(r"\.social-card-pair \.bar-btn \{([^}]*)\}", CSS).group(1)
        self.assertIn("white-space: normal", rule)
        self.assertIn("height: auto", rule)


if __name__ == "__main__":
    unittest.main()

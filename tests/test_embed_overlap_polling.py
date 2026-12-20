import unittest
from pathlib import Path


class EmbedOverlapPollingTests(unittest.TestCase):
    def test_overlap_fallback_poll_is_one_second_and_event_driven_checks_remain(self):
        source = Path(__file__).resolve().parents[1] / "pklab.html"
        text = source.read_text(encoding="utf-8").rsplit("<script>", 1)[1].split("</script>", 1)[0]
        self.assertRegex(text, r"setInterval\(check,\s*1000\)")
        self.assertIn("new MutationObserver(soon)", text)
        self.assertIn('["click", "keyup", "transitionend", "animationend"]', text)


if __name__ == "__main__":
    unittest.main()

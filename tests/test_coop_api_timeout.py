import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class CoopApiTimeoutTests(unittest.TestCase):
    def test_only_quick_coop_reads_time_out(self):
        text = (ROOT / "data" / "social.js").read_text(encoding="utf-8")
        match = re.search(r"const COOP_QUICK = new Set\(\[([^\]]*)\]\)", text)
        self.assertIsNotNone(match)
        quick = set(re.findall(r'"(\w+)"', match.group(1)))
        self.assertTrue({"list", "talk", "trade_state", "spectate_list", "spectate_chat", "collision"} <= quick)
        self.assertFalse(quick & {"create", "join", "validate", "close", "invite", "trade_offer", "trade_accept"})
        body = text.split("async function coopApi(", 1)[1].split("\n    }\n", 1)[0]
        self.assertIn("COOP_QUICK.has(action)", body)

    def test_shiny4_status_ignores_non_object_replies(self):
        html = (ROOT / "pklab.html").read_text(encoding="utf-8")
        body = html.split("const shiny4Refresh = guardedRefresh(", 1)[1].split("shiny4Active = ", 1)[0]
        self.assertIn('typeof d !== "object"', body)


if __name__ == "__main__":
    unittest.main()

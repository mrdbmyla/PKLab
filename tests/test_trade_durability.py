import ast
import hashlib
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from social_relay import SocialError
from coop_trade_any import AnyTrades


class TradeDurabilityTests(unittest.TestCase):
    def test_disk_must_match_expected_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.sav"
            path.write_bytes(b"old")
            record = {"applied": True, "save": str(path), "durable_after": hashlib.sha256(b"new").hexdigest()}
            trades = AnyTrades(Mock())
            self.assertFalse(trades.saved_live(record))
            path.write_bytes(b"new")
            self.assertTrue(trades.saved_live(record))
            del record["durable_after"]
            self.assertFalse(trades.saved_live(record))

    def test_live_trade_keeps_journal_until_saved(self):
        source = Path(__file__).resolve().parents[1] / "app" / "app.py"
        tree = ast.parse(source.read_bytes())
        node = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "_coop_trade_resume_live")
        files, trades, social = Mock(), Mock(), Mock()
        trades.saved_live.return_value = False
        namespace = {"_TRADE_FILES": files, "_ANY_TRADES": trades, "SOCIAL": social, "SocialError": SocialError}
        exec(compile(ast.Module(body=[node], type_ignores=[]), str(source), "exec"), namespace)
        record = {"session": "s", "peer": "p", "trade": "t", "applied": True, "revision": 1}
        state = {"phase": "committed", "me": "m"}
        social.coop_trade.return_value = state
        result = namespace[node.name](record, state)
        social.coop_trade.assert_not_called()
        files.finish.assert_not_called()
        self.assertTrue(result["savePending"])


if __name__ == "__main__":
    unittest.main()

import ast
import hashlib
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from social_relay import SocialError
from coop_trade_any import AnyTrades
import coop_trade_files


class TradeDurabilityTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "test.sav"
        self.path.write_bytes(b"before trade")
        os.utime(self.path, ns=(1_000_000_000, 1_000_000_000))
        self.record = {"applied": True, "save": str(self.path), "live_stamp": 1_000_000_000,
                       "disk_before": hashlib.sha256(b"before trade").hexdigest()}
        self.trades = AnyTrades(Mock())

    def game_saves(self, data, when=2_000_000_000):
        self.path.write_bytes(data)
        os.utime(self.path, ns=(when, when))

    def test_not_saved_until_the_game_rewrites_the_save(self):
        self.assertFalse(self.trades.saved_live(self.record))

    def test_in_game_save_with_other_changes_counts_as_saved(self):
        self.game_saves(b"after trade, playtime +42s")
        self.assertTrue(self.trades.saved_live(self.record))

    def test_rewrite_with_the_old_content_is_not_saved(self):
        self.game_saves(b"before trade")
        self.assertFalse(self.trades.saved_live(self.record))

    def test_not_applied_is_never_saved(self):
        self.game_saves(b"after trade")
        self.record["applied"] = False
        self.assertFalse(self.trades.saved_live(self.record))

    def test_apply_live_records_the_disk_state_before_writing_ram(self):
        live = Mock()
        live.read.return_value = b"\x00"
        self.trades._live_exchange = Mock(return_value=(None, [(0x100, b"\x00", b"\x01")], b"x"))
        self.trades.files = Mock()
        record = {"save": str(self.path)}
        self.trades.apply_live(record, {}, "me", live)
        self.assertEqual(record["live_stamp"], 1_000_000_000)
        self.assertEqual(record["disk_before"], hashlib.sha256(b"before trade").hexdigest())
        live.apply.assert_called_once()

    def test_apply_live_resumes_only_changes_that_are_still_before(self):
        live = Mock()
        live.read.side_effect = [b"\x01", b"\x00"]
        self.trades.files = Mock()
        self.trades._live_exchange = Mock(side_effect=AssertionError("must not recalculate"))
        record = {"changes": [(0x10, "00", "01"), (0x20, "00", "02")]}
        self.trades.apply_live(record, {}, "me", live)
        live.apply.assert_called_once_with([(0x20, b"\x00", b"\x02")])
        self.assertTrue(record["applied"])
        self.trades._live_exchange.assert_not_called()

    def test_apply_live_refuses_a_zone_changed_to_neither_before_nor_after(self):
        live = Mock()
        live.read.side_effect = [b"\x01", b"\xff"]
        self.trades._live_exchange = Mock(side_effect=AssertionError("must not recalculate"))
        record = {"changes": [(0x10, "00", "01"), (0x20, "00", "02")]}
        with self.assertRaises(SocialError):
            self.trades.apply_live(record, {}, "me", live)
        self.trades._live_exchange.assert_not_called()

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

    def test_trade_files_saved_rejects_the_unchanged_before_state_at_the_same_mtime(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "save.sav"
            path.write_bytes(b"same save")
            os.utime(path, ns=(1_000_000_000, 1_000_000_000))
            files = coop_trade_files.TradeFiles(directory)
            record = {"save": str(path), "words": [], "regions": [], "live_token": "token",
                      "live_stamp": 1_000_000_000}
            with patch.object(coop_trade_files, "_sv"), patch.object(coop_trade_files, "_journal_regions",
                                                                      return_value=[]), \
                    patch.object(coop_trade_files, "_matches", side_effect=[False, True]):
                self.assertFalse(files.saved(record, "token"))


if __name__ == "__main__":
    unittest.main()

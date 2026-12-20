import ast
import hashlib
import json
import os
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from social_relay import SocialError
from coop_trade_any import AnyTrades, selected, _raw_identity
import save_gen2
import coop_trade_files


class TradeDurabilityTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "test.sav"
        self.path.write_bytes(b"before trade")
        os.utime(self.path, ns=(1_000_000_000, 1_000_000_000))
        self.record = {"applied": True, "save": str(self.path), "live_stamp": 1_000_000_000,
                       "disk_before": hashlib.sha256(b"before trade").hexdigest(),
                       "game": "CRYSTAL", "expected": {"gen": 2, "money": 0}}
        self.trades = AnyTrades(Mock())

    def game_saves(self, data, when=2_000_000_000):
        self.path.write_bytes(data)
        os.utime(self.path, ns=(when, when))

    def test_not_saved_until_the_game_rewrites_the_save(self):
        self.assertFalse(self.trades.saved_live(self.record))

    def apply_trade(self, save, selection, incoming):
        self.game_saves(save.finish(), 1_000_000_000)
        live = Mock()
        live.snapshot.return_value = save.finish()
        live.changes.return_value = [(1, b"a", b"b")]
        outgoing = selected(save, selection) if selection else None
        record = {"save": str(self.path), "game": "CRYSTAL", "peer": "peer", "selection": selection, "offer": outgoing}
        with patch("coop_trade_any.tables", return_value=({}, {}, None)):
            self.trades.apply_live(record, {"offers": {"me": outgoing, "peer": incoming}}, "me", live)
        self.record = json.loads(json.dumps(record))
        return save_gen2.Gen2Save(live.changes.call_args.args[1], "C")

    def place(self, save, slot, tid, species=25):
        raw = bytearray(48)
        raw[0], raw[7], raw[31] = species, tid, 10
        save_gen2.place_mon(save, slot, raw, bytes(11), bytes(11), False, lambda: None)

    def test_count_clones_and_require_an_additional_gift(self):
        selection = {"kind": "pokemon", "slot": "p:0"}
        for sent, received in ((1, 1), (1, 2), (None, 1)):
            with self.subTest(sent=sent, received=received):
                save = save_gen2.Gen2Save(bytes(0x8000), "C")
                self.place(save, ("party", 0), received)
                incoming = selected(save, selection)
                self.place(save, ("party", 0), sent or 3)
                self.place(save, ("box", 0, 0), 1)
                updated = self.apply_trade(save, selection if sent else None, incoming)
                updated.raw[updated.at("time") + 3] = 42
                self.game_saves(updated.finish())
                self.assertTrue(self.trades.saved_live(self.record))
                if not sent:
                    save.raw[save.at("time") + 3] = 42
                    self.game_saves(save.finish())
                    self.assertFalse(self.trades.saved_live(self.record))

    def test_disk_must_have_received_identity_and_no_sent_pokemon(self):
        save = save_gen2.Gen2Save(bytes(0x8000), "C")
        selection = {"kind": "pokemon", "slot": "p:0"}

        self.place(save, ("party", 0), 2)
        incoming = selected(save, selection)
        self.place(save, ("party", 0), 1)
        updated = self.apply_trade(save, selection, incoming)
        self.place(save, ("party", 0), 3)
        self.game_saves(save.finish())
        self.assertFalse(self.trades.saved_live(self.record))
        save = updated
        save.raw[save.at("time") + 3] = 42
        self.game_saves(save.finish())
        self.assertTrue(self.trades.saved_live(self.record))
        self.place(save, ("box", 0, 0), 1)
        self.game_saves(save.finish())
        self.assertFalse(self.trades.saved_live(self.record))

    def test_evolution_keeps_identity_but_different_trainer_does_not(self):
        save = save_gen2.Gen2Save(bytes(0x8000), "C")
        self.place(save, ("party", 0), 9)
        incoming = selected(save, {"kind": "pokemon", "slot": "p:0"})
        self.place(save, ("party", 0), 1)
        updated = self.apply_trade(save, None, incoming)
        self.place(updated, ("party", 1), 9, 26)
        self.game_saves(updated.finish())
        self.assertTrue(self.trades.saved_live(self.record))
        self.place(updated, ("party", 1), 8, 26)
        self.game_saves(updated.finish())
        self.assertFalse(self.trades.saved_live(self.record))

    def test_pid_or_ec_needs_trainer_id(self):
        for gen in range(3, 8):
            mon = dict(species=25, tid=1, sid=2, pid=3, ec=4)
            with self.subTest(gen=gen), patch("coop_trade_any._decode", return_value=mon):
                original = _raw_identity(gen, bytes(80))
                mon["species"] = 26
                self.assertEqual(original, _raw_identity(gen, bytes(80)))
                mon["sid"] += 1
                self.assertNotEqual(original, _raw_identity(gen, bytes(80)))

    def test_disk_must_match_both_balances(self):
        save = save_gen2.Gen2Save(bytes(0x8000), "C")
        save_gen2.set_bag(save, {"items": [(18, 2)]})
        updated = self.apply_trade(save, {"kind": "item", "item": 18, "count": 2}, {"kind": "money", "count": 25})
        self.game_saves(updated.finish())
        self.assertTrue(self.trades.saved_live(self.record))
        save_gen2.set_money(updated, 0)
        self.game_saves(updated.finish())
        self.assertFalse(self.trades.saved_live(self.record))
        save_gen2.set_money(save, 25)
        self.game_saves(save.finish())
        self.assertFalse(self.trades.saved_live(self.record))

    def test_partial_credit_requires_an_independent_debit(self):
        for item_received in (False, True):
            with self.subTest(item_received=item_received):
                save = save_gen2.Gen2Save(bytes(0x8000), "C")
                save_gen2.set_money(save, 500)
                save_gen2.set_bag(save, {"items": [(18, 5)]})
                money = {"kind": "money", "count": 100}
                item = {"kind": "item", "item": 18, "count": 5}
                outgoing, incoming = (money, item) if item_received else (item, money)
                updated = self.apply_trade(save, outgoing, incoming)
                if item_received:
                    save_gen2.set_bag(updated, {"items": [(18, 9)]})
                else:
                    save_gen2.set_money(updated, 590)
                self.game_saves(updated.finish())
                self.assertTrue(self.trades.saved_live(self.record))
                if item_received:
                    save_gen2.set_money(updated, 500)
                else:
                    save_gen2.set_bag(updated, {"items": [(18, 5)]})
                self.game_saves(updated.finish())
                self.assertFalse(self.trades.saved_live(self.record))
                self.apply_trade(save, None, incoming)
                self.game_saves(updated.finish())
                self.assertFalse(self.trades.saved_live(self.record))

    def test_missing_proof_cannot_confirm_trade(self):
        self.game_saves(bytes(0x8000))
        del self.record["expected"]
        self.assertFalse(self.trades.saved_live(self.record))
        del self.record["live_stamp"]
        self.assertFalse(self.trades.saved_live(self.record))

    def test_explicit_resolution_is_bound_to_trade_revision_and_disk(self):
        source = Path(__file__).resolve().parents[1] / "app" / "app.py"
        tree = ast.parse(source.read_bytes())
        nodes = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in
                 ("_coop_trade_generic", "_coop_trade_resume_live", "_coop_trade_menu")]
        social, files = Mock(), self.trades.files
        state = {"phase": "committed", "id": "t", "revision": 1, "me": "m", "offers": {}, "done": []}
        social.coop_trade.return_value = state
        namespace = {"_TRADE_FILES": files, "_ANY_TRADES": self.trades, "SOCIAL": social, "SocialError": SocialError,
                     "_SAVE_LAUNCH_LOCK": threading.Lock(), "_COOP_HUNT": None, "BW2_REVISIONS": {},
                     "coop_any": Mock(), "_generic_trade_live": Mock(return_value=None)}
        exec(compile(ast.Module(body=nodes, type_ignores=[]), str(source), "exec"), namespace)
        self.record.update(session="s", peer="p", trade="t", prepared=True, revision=1, generic=True, live=True)
        files.get.return_value = self.record
        data = dict(action="trade_resolve", session="s", peer="p", trade="t", revision=1, decision="confirm")
        save = save_gen2.Gen2Save(bytes(0x8000), "C")
        save_gen2.set_money(save, 10)
        self.game_saves(save.finish())
        resume, menu = namespace["_coop_trade_resume_live"], namespace["_coop_trade_menu"]
        pending = resume(self.record, state)
        self.assertTrue(pending["savePending"])
        data["proof"] = pending["resolution"]
        for bad in (dict(trade="u"), dict(revision=2), dict(decision=""), dict(proof="wrong")):
            with self.assertRaises(SocialError):
                menu({**data, **bad})
        save_gen2.set_money(save, 11)
        self.game_saves(save.finish())
        with self.assertRaises(SocialError):
            menu(data)
        files.finish.assert_not_called()
        self.record["offer"] = {"kind": "money", "count": 10}
        data["proof"] = resume(self.record, state)["resolution"]
        self.assertTrue(data["proof"])
        with self.assertRaises(SocialError):
            menu({**data, "decision": "waive"})
        menu(data)
        files.finish.assert_called_once_with(self.record)
        self.assertEqual([call.args[0] for call in social.coop_trade.call_args_list].count("done"), 1)

    def test_old_journal_without_proof_gets_the_explicit_resolution_after_a_new_save(self):
        source = Path(__file__).resolve().parents[1] / "app" / "app.py"
        tree = ast.parse(source.read_bytes())
        nodes = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in
                 ("_coop_trade_generic", "_coop_trade_resume_live", "_coop_trade_menu")]
        social, files = Mock(), self.trades.files
        state = {"phase": "committed", "id": "t", "revision": 1, "me": "m", "offers": {}, "done": []}
        social.coop_trade.return_value = state
        namespace = {"_TRADE_FILES": files, "_ANY_TRADES": self.trades, "SOCIAL": social, "SocialError": SocialError,
                     "_SAVE_LAUNCH_LOCK": threading.Lock(), "_COOP_HUNT": None, "BW2_REVISIONS": {},
                     "coop_any": Mock(), "_generic_trade_live": Mock(return_value=None)}
        exec(compile(ast.Module(body=nodes, type_ignores=[]), str(source), "exec"), namespace)
        resume, menu = namespace["_coop_trade_resume_live"], namespace["_coop_trade_menu"]
        save = save_gen2.Gen2Save(bytes(0x8000), "C")
        for missing in (("expected",), ("expected", "live_stamp", "disk_before")):
            with self.subTest(missing=missing):
                files.reset_mock()
                social.coop_trade.reset_mock()
                record = {"applied": True, "save": str(self.path), "game": "CRYSTAL", "live_stamp": 1_000_000_000,
                          "disk_before": hashlib.sha256(b"before trade").hexdigest(), "session": "s", "peer": "p",
                          "trade": "t", "prepared": True, "revision": 1, "generic": True, "live": True,
                          "changes": [(1, "61", "62")]}
                for key in missing:
                    record.pop(key, None)
                files.get.return_value = record
                save_gen2.set_money(save, 10)
                self.game_saves(save.finish(), 1_000_000_000)
                pending = resume(record, state)
                self.assertTrue(pending["savePending"])
                self.assertIsNone(pending["resolution"])
                save_gen2.set_money(save, 11)
                self.game_saves(save.finish())
                pending = resume(record, state)
                self.assertTrue(pending["savePending"])
                self.assertTrue(pending["resolution"])
                files.finish.assert_not_called()
                menu(dict(action="trade_resolve", session="s", peer="p", trade="t", revision=1, decision="waive",
                          proof=pending["resolution"]))
                files.finish.assert_called_once_with(record)

    def resolve(self, decision="confirm"):
        record = dict(self.record, live=True, prepared=True, revision=1, session="s", peer="peer", trade="t")
        state = {"id": "t", "revision": 1, "phase": "committed", "me": "me", "offers": {"me": record.get("offer")}}
        data = {"decision": decision, "proof": self.trades.disk_proof(record, manual=True), "session": "s",
                "peer": "peer", "trade": "t", "revision": 1}
        try:
            self.trades.resolve_live(record, state, data)
            return "accepted"
        except SocialError as error:
            return str(error)

    def test_manual_confirmation_needs_the_traded_pokemon_on_disk(self):
        save = save_gen2.Gen2Save(bytes(0x8000), "C")
        self.place(save, ("party", 0), 1)
        self.place(save, ("party", 1), 1, 16)
        other = save_gen2.Gen2Save(bytes(0x8000), "C")
        self.place(other, ("party", 0), 7, 133)
        incoming = selected(other, {"kind": "pokemon", "slot": "p:0"})
        before = save_gen2.Gen2Save(save.finish(), "C")
        self.apply_trade(save, {"kind": "pokemon", "slot": "p:0"}, incoming)
        before.raw[before.at("time") + 3] = 42
        self.game_saves(before.finish())
        self.assertFalse(self.trades.saved_live(self.record))
        self.assertEqual(self.resolve(), "coop_trade_not_saved")

    def test_manual_confirmation_accepts_a_saved_trade_with_drifted_balance(self):
        save = save_gen2.Gen2Save(bytes(0x8000), "C")
        save_gen2.set_money(save, 100)
        self.place(save, ("party", 0), 1)
        self.place(save, ("party", 1), 1, 16)
        updated = self.apply_trade(save, {"kind": "pokemon", "slot": "p:0"}, {"kind": "money", "count": 25})
        save_gen2.set_money(updated, 95)
        self.game_saves(updated.finish())
        self.assertFalse(self.trades.saved_live(self.record))
        self.assertEqual(self.resolve(), "accepted")
        del self.record["expected"]
        self.assertEqual(self.resolve(), "accepted")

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
        self.trades._live_exchange = Mock(return_value=(None, [(0x100, b"\x00", b"\x01")], {"gen": 2, "money": 0}))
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

    def test_reset_replays_only_complete_before_image_once(self):
        live = Mock()
        live.snapshot.return_value = b"before"
        live.changes.return_value = [(1, b"a", b"b"), (2, b"c", b"d")]
        expected = {"gen": 2, "money": 25, "ram_before": hashlib.sha256(b"before").hexdigest()}
        self.trades._live_exchange = Mock(return_value=(None, live.changes.return_value, expected))
        record = {"save": str(self.path)}
        self.trades.apply_live(record, {}, "me", live)
        live.apply.reset_mock()
        ram = {1: b"a", 2: b"d"}
        live.read.side_effect = lambda addr, length: ram[addr]
        self.trades.apply_live(record, {}, "me", live)
        live.apply.assert_not_called()
        ram[2] = b"c"
        live.snapshot.return_value = b"spent"
        self.trades.apply_live(record, {}, "me", live)
        live.apply.assert_not_called()
        live.snapshot.return_value = b"before"
        self.trades.apply_live(record, {}, "me", live)
        ram.update({1: b"b", 2: b"d"})
        self.trades.apply_live(record, {}, "me", live)
        live.apply.assert_called_once_with(live.changes.return_value)

    def test_live_trade_keeps_journal_until_saved(self):
        source = Path(__file__).resolve().parents[1] / "app" / "app.py"
        tree = ast.parse(source.read_bytes())
        node = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == "_coop_trade_resume_live")
        files, trades, social = Mock(), Mock(), Mock()
        trades.saved_live.return_value = False
        namespace = {"_TRADE_FILES": files, "_ANY_TRADES": trades, "SOCIAL": social, "SocialError": SocialError,
                     "_generic_trade_live": Mock(return_value=Mock())}
        exec(compile(ast.Module(body=[node], type_ignores=[]), str(source), "exec"), namespace)
        record = {"session": "s", "peer": "p", "trade": "t", "applied": True, "revision": 1,
                  "game": "CRYSTAL", "save": str(self.path), "changes": [(1, "61", "62")]}
        state = {"phase": "committed", "me": "m"}
        social.coop_trade.return_value = state
        result = namespace[node.name](record, state)
        social.coop_trade.assert_not_called()
        files.finish.assert_not_called()
        self.assertTrue(result["savePending"])
        trades.apply_live.assert_called_once()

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

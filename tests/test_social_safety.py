import sys
import tempfile
import time
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import social_coop
from social_relay import RETENTION, SocialStore, SocialError


class SocialSafetyTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.store = SocialStore(str(Path(self.directory.name) / "social.db"))
        self.tokens = [letter * 43 for letter in "abc"]
        for token in self.tokens:
            self.store.request(token, "register", {"nickname": token[0]})
        with closing(self.store.connect()) as db, db:
            self.ids = [db.execute("SELECT id FROM profiles WHERE credential = ?", (self.store._credential(t),)).fetchone()[0]
                        for t in self.tokens]
            host, first, second = self.ids
            for guest in (first, second):
                db.execute("INSERT INTO friends VALUES (?, ?, 1)", (host, guest))
            self.session, self.link = "a" * 32, "b" * 32
            db.execute("INSERT INTO coop_sessions(id,host,guest,game,rom,nonce,joined) VALUES(?,?,?,?,?,?,1)",
                       (self.session, host, first, "POKEMON B2", "c" * 64, "d" * 32))
            db.execute("INSERT INTO coop_members VALUES(?,?,2,1,0)", (self.session, second))
            db.execute("INSERT INTO coop_links VALUES(?,?,?,?)", (self.link, self.session, first, second))

    def test_guest_block_revokes_links_authorization_and_existing_streams(self):
        first, second = self.ids[1:]
        streams = [Mock(), Mock()]
        for token, stream in zip(self.tokens[1:], streams):
            self.store.subscribe_coop(token, self.link, stream)
        self.store.request(self.tokens[1], "block", {"code": second})
        for token in self.tokens[1:]:
            with self.assertRaises((SocialError, social_coop.CoopError)):
                self.store.coop_pair(token, self.link)
            with self.assertRaises(SocialError):
                self.store.request(token, "battle_chat", {"session": self.link})
        for stream in streams:
            stream.disconnect.assert_called_once()
        self.assertNotEqual(first, second)

    def test_delete_identity_disconnects_both_sides_of_pair(self):
        streams = [Mock(), Mock()]
        for token, stream in zip(self.tokens[1:], streams):
            self.store.subscribe_coop(token, self.link, stream)
        self.store.request(self.tokens[1], "delete_account", {})
        for stream in streams:
            stream.disconnect.assert_called_once()
        self.assertFalse(self.store.coop_packets.streams)

    def test_host_cannot_create_more_than_twenty_open_sessions(self):
        host, guest = self.ids[:2]
        with closing(self.store.connect()) as db, db:
            for index in range(20):
                db.execute(
                    "INSERT INTO coop_sessions(id,host,guest,game,rom,nonce) VALUES(?,?,?,?,?,?)",
                    (f"{index:032x}", host, guest, "POKEMON B2", "c" * 64, f"{index:032x}"),
                )
            data = {"peer": guest, "nonce": "e" * 32, "rom": "c" * 64, "game": "POKEMON B2"}
            with self.assertRaises(social_coop.CoopError):
                social_coop._create(db, host, data)

    def test_purge_removes_old_closed_sessions_and_stale_positions(self):
        now = time.time()
        with closing(self.store.connect()) as db, db:
            db.execute("UPDATE coop_sessions SET closed = 1, closed_at = ?", (now - 31 * 86400,))
            db.execute(
                "INSERT INTO coop_positions(session,player,sequence,received) VALUES(?,?,1,?)",
                (self.session, self.ids[0], now - 2 * 86400),
            )
            self.store.purged = 0
            self.store.purge(db, now)
            self.assertIsNone(db.execute("SELECT id FROM coop_sessions WHERE id=?", (self.session,)).fetchone())
            self.assertEqual(db.execute("SELECT COUNT(*) FROM coop_positions").fetchone()[0], 0)

    def test_trade_begin_is_rate_limited_per_pair(self):
        from coop_trade_store import request

        with closing(self.store.connect()) as db, db:
            args = (db, self.session, self.ids[0], self.ids[1], "coop_trade_begin", {}, social_coop.CoopError)
            for _ in range(30):
                request(*args, can_trade=True)
                db.execute("UPDATE coop_trades SET phase='cancelled' WHERE session=?", (self.session,))
            with self.assertRaises(social_coop.CoopError):
                request(*args, can_trade=True)

    def test_removed_friend_can_be_reported_with_the_last_messages_for_one_day(self):
        sender, target = self.ids[1], self.ids[2]
        with closing(self.store.connect()) as db, db:
            db.execute("INSERT INTO friends VALUES (?, ?, 1)", (sender, target))
        self.store.request(self.tokens[1], "send_dm",
                           {"peer": target, "body": "preuve utile", "nonce": "message-1"})
        self.store.request(self.tokens[1], "remove_friend", {"code": target})
        self.store.request(self.tokens[2], "report", {"code": sender, "reason": "harassment"})
        with closing(self.store.connect()) as db:
            excerpt = db.execute("SELECT excerpt FROM reports WHERE reporter=?", (target,)).fetchone()[0]
        self.assertIn("preuve utile", excerpt)
        with closing(self.store.connect()) as db, db:
            self.store.purged = 0
            self.store.purge(db, time.time() + 86401)
            self.assertEqual(db.execute("SELECT COUNT(*) FROM direct_messages").fetchone()[0], 0)

    def test_purge_after_removal_keeps_messages_from_a_renewed_friendship(self):
        sender, target = self.ids[1], self.ids[2]
        with closing(self.store.connect()) as db, db:
            db.execute("INSERT INTO friends VALUES (?, ?, 1)", (sender, target))
        self.store.request(self.tokens[1], "send_dm", {"peer": target, "body": "ancien", "nonce": "old-1"})
        removed = time.time()
        with patch("time.time", return_value=removed):
            self.store.request(self.tokens[1], "remove_friend", {"code": target})
        with patch("time.time", return_value=removed + 60):
            self.store.request(self.tokens[1], "add_friend", {"code": target})
            self.store.request(self.tokens[2], "accept_friend", {"code": self.ids[1]})
            self.store.request(self.tokens[1], "send_dm", {"peer": target, "body": "nouveau", "nonce": "new-1"})
        with closing(self.store.connect()) as db, db:
            self.store.purged = 0
            self.store.purge(db, removed + 86401)
            bodies = [row[0] for row in db.execute("SELECT body FROM direct_messages")]
        self.assertEqual(bodies, ["nouveau"])

    def test_purge_keeps_a_renewed_friendship_message_sent_in_the_removal_second(self):
        sender, target = self.ids[1], self.ids[2]
        with closing(self.store.connect()) as db, db:
            db.execute("INSERT INTO friends VALUES (?, ?, 1)", (sender, target))
        moment = float(int(time.time()))
        with patch("time.time", return_value=moment):
            self.store.request(self.tokens[1], "send_dm", {"peer": target, "body": "ancien", "nonce": "old-1"})
            self.store.request(self.tokens[1], "remove_friend", {"code": target})
            self.store.request(self.tokens[1], "add_friend", {"code": target})
            self.store.request(self.tokens[2], "accept_friend", {"code": sender})
            self.store.request(self.tokens[1], "send_dm", {"peer": target, "body": "nouveau", "nonce": "new-1"})
        SocialStore(self.store.path)
        with closing(self.store.connect()) as db, db:
            self.store.purged = 0
            self.store.purge(db, moment + 86401)
            bodies = [row[0] for row in db.execute("SELECT body FROM direct_messages")]
        self.assertEqual(bodies, ["nouveau"])

    def test_purge_of_a_legacy_removal_without_order_bound_uses_the_time_bound(self):
        sender, target = sorted(self.ids[1:])
        moment = int(time.time())
        with closing(self.store.connect()) as db, db:
            for at, body in ((moment, "ancien"), (moment + 5, "nouveau")):
                db.execute("INSERT INTO direct_messages(peer_a, peer_b, sender, at, body, nonce) VALUES (?, ?, ?, ?, ?, ?)",
                           (sender, target, sender, at, body, body))
            db.execute("INSERT INTO direct_forget(peer_a, peer_b, after) VALUES (?, ?, ?)", (sender, target, moment + 86400))
            self.store.purged = 0
            self.store.purge(db, moment + 86401)
            bodies = [row[0] for row in db.execute("SELECT body FROM direct_messages")]
        self.assertEqual(bodies, ["nouveau"])

    def test_removal_purge_keeps_new_dm_after_retention_deleted_the_last_id(self):
        sender, target = self.ids[1:]
        moment = int(time.time())
        with closing(self.store.connect()) as db, db:
            db.execute("INSERT INTO friends VALUES (?, ?, 1)", (sender, target))
        with patch("time.time", return_value=moment - RETENTION + 1):
            self.store.request(self.tokens[1], "send_dm", {"peer": target, "body": "ancien", "nonce": "old"})
        with patch("time.time", return_value=moment):
            self.store.request(self.tokens[1], "remove_friend", {"code": target})
        with closing(self.store.connect()) as db, db:
            self.store.purged = 0
            self.store.purge(db, moment + 2)
            self.assertEqual(db.execute("SELECT COUNT(*) FROM direct_messages").fetchone()[0], 0)
        store = SocialStore(self.store.path)
        with patch("time.time", return_value=moment + 3):
            store.request(self.tokens[1], "add_friend", {"code": target})
            store.request(self.tokens[2], "accept_friend", {"code": sender})
            store.request(self.tokens[1], "send_dm", {"peer": target, "body": "nouveau", "nonce": "new"})
        with closing(store.connect()) as db, db:
            store.purge(db, moment + 86401)
            self.assertEqual([row[0] for row in db.execute("SELECT body FROM direct_messages")], ["nouveau"])

    def test_https_transport_pair_lookup_is_cached_for_one_second_and_disconnect_invalidates_it(self):
        packets = social_coop.TransportPackets()
        session = "1" * 32
        data = {"session": session, "packet": None, "direct": False, "candidates": []}
        with patch.object(social_coop.TransportPackets, "pair", return_value=self.ids[1]) as pair:
            for _ in range(10):
                packets.exchange(None, self.ids[0], data)
            self.assertEqual(pair.call_count, 1)
            packets.disconnect(session=session)
            packets.exchange(None, self.ids[0], data)
        self.assertEqual(pair.call_count, 2)

    def test_trade_state_machine_rejects_offer_after_ready_and_cancel_after_commit(self):
        from coop_trade_store import request

        with closing(self.store.connect()) as db, db:
            host, guest = self.ids[:2]
            started = request(db, self.session, host, guest, "coop_trade_begin", {}, social_coop.CoopError,
                              can_trade=True)["trade"]
            trade_data = {"trade": started["id"], "revision": started["revision"]}
            offered = request(db, self.session, host, guest, "coop_trade_offer",
                              {**trade_data, "offer": {"kind": "money", "count": 100}},
                              social_coop.CoopError, can_trade=True)["trade"]
            ready = request(db, self.session, host, guest, "coop_trade_prepare",
                            {"trade": offered["id"], "revision": offered["revision"]},
                            social_coop.CoopError, can_trade=True)["trade"]
            with self.assertRaises(social_coop.CoopError):
                request(db, self.session, host, guest, "coop_trade_offer",
                        {"trade": ready["id"], "revision": ready["revision"],
                         "offer": {"kind": "money", "count": 200}},
                        social_coop.CoopError, can_trade=True)
            committed = request(db, self.session, guest, host, "coop_trade_prepare",
                                {"trade": ready["id"], "revision": ready["revision"]},
                                social_coop.CoopError, can_trade=True)["trade"]
            self.assertEqual(committed["phase"], "committed")
            with self.assertRaises(social_coop.CoopError):
                request(db, self.session, host, guest, "coop_trade_cancel",
                        {"trade": committed["id"], "revision": committed["revision"]},
                        social_coop.CoopError, can_trade=True)

    def test_two_guests_who_are_not_friends_can_trade_unless_blocked(self):
        first, second = self.ids[1:]
        started = self.store.request(self.tokens[1], "coop_trade_begin", {"session": self.session, "peer": second})["trade"]
        self.assertEqual(started["phase"], "open")
        seen = self.store.request(self.tokens[2], "coop_trade_state", {"session": self.session, "peer": first})["trade"]
        self.assertEqual(seen["id"], started["id"])
        self.store.request(self.tokens[2], "block", {"code": first})
        for token, peer in ((self.tokens[1], second), (self.tokens[2], first)):
            with self.assertRaises((SocialError, social_coop.CoopError)):
                self.store.request(token, "coop_trade_offer", {"session": self.session, "peer": peer,
                                                               "trade": started["id"], "revision": started["revision"],
                                                               "offer": {"kind": "money", "count": 1}})

    def test_non_member_cannot_read_or_close_a_coop_session(self):
        token = "d" * 43
        self.store.request(token, "register", {"nickname": "outsider"})
        with closing(self.store.connect()) as db:
            outsider = db.execute("SELECT id FROM profiles WHERE credential=?",
                                  (self.store._credential(token),)).fetchone()[0]
        with closing(self.store.connect()) as db, db:
            for action in ("coop_state", "coop_close"):
                with self.assertRaises(social_coop.CoopError):
                    social_coop.request(db, outsider, action, {"session": self.session})


if __name__ == "__main__":
    unittest.main()

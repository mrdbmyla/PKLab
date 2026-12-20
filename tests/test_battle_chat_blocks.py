import asyncio
import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from coop_battle_stream import BattleChatRoom, BattleRelay, VideoPeer, blocked_peers
from social_relay import SocialStore


def peer(me, blocked=()):
    stream = VideoPeer(Mock())
    stream.group_chat = True
    stream.me = me
    stream.blocked = frozenset(blocked)
    return stream


def senders(stream):
    return [(message["sender"], message["body"]) for message in stream.pending_chat["battle_chat"]]


class BattleChatBlockTests(unittest.TestCase):
    def test_blocked_spectators_never_receive_each_other_and_codes_stay_private(self):
        room = BattleChatRoom("a" * 32)
        fighter, first, second = peer("P"), peer("A", {"B"}), peer("B", {"A"})
        room.publishers.add(fighter)
        room.viewers |= {first, second}
        author = {"nickname": "b", "avatar": None}
        room.post("B", author, "salut")
        self.assertIsNone(first.pending_chat)
        self.assertEqual(senders(second), [("B", "salut")])
        self.assertEqual(senders(fighter), [(None, "salut")])
        room.post("P", author, "combat")
        self.assertEqual(senders(first), [(None, "combat")])

    def test_block_change_updates_live_streams_and_closes_the_blocked_pair(self):
        relay = BattleRelay()
        room = BattleChatRoom("a" * 32)
        fighter, first, second = peer("P"), peer("A"), peer("B")
        fighter.peer, first.peer, second.peer = "A", "P", "P"
        relay.publishers[("l1", "P")] = fighter
        relay.viewers[("l2", "P")] = first
        relay.viewers[("l3", "P")] = second
        for stream in (first, second):
            stream.chat_room = room
            room.viewers.add(stream)
        room.publishers.add(fighter)
        fighter.chat_room = room
        room.post("B", {"nickname": "b", "avatar": None}, "salut")
        first.pending_chat = None
        relay.blocks_changed("A", "B", True)
        self.assertEqual(first.blocked, {"B"})
        self.assertEqual(second.blocked, {"A"})
        self.assertEqual(senders(first), [])
        self.assertTrue(first.refresh_blocks and second.refresh_blocks)
        self.assertFalse(fighter.closed)
        relay.blocks_changed("P", "A", True)
        self.assertTrue(fighter.closed and first.closed)
        self.assertFalse(second.closed)

    def test_group_notice_to_the_fighter_is_filtered_and_masked(self):
        fighter = peer("P", {"B"})
        fighter.offer_group_notice({"sender": "B", "body": "x", "nickname": "b"})
        self.assertFalse(fighter.notices)
        fighter.offer_group_notice({"sender": "A", "body": "y", "nickname": "a"})
        self.assertEqual(list(fighter.notices), [("A", {"sender": None, "body": "y", "nickname": "a"})])

    def test_filtered_snapshots_stay_accepted_by_the_existing_clients(self):
        room = BattleChatRoom("a" * 32)
        viewer, fighter = peer("V"), peer("P")
        fighter.publisher = True
        author = {"nickname": "n", "avatar": None}
        for sender in ("X", "Y"):
            room.post(sender, author, sender)
        state = {}

        def accepted(stream):
            snapshot = stream.pending_chat
            group, messages = snapshot["room"], snapshot["battle_chat"]
            last = messages[-1]["id"] if messages else 0
            previous = state.get(stream)
            ok = previous is None or group != previous[0] or last >= previous[1]
            if ok:
                state[stream] = group, last
            return ok, [message["body"] for message in messages]

        for stream in (viewer, fighter):
            stream.offer_chat(room)
            self.assertEqual(accepted(stream), (True, ["X", "Y"]))
            stream.blocked = frozenset({"Y"})
            stream.offer_chat(room)
            self.assertEqual(accepted(stream), (True, ["X"]))
        viewer.blocked = frozenset({"X", "Y"})
        viewer.offer_chat(room)
        self.assertEqual(accepted(viewer), (True, []))
        alias = viewer.pending_chat["room"]
        self.assertNotEqual(alias, room.identifier)
        viewer.chat_room = room
        self.assertTrue(viewer.chat_room_matches(alias) and viewer.chat_room_matches(room.identifier))
        self.assertFalse(viewer.chat_room_matches("b" * 32))
        room.post("Z", author, "Z")
        viewer.offer_chat(room)
        self.assertEqual(accepted(viewer), (True, ["Z"]))

    def test_reconnected_streams_reset_a_filtered_history_for_both_client_versions(self):
        room = BattleChatRoom("a" * 32)
        author = {"nickname": "n", "avatar": None}
        for sender in ("X", "Y"):
            room.post(sender, author, sender)

        def spectator(state, stream):
            group, messages = stream.pending_chat["room"], stream.pending_chat["battle_chat"]
            last = messages[-1]["id"] if messages else 0
            if group != state.get("group") or last >= state.get("last", 0):
                state.update(group=group, last=last, bodies=[message["body"] for message in messages])
            return state["bodies"]

        def fighter(state, stream):
            messages = stream.pending_chat["battle_chat"]
            last = messages[-1]["id"] if messages else 0
            if stream.pending_chat["room"] == room.identifier and last >= state.get("last", 0):
                state.update(last=last, bodies=[message["body"] for message in messages])
            return state["bodies"]

        def connect(me, blocked=(), publisher=False):
            stream = peer(me, blocked)
            stream.publisher, stream.chat_room = publisher, room
            stream.offer_chat(room)
            return stream

        for blocked, expected in (({"Y"}, ["X"]), ({"X", "Y"}, []), ((), ["X", "Y"])):
            state = {}
            spectator(state, connect("V"))
            stream = connect("V", blocked)
            self.assertEqual(spectator(state, stream), expected)
            if expected:
                stream.blocked = frozenset({"X", "Y"})
                stream.offer_chat(room)
                self.assertEqual(spectator(state, stream), [])
            stream.offer_chat(room)
            self.assertEqual(spectator(state, stream), spectator(state, stream))
            self.assertTrue(stream.chat_room_matches(stream.pending_chat["room"]))
        state = {}
        fighter(state, connect("P", publisher=True))
        self.assertEqual(fighter(state, connect("P", {"Y"}, publisher=True)), ["X"])

    def test_missing_or_null_room_never_matches_even_without_alias(self):
        viewer = peer("V")
        viewer.chat_room = BattleChatRoom("a" * 32)
        self.assertIsNone(viewer.room_alias)
        self.assertFalse(viewer.chat_room_matches(None))
        self.assertFalse(viewer.chat_room_matches(["a" * 32]))
        self.assertTrue(viewer.chat_room_matches("a" * 32))

    def store(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        store = SocialStore(str(Path(directory.name) / "social.db"))
        tokens = ["a" * 43, "b" * 43, "c" * 43]
        for token in tokens:
            store.request(token, "register", {"nickname": token[0]})
        return store, tokens, [store.request(token, "sync", {})["me"] for token in tokens]

    def test_block_and_unblock_are_announced_after_commit(self):
        store, tokens, ids = self.store()
        seen = []

        def listener(me, other, blocked):
            seen.append((me, other, blocked, blocked_peers(store, me) == ({other} if blocked else set())))

        store.block_listener = listener
        store.request(tokens[0], "block", {"code": ids[1]})
        store.request(tokens[0], "unblock", {"code": ids[1]})
        self.assertEqual(seen, [(ids[0], ids[1], True, True), (ids[0], ids[1], False, True)])

    def test_stream_server_routes_block_announcements_to_the_battle_relay_loop(self):
        import coop_stream
        store = Mock()

        async def run():
            with patch.object(coop_stream, "serve"), \
                    patch.object(BattleRelay, "blocks_changed") as changed:
                coop_stream.stream_server(store, 0)
                await asyncio.to_thread(store.block_listener, "A", "B", True)
                await asyncio.sleep(0)
                return changed.call_args_list

        self.assertEqual([call.args for call in asyncio.run(run())], [("A", "B", True)])

    def test_battle_notice_is_refused_between_blocked_players(self):
        store, tokens, ids = self.store()
        with closing(store.connect()) as db, db:
            db.execute("INSERT INTO friends VALUES (?, ?, 1)", (ids[0], ids[1]))
        store.request(tokens[0], "send_dm", {"peer": ids[1], "body": "coucou", "nonce": "n1"})
        with closing(store.connect()) as db:
            identifier = db.execute("SELECT id FROM direct_messages").fetchone()[0]
        self.assertIsNotNone(store.battle_notice(ids[0], ids[1], identifier))
        with closing(store.connect()) as db, db:
            db.execute("INSERT INTO blocks VALUES (?, ?)", (ids[1], ids[0]))
        self.assertIsNone(store.battle_notice(ids[0], ids[1], identifier))

    def test_blocked_peers_are_loaded_in_both_directions(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        store = SocialStore(str(Path(directory.name) / "social.db"))
        tokens = ["a" * 43, "b" * 43, "c" * 43]
        for token in tokens:
            store.request(token, "register", {"nickname": token[0]})
        ids = [store.request(token, "sync", {})["me"] for token in tokens]
        store.request(tokens[0], "block", {"code": ids[1]})
        self.assertEqual(blocked_peers(store, ids[0]), {ids[1]})
        self.assertEqual(blocked_peers(store, ids[1]), {ids[0]})
        self.assertEqual(blocked_peers(store, ids[2]), set())


if __name__ == "__main__":
    unittest.main()

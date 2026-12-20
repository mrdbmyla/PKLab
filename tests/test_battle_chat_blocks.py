import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from coop_battle_stream import BattleChatRoom, VideoPeer, blocked_peers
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

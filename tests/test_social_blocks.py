import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from social_relay import SocialStore


SHINY = {"id": 25, "level": 5, "shiny": True}


class RoomBlockTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.store = SocialStore(str(Path(self.directory.name) / "social.db"))
        self.tokens = [letter * 43 for letter in "abc"]
        for token in self.tokens:
            self.store.request(token, "register", {"nickname": token[0]})
        with closing(self.store.connect()) as db:
            self.ids = [db.execute("SELECT id FROM profiles WHERE credential = ?",
                                   (self.store._credential(t),)).fetchone()[0] for t in self.tokens]
        self.room = self.store.request(self.tokens[0], "create_room", {"name": "salon"})["room"]
        with closing(self.store.connect()) as db, db:
            invite = db.execute("SELECT invite FROM rooms WHERE id = ?", (self.room,)).fetchone()[0]
        for token in self.tokens[1:]:
            self.store.request(token, "join_room", {"code": invite})
        for index, token in enumerate(self.tokens):
            self.store.request(token, "send", {"room": self.room, "body": f"texte {index}", "nonce": f"t{index}"})
            self.store.request(token, "share_shiny", {"room": self.room, "pokemon": SHINY, "nonce": f"s{index}"})

    def senders(self, index):
        messages = self.store.request(self.tokens[index], "sync", {"room": self.room})["messages"]
        return sorted({message["sender"] for message in messages}), len(messages)

    def test_room_block_hides_messages_and_shinies_in_both_directions(self):
        blocker, blocked, other = self.ids
        self.store.request(self.tokens[0], "block", {"code": blocked})
        self.assertEqual(self.senders(0), (sorted((blocker, other)), 4))
        self.assertEqual(self.senders(1), (sorted((blocked, other)), 4))
        self.assertEqual(self.senders(2), (sorted(self.ids), 6))


if __name__ == "__main__":
    unittest.main()

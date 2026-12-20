import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import Mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import social_coop
from social_relay import SocialStore, SocialError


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


if __name__ == "__main__":
    unittest.main()

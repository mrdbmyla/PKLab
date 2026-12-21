import secrets
import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from social_client import SocialError
from social_relay import SocialStore


class CoopKickTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.store = SocialStore(str(Path(directory.name) / "relay.db"))
        self.tokens = [secrets.token_urlsafe(32) for _ in range(4)]
        for i, token in enumerate(self.tokens):
            self.store.request(token, "register", {"nickname": f"user{i}"})
        with closing(self.store.connect()) as db, db:
            self.ids = [r[0] for r in db.execute("SELECT id FROM profiles ORDER BY rowid")]
            for guest in self.ids[1:]:
                db.execute("INSERT INTO friends VALUES (?, ?, 1)", (self.ids[0], guest))
        self.game = dict(game="POKEMON B2", rom="c" * 64)
        self.session = self.store.request(self.tokens[0], "coop_create", dict(
            self.game, peer=self.ids[1], nonce=secrets.token_hex(16)))["session"]["id"]
        for i in range(1, 4):
            if i > 1:
                self.request(0, "coop_invite", peer=self.ids[i])
            self.request(i, "coop_join", **self.game)

    def request(self, i, action="coop_state", **data):
        return self.store.request(self.tokens[i], action, dict(data, session=self.session))["session"]

    def kick(self, i, j):
        return self.request(i, "coop_kick", peer=self.ids[j])

    def listed(self, i):
        return [s["id"] for s in self.store.request(self.tokens[i], "coop_list", {})["sessions"]]

    def test_host_removes_a_member_and_cuts_their_links(self):
        cut = []
        original = self.store.coop_packets.disconnect
        self.store.coop_packets.disconnect = lambda **kw: (cut.append(kw), original(**kw))
        links = {e["peer"]: e["id"] for e in self.request(2)["links"]}
        view = self.kick(0, 2)
        self.assertNotIn(self.ids[2], view["members"])
        self.assertNotIn(self.session, self.listed(2))
        with self.assertRaises(SocialError):
            self.request(2)
        self.assertNotIn(self.ids[2], [e["peer"] for e in self.request(0)["links"]])
        self.assertTrue(set(links.values()) <= {kw.get("session") for kw in cut})

    def test_host_removes_the_first_guest_and_can_invite_them_again(self):
        self.assertNotIn(self.ids[1], self.kick(0, 1)["members"])
        self.assertNotIn(self.session, self.listed(1))
        self.request(0, "coop_invite", peer=self.ids[1])
        self.request(1, "coop_join", **self.game)
        self.assertTrue(self.request(0)["members"][self.ids[1]]["joined"])

    def test_only_the_host_can_remove_and_never_himself(self):
        with self.assertRaises(SocialError):
            self.kick(1, 2)
        with self.assertRaises(SocialError):
            self.kick(0, 0)
        self.assertIn(self.ids[2], self.request(0)["members"])


if __name__ == "__main__":
    unittest.main()

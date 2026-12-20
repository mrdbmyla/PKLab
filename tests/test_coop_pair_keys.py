import secrets
import sys
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import Mock

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from coop_direct import AutomaticMovement, PACKET
from social_client import SocialClient, SocialError
from social_coop import CoopError
from social_relay import SocialStore


class PairKeys(unittest.TestCase):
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
        game = dict(game="POKEMON B2", rom="c" * 64)
        self.session = self.store.request(self.tokens[0], "coop_create", dict(
            game, peer=self.ids[1], nonce=secrets.token_hex(16)))["session"]["id"]
        for i in range(1, 4):
            if i > 1:
                self.request(0, "coop_invite", peer=self.ids[i])
            self.request(i, "coop_join", **game)

    def request(self, i, action="coop_state", **data):
        return self.store.request(self.tokens[i], action, dict(data, session=self.session))["session"]

    def link(self, i, j):
        return next(e for e in self.request(i)["links"] if e["peer"] == self.ids[j])

    def channel(self, entry):
        channel = AutomaticMovement(entry["id"], entry["offer"], None, udp=False)
        self.addCleanup(channel.close)
        return channel

    def packet(self, sender):
        sender._https = Mock()
        sender.exchange(7, None, battle=True)
        return sender._https.call_args.args[0]

    def test_only_intended_pair_can_receive(self):
        packet = self.packet(self.channel(self.link(0, 1)))
        guest = self.channel(self.link(1, 0))
        guest._receive(packet, 10)
        self.assertTrue(guest.peer_battle)
        for i in (2, 3):
            with self.subTest(seat=i):
                view = self.request(i)
                for identifier in [view["id"], *(e["id"] for e in view["links"])]:
                    other = self.channel(dict(id=identifier, offer=False))
                    other._receive(packet, 10)
                    self.assertFalse(other.peer_battle)
                    self.assertEqual(other.last_sequence, 0)

    def test_transport_authorization_and_no_public_fallback(self):
        link = self.link(0, 1)["id"]
        for i, token in enumerate(self.tokens):
            if i < 2:
                self.assertEqual(self.store.coop_pair(token, link), (self.ids[i], self.ids[1-i]))
            else:
                with self.assertRaises(CoopError):
                    self.store.coop_pair(token, link)
            for bad in (self.session, None, [], {}, "g"*32, "f"*1000):
                with self.assertRaises(CoopError):
                    self.store.coop_pair(token, bad)
                with self.assertRaises(SocialError):
                    self.store.request(token, "coop_transport", dict(session=bad, candidates=[], direct=False))

    def test_v104_wire_compatibility_in_both_roles(self):
        for old, new in ((0, 1), (1, 0)):
            entry = self.link(old, new)
            raw = bytes.fromhex(entry["id"])
            cipher = AESGCM(HKDF(algorithm=hashes.SHA256(), length=32, salt=None,
                                 info=b"PKLab BW2 direct short invitation v2").derive(raw))
            scope = b"PKLab BW2 automatic v1" + raw
            current = self.channel(self.link(new, old))
            packet = self.packet(current)
            plain = cipher.decrypt(packet[:12], packet[12:], scope + (b"G" if old == 0 else b"H"))
            self.assertEqual(PACKET.unpack(plain)[0] & ((1 << 61) - 1), 7 << 5 | 6 << 2 | 3)
            nonce = secrets.token_bytes(12)
            current._receive(nonce + cipher.encrypt(nonce, plain, scope + (b"H" if old == 0 else b"G")), 10)
            self.assertEqual(current.last_sequence, 7)
            self.assertTrue(current.peer_battle)

    def test_client_rejects_downgrade_and_malformed_links(self):
        client = SocialClient()
        client.load = Mock(return_value={"registered": True})
        client.migrate_pilot = lambda cfg: cfg
        state = self.request(0)
        client.send = Mock(return_value={"session": state})
        self.assertEqual(client.coop_request("coop_state", session=self.session)["session"], state)
        for change in (dict(transport_version=1), dict(links=None), dict(links=[{}]),
                       dict(links=[dict(self.link(0, 1), id=self.session)])):
            client.send.return_value = {"session": dict(state, **change)}
            for action in ("coop_state", "coop_live_win", "coop_saved"):
                with self.subTest(action=action), self.assertRaises(SocialError):
                    client.coop_request(action, session=self.session)

    def test_guest_replacement_changes_link_and_rejoining_does_not_duplicate_pairs(self):
        previous = self.link(0, 1)["id"]
        self.request(1, "coop_close")
        self.request(2, "coop_close")
        for i in (2, 1):
            self.request(0, "coop_invite", peer=self.ids[i])
            self.request(i, "coop_join", game="POKEMON B2", rom="c"*64)
        current = self.link(0, 2)["id"]
        self.assertNotEqual(current, previous)
        self.assertEqual(len(self.request(1)["links"]), 3)
        with self.assertRaises(CoopError):
            self.store.coop_pair(self.tokens[1], current)

    def test_existing_session_gets_one_stable_private_link(self):
        with closing(self.store.connect()) as db, db:
            db.execute("DELETE FROM coop_links WHERE left_player=? AND right_player=?", self.ids[:2])
        self.store = SocialStore(self.store.path)
        link = self.link(0, 1)["id"]
        self.assertNotEqual(link, self.session)
        self.store = SocialStore(self.store.path)
        self.assertEqual(self.link(1, 0)["id"], link)
        self.assertEqual(len(self.request(0)["links"]), 3)

    def test_tampering_reflection_and_cross_transport_replay(self):
        guest = self.channel(self.link(1, 0))
        packet = self.packet(self.channel(self.link(0, 1)))
        for bad in (None, {}, "a"*53, packet[:-1], packet + b"x", packet[:-1] + bytes([packet[-1] ^ 1]),
                    self.packet(guest), self.packet(self.channel(self.link(0, 2)))):
            guest._receive(bad, 9)
            self.assertEqual(guest.last_sequence, 0)
        guest._receive(packet, 10)
        guest._receive(packet, 11, ("127.0.0.1", 9999))
        self.assertEqual(guest.received, 10)
        self.assertIsNone(guest.endpoint)

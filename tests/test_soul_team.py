import os
import sqlite3
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "app"))

import coop_soul_link
import tracker


class Error(Exception):
    pass


def make_tracker(directory, party):
    t = tracker.Tracker(directory, lambda species: f"#{species}")
    t.rom = "rom.nds"
    t.data = tracker._blank(t.rom)
    t.soul_party = dict(party)
    return t


class TrackerTeamTests(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.party = [("p1", 4), ("p2", 7), ("p3", 1)]

    def tearDown(self):
        self.dir.cleanup()

    def team(self, t, value):
        report = t.soul_status("rom.nds", "S", active=True, team=value)
        return {entry["area"]: entry["species"] for entry in report["encounters"]}

    def test_auto_links_party_in_order(self):
        t = make_tracker(self.dir.name, self.party)
        self.assertEqual(self.team(t, "auto"), {"t1": 4, "t2": 7, "t3": 1})

    def test_manual_links_chosen_order(self):
        t = make_tracker(self.dir.name, self.party)
        self.assertEqual(self.team(t, ["p3", "p1"]), {"t1": 1, "t2": 4})

    def test_auto_skips_linked_mons_and_fills_free_slots(self):
        t = make_tracker(self.dir.name, self.party)
        t.soul_status("rom.nds", "S", active=True, starter="p2")
        self.team(t, ["p3"])
        self.assertEqual(self.team(t, "auto"), {"starter": 7, "t1": 1, "t2": 4})

    def test_invalid_team_is_refused(self):
        t = make_tracker(self.dir.name, self.party)
        for value in (["p1", "p1"], ["zz"], [], "all", ["p1", "p2", "p3", "p4", "p5", "p6", "p7"]):
            with self.assertRaises(ValueError, msg=value):
                t.soul_status("rom.nds", "S", active=True, team=value)
        t.soul_status("rom.nds", "S", active=True, team="auto")
        with self.assertRaises(ValueError):
            t.soul_status("rom.nds", "S", active=True, team="auto")

    def test_party_list_reports_free_team_slots(self):
        t = make_tracker(self.dir.name, self.party)
        self.assertEqual(t.soul_status("rom.nds", "S", active=True)["teamFree"], 6)
        self.team(t, ["p1"])
        self.assertEqual(t.soul_status("rom.nds", "S", active=True)["teamFree"], 5)


class ClientTeamTests(unittest.TestCase):
    def test_menu_team_sends_team_links_to_relay(self):
        import soul_link

        class Client:
            me = "A"

            def __init__(self):
                self.sent = []

            def coop_request(self, action, session, **data):
                self.sent.append((action, data))
                return {"soul": {"ready": ["A", "B"], "started": True, "pairs": []}}

        with tempfile.TemporaryDirectory() as directory:
            t = make_tracker(directory, [("p1", 4), ("p2", 7)])
            client = Client()
            link = soul_link.SoulLink(client, t, "S", "rom.nds")
            link.state = {"ready": ["A", "B"], "started": True, "pairs": []}
            result = link.menu("team", data={"team": ["p2", "p1"]})
            synced = [data["encounters"] for action, data in client.sent if action == "coop_soul_sync"]
            self.assertEqual([(e["area"], e["species"]) for e in synced[0]], [("t1", 7), ("t2", 4)])
            self.assertEqual(result["soul"]["teamFree"], 4)
            with self.assertRaises(soul_link.SocialError):
                link.menu("team", data={"team": "all"})


class RelayTeamTests(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.db.row_factory = sqlite3.Row
        self.db.executescript("""
            CREATE TABLE profiles (id TEXT PRIMARY KEY);
            CREATE TABLE coop_sessions (id TEXT PRIMARY KEY);
            INSERT INTO coop_sessions VALUES ('S');
        """)
        self.players = ["A", "B", "C", "D"]
        self.db.executemany("INSERT INTO profiles VALUES (?)", [(p,) for p in self.players])
        coop_soul_link.install(self.db)
        for player in self.players:
            coop_soul_link.request(self.db, "S", player, self.players, "coop_soul_join", {}, Error)

    def sync(self, player, area, status="alive", species=4):
        entry = {"area": area, "label": "Équipe", "species": species, "status": status}
        return coop_soul_link.request(self.db, "S", player, self.players, "coop_soul_sync", {"encounters": [entry]}, Error)

    def pair(self, area):
        state = coop_soul_link.state(self.db, "S", self.players)
        return next(pair for pair in state["pairs"] if pair["area"] == area)

    def test_team_slots_link_four_players(self):
        for player in self.players:
            self.sync(player, "t1")
        pair = self.pair("t1")
        self.assertEqual(pair["roster"], self.players)
        self.assertEqual(pair["status"], "linked")
        self.sync("C", "t1", "dead")
        self.assertEqual(self.pair("t1")["status"], "lost")

    def test_team_slot_keys_are_bounded(self):
        for area in ("t1", "t6"):
            self.sync("A", area)
        for area in ("t0", "t7", "t10", "p1"):
            with self.assertRaises(Error, msg=area):
                self.sync("A", area)


if __name__ == "__main__":
    unittest.main()

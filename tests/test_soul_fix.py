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


class TrackerFixTests(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()

    def tearDown(self):
        self.dir.cleanup()

    def test_linked_mon_follows_its_evolution(self):
        t = make_tracker(self.dir.name, [("p1", 4)])
        t.soul_status("rom.nds", "S", active=True, team=["p1"])
        t.soul_party = {"p1": 5}
        report = t.soul_status("rom.nds", "S", active=True)
        self.assertEqual([(e["area"], e["species"]) for e in report["encounters"]], [("t1", 5)])

    def test_manual_group_is_created_with_its_name(self):
        t = make_tracker(self.dir.name, [("p1", 4)])
        t.soul_status("rom.nds", "S", active=True)
        entry = t.soul_edit("rom.nds", "S", "m1234", "mon", "p1", "Route 4 (oubli)")
        self.assertEqual(entry, {"area": "m1234", "label": "Route 4 (oubli)", "species": 4, "status": "alive"})


class ClientFixTests(unittest.TestCase):
    def test_manual_area_is_accepted(self):
        import soul_link

        class Client:
            me = "A"
            sent = []

            def coop_request(self, action, session, **data):
                self.sent.append((action, data))
                return {"soul": {"ready": ["A", "B"], "started": True, "pairs": []}}

        with tempfile.TemporaryDirectory() as directory:
            t = make_tracker(directory, [("p1", 4)])
            t.soul_status("rom.nds", "S", active=True)
            link = soul_link.SoulLink(Client(), t, "S", "rom.nds")
            link.state = {"ready": ["A", "B"], "started": True, "pairs": []}
            link.menu("fix", data={"area": "m42", "kind": "mon", "identity": "p1", "label": "Grotte"})
            fixes = [data["fix"] for action, data in Client.sent if action == "coop_soul_fix"]
            self.assertEqual(fixes, [{"area": "m42", "label": "Grotte", "species": 4, "status": "alive"}])


class RelayFixTests(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.db.row_factory = sqlite3.Row
        self.db.executescript("""
            CREATE TABLE profiles (id TEXT PRIMARY KEY);
            CREATE TABLE coop_sessions (id TEXT PRIMARY KEY);
            INSERT INTO coop_sessions VALUES ('S');
        """)
        self.players = ["A", "B", "C"]
        self.db.executemany("INSERT INTO profiles VALUES (?)", [(p,) for p in self.players])
        coop_soul_link.install(self.db)

    def call(self, player, action, **data):
        return coop_soul_link.request(self.db, "S", player, self.players, action, data, Error)

    def sync(self, player, area, status="alive", species=4):
        return self.call(player, "coop_soul_sync", encounters=[{"area": area, "label": "Zone", "species": species, "status": status}])

    def fix(self, player, area, species=4, status="alive", label="Zone"):
        return self.call(player, "coop_soul_fix", area=area, label=label, species=species, status=status)

    def pair(self, area):
        state = coop_soul_link.state(self.db, "S", self.players)
        return next(pair for pair in state["pairs"] if pair["area"] == area)

    def join(self, *players):
        for player in players:
            self.call(player, "coop_soul_join")

    def test_evolution_updates_species_and_later_ko_still_counts(self):
        self.join("A", "B")
        self.sync("A", "z1")
        self.sync("B", "z1", species=10)
        self.sync("A", "z1", species=5)
        self.assertEqual(self.pair("z1")["players"]["A"], {"species": 5, "status": "alive"})
        self.assertEqual(self.pair("z1")["status"], "linked")
        self.sync("A", "z1", "dead", species=6)
        self.assertEqual(self.pair("z1")["status"], "lost")

    def test_dead_or_missed_mon_is_not_revived_by_a_sync(self):
        self.join("A", "B")
        self.sync("A", "z1", "dead")
        self.sync("A", "z1", "alive", species=5)
        self.assertEqual(self.pair("z1")["players"]["A"], {"species": 4, "status": "dead"})

    def test_late_player_can_join_an_existing_group(self):
        self.join("A", "B")
        self.sync("A", "z1")
        self.sync("B", "z1")
        self.join("C")
        self.sync("C", "z1", species=9)
        self.assertNotIn("C", self.pair("z1")["roster"])
        self.fix("C", "z1", species=9)
        pair = self.pair("z1")
        self.assertEqual(pair["roster"], ["A", "B", "C"])
        self.assertEqual(pair["players"]["C"]["species"], 9)
        self.assertEqual(pair["status"], "linked")

    def test_late_player_cannot_join_a_lost_group(self):
        self.join("A", "B")
        self.sync("A", "z1", "dead")
        self.join("C")
        with self.assertRaises(Error):
            self.fix("C", "z1")

    def test_player_can_add_a_manual_group_others_link_to(self):
        self.join("A", "B")
        self.fix("A", "m1234", label="Grotte")
        self.assertEqual(self.pair("m1234")["status"], "waiting")
        self.fix("B", "m1234", species=7, label="Autre nom")
        pair = self.pair("m1234")
        self.assertEqual((pair["label"], pair["status"]), ("Grotte", "linked"))
        for area in ("m", "m12345", "x1"):
            with self.assertRaises(Error, msg=area):
                self.fix("A", area)


if __name__ == "__main__":
    unittest.main()

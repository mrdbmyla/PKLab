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


class RelayEditOthersTests(unittest.TestCase):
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
        for player in ("A", "B"):
            self.call(player, "coop_soul_join")

    def call(self, who, action, **data):
        return coop_soul_link.request(self.db, "S", who, self.players, action, data, Error)

    def sync(self, player, area, status="alive", species=4, **extra):
        entry = {"area": area, "label": "Zone", "species": species, "status": status, **extra}
        return self.call(player, "coop_soul_sync", encounters=[entry])

    def member(self, area, player):
        state = coop_soul_link.state(self.db, "S", self.players)
        return next(pair for pair in state["pairs"] if pair["area"] == area)["players"].get(player)

    def test_player_changes_another_players_mon(self):
        self.sync("A", "z1")
        self.sync("B", "z1", species=10)
        self.call("A", "coop_soul_fix", area="z1", label="Zone", species=25, status="alive", player="B")
        self.assertEqual(self.member("z1", "B"), {"species": 25, "status": "alive", "edit": 1})

    def test_old_sync_cannot_undo_an_edit_but_a_ko_still_counts(self):
        self.sync("A", "z1")
        self.sync("B", "z1", species=10)
        self.call("A", "coop_soul_fix", area="z1", label="Zone", species=25, status="alive", player="B")
        self.sync("B", "z1", species=11)
        self.assertEqual(self.member("z1", "B")["species"], 25)
        self.sync("B", "z1", species=26, edit=1)
        self.assertEqual(self.member("z1", "B")["species"], 26)
        self.sync("B", "z1", "dead", species=10)
        self.assertEqual(self.member("z1", "B")["status"], "dead")

    def test_player_adds_another_players_mon_and_ko(self):
        self.sync("A", "z1")
        self.call("A", "coop_soul_fix", area="z1", label="Zone", species=7, status="alive", player="B")
        self.assertEqual(self.member("z1", "B"), {"species": 7, "status": "alive", "edit": 1})
        self.call("A", "coop_soul_fix", area="z1", label="Zone", species=7, status="dead", player="B")
        self.assertEqual(self.member("z1", "B")["status"], "dead")

    def test_editing_others_is_bounded(self):
        self.sync("A", "z1")
        self.sync("B", "z1")
        with self.assertRaises(Error):
            self.call("A", "coop_soul_fix", area="z1", clear=True, player="B")
        with self.assertRaises(Error):
            self.call("A", "coop_soul_fix", area="z1", label="Zone", species=7, status="alive", player="C")
        with self.assertRaises(Error):
            self.call("A", "coop_soul_fix", area="z1", label="Zone", species=7, status="alive", player=5)

    def test_parties_are_shared_with_the_group(self):
        self.call("B", "coop_soul_state", party=[4, 7, 7, 25])
        state = coop_soul_link.state(self.db, "S", self.players)
        self.assertEqual(state["parties"], {"B": [4, 7, 7, 25]})
        for bad in ([0], [810], ["x"], list(range(1, 8)), "4"):
            with self.assertRaises(Error, msg=bad):
                self.call("B", "coop_soul_state", party=bad)


class ClientAdoptTests(unittest.TestCase):
    def test_client_adopts_an_edit_and_reports_it_back(self):
        import soul_link

        class Client:
            me = "B"
            sent = []
            state = {"ready": ["A", "B"], "started": True, "pairs": []}

            def coop_request(self, action, session, **data):
                self.sent.append((action, data))
                return {"soul": self.state}

        with tempfile.TemporaryDirectory() as directory:
            t = make_tracker(directory, [("p1", 10), ("p2", 25)])
            t.soul_status("rom.nds", "S", active=True, team=["p1"])
            client = Client()
            link = soul_link.SoulLink(client, t, "S", "rom.nds")
            client.state = {"ready": ["A", "B"], "started": True, "pairs": [
                {"area": "t1", "label": "Équipe 1", "roster": ["A", "B"], "status": "linked",
                 "players": {"A": {"species": 4, "status": "alive"}, "B": {"species": 25, "status": "alive", "edit": 1}}}]}
            link.state = client.state
            report = link._local()
            self.assertEqual([(e["area"], e["species"], e.get("edit")) for e in report["encounters"]], [("t1", 25, 1)])
            self.assertEqual(t._soul_run()["t1"]["id"], "p2")
            link._sync()
            states = [data for action, data in client.sent if action in ("coop_soul_state", "coop_soul_sync")]
            self.assertEqual(states[-1].get("party"), [10, 25])

    def test_fix_for_another_player_sends_target(self):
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
            link.menu("fix", data={"area": "z1", "label": "Zone", "kind": "mon", "species": 25, "player": "B"})
            fixes = [data["fix"] for action, data in Client.sent if action == "coop_soul_fix"]
            self.assertEqual(fixes, [{"area": "z1", "label": "Zone", "species": 25, "status": "alive", "player": "B"}])
            self.assertEqual(t._soul_run(), {})


if __name__ == "__main__":
    unittest.main()

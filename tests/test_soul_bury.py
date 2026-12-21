import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from test_soul_fix import Error, RelayFixTests, make_tracker


class RelayBuryTests(RelayFixTests):
    def bury(self, player, area):
        return self.call(player, "coop_soul_fix", area=area, bury=True)

    def test_any_player_can_bury_a_lost_group_for_good(self):
        self.join("A", "B")
        self.sync("A", "z1", "dead")
        self.sync("B", "z1")
        state = self.bury("B", "z1")["soul"]
        self.assertEqual([pair["area"] for pair in state["pairs"]], [])
        self.assertEqual(state["buried"], ["z1"])
        self.sync("A", "z1", "dead")
        self.sync("B", "z1")
        self.assertEqual(self.call("A", "coop_soul_state")["soul"]["pairs"], [])
        with self.assertRaises(Error):
            self.fix("A", "z1")

    def test_group_still_alive_cannot_be_buried(self):
        self.join("A", "B")
        self.sync("A", "z1")
        self.sync("B", "z1")
        with self.assertRaises(Error):
            self.bury("B", "z1")
        self.assertEqual(self.pair("z1")["status"], "linked")


class TrackerBuryTests(unittest.TestCase):
    def test_buried_group_is_no_longer_reported_nor_knocked_out(self):
        with tempfile.TemporaryDirectory() as directory:
            t = make_tracker(directory, [("p1", 4), ("p2", 7)])
            t.soul_status("rom.nds", "S", active=True)
            t.soul_edit("rom.nds", "S", "m1", "mon", "p1", "Route 1")
            t.soul_edit("rom.nds", "S", "m1", "dead")
            self.assertEqual(t.soul_status("rom.nds", "S", active=True)["faint"], ["p1"])
            report = t.soul_status("rom.nds", "S", active=True, buried=["m1"])
            self.assertEqual((report["encounters"], report["faint"]), ([], []))
            self.assertIn("p1", [mon["id"] for mon in report["party"] if not mon["used"]])
            self.assertEqual(t.soul_status("rom.nds", "S", active=True)["encounters"], [])


if __name__ == "__main__":
    unittest.main()

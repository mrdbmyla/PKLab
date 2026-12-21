from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import tracker


class SoulReviveTests(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.t = tracker.Tracker(self.dir.name, lambda species: f"#{species}")
        self.t.rom, self.t.data, self.t.soul_party = "rom.nds", tracker._blank("rom.nds"), {"p1": 4}
        self.t.soul_status("rom.nds", "S", active=True, team="auto")

    def tearDown(self):
        self.dir.cleanup()

    def tick(self, hp):
        self.t._party([{"pid": 1, "species": 4, "hpCur": hp, "hpMax": 20}], 0.0)

    def status(self):
        return self.t.soul_status("rom.nds", "S", active=True)["encounters"][0]["status"]

    def test_revived_pokemon_is_not_marked_dead_again_before_healing(self):
        self.tick(20)
        self.tick(0)
        self.tick(0)
        self.assertEqual(self.status(), "dead")
        self.t.soul_edit("rom.nds", "S", "t1", "alive")
        self.tick(0)
        self.tick(0)
        self.assertEqual(self.status(), "alive")
        self.assertNotIn("p1", self.t.soul_status("rom.nds", "S", active=True)["faint"])
        self.tick(20)
        self.tick(0)
        self.tick(0)
        self.assertEqual(self.status(), "dead")


if __name__ == "__main__":
    unittest.main()

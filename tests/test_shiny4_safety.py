import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import shiny4


class Proc:
    pid = 101

    def poll(self):
        return None


def mon(pid, shiny=False):
    return {"pid": pid, "species": 25, "shiny": shiny}


class Shiny4BaselineTests(unittest.TestCase):
    def setUp(self):
        saved = dict(shiny4.S)
        self.addCleanup(lambda: (shiny4.S.clear(), shiny4.S.update(saved)))
        shiny4.S.update(active=True, loading=False, booting=False, procs=[Proc()], slots=[{}], found=None)

    def run_reads(self, reads):
        clock = [1000.0]
        with mock.patch.object(shiny4.time, "time", lambda: clock[0]):
            for info in reads:
                shiny4.update_slots(lambda pid: info)
                clock[0] += 1.0

    def test_shiny_already_in_party_is_not_a_find_when_game_loads_late(self):
        loading = {"party": [], "foes": [], "ready": False}
        loaded = {"party": [mon(1, shiny=True), mon(2)], "foes": [], "ready": True}
        self.run_reads([loading, loading, loaded, loaded, loaded])
        self.assertIsNone(shiny4.S["found"])

    def test_new_shiny_after_baseline_is_found(self):
        loaded = {"party": [mon(1)], "foes": [], "ready": True}
        caught = {"party": [mon(1), mon(9, shiny=True)], "foes": [], "ready": True}
        self.run_reads([loaded, caught, caught, caught])
        self.assertEqual(shiny4.S["found"], 0)


if __name__ == "__main__":
    unittest.main()

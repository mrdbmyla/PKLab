import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import app
import nds_reader as nds
import tracker

PARTY, FOES = 0x2271000, 0x2300000


def mon(pid, species=25):
    return {"species": species, "level": 5, "hpCur": 20, "hpMax": 20, "pid": pid, "ot": (1, 1)}


def reader(flag, foes):
    made = nds.NdsReader(SimpleNamespace(pm=None), 0, "POKEMON PL")
    made.ptr_addr = 0x2101000
    made.u32 = lambda at: PARTY - made.game["player_offset"]
    made._battle_state = lambda root: (flag, FOES)
    made._second_wild4 = lambda enemy: []
    made._apply_live_hp4 = lambda mons: None
    made.read_party = lambda at: [dict(m) for m in (foes if at == FOES else [mon(1)])]
    return made


class FalseBattle(unittest.TestCase):
    def logs(self, *states):
        state = Mock(nds_in_battle=False, hack_mode=False, catch_read_t=float("inf"), catch_cache=(None, None))
        for flag, foes in states:
            state.nds = reader(flag, foes)
            state.nds.mem = state.mem
            with patch.object(state.nds, "read_location", return_value=None), patch.object(state.nds, "game_clock", return_value=None), \
                    patch.object(state.nds, "is_wild", return_value=True):
                self.assertTrue(app.State.tick_once_nds(state))
        return [call.args[0] for call in state.log.call_args_list], [call.args[3] for call in state._write_output.call_args_list]

    def test_a_menu_or_the_pc_is_not_announced(self):
        self.assertEqual(self.logs((False, []), (True, []), (False, [])), ([], [None] * 3))

    def test_a_real_battle_is_announced_once_its_foes_are_read(self):
        logs, kinds = self.logs((True, []), (True, [mon(9, 16)]), (False, []))
        self.assertEqual(logs, ["[NDS] début de combat", "[NDS] fin de combat"])
        self.assertEqual(kinds, [None, "wild", None])

    def test_the_game_flag_still_guards_every_write(self):
        self.assertTrue(reader(True, []).snapshot()[3])
        self.assertFalse(reader(False, []).snapshot()[3])


class FalseCapture(unittest.TestCase):
    def captures(self, received):
        with tempfile.TemporaryDirectory() as folder, patch.object(tracker.time, "time") as clock:
            journal = tracker.Tracker(folder, str)
            clock.return_value = 1000.0

            def play(foes, party, kind, times):
                for _ in range(times):
                    clock.return_value += 0.5
                    journal.update("jeu.nds", [("Wild", m) for m in foes], [{"mon": m} for m in party], kind, "z1")

            play([], [mon(1)], None, 4)
            play([mon(9, 16)], [mon(1)], "wild", 6)
            play([], [mon(1)], None, 2)
            play([], [mon(1), received], None, 6)
            self.assertIn(f"p{received['pid']}", journal.data["seen"])
            return journal.data["captures"]

    def test_the_wild_one_that_was_met_is_a_capture(self):
        self.assertEqual(self.captures(mon(9, 16)), 1)

    def test_another_one_of_the_same_species_is_not(self):
        self.assertEqual(self.captures(mon(10, 16)), 0)


if __name__ == "__main__":
    unittest.main()

import ast
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from concurrent.futures import ThreadPoolExecutor
from types import SimpleNamespace
from unittest.mock import Mock

APP = Path(__file__).resolve().parents[1] / "app"
sys.path.insert(0, str(APP))
import tracker


def app_functions(*names, **ns):
    nodes = [n for n in ast.parse((APP / "app.py").read_bytes()).body
             if isinstance(n, ast.FunctionDef) and n.name in names]
    assert {n.name for n in nodes} == set(names)
    exec(compile(ast.Module(body=nodes, type_ignores=[]), "app.py", "exec"), ns)
    return ns


class SoulDeathTests(unittest.TestCase):
    def test_own_dead_pokemon_stays_knocked_out_after_heal(self):
        with tempfile.TemporaryDirectory() as directory:
            t = tracker.Tracker(directory, lambda species: f"#{species}")
            t.rom, t.data, t.soul_party = "rom.nds", tracker._blank("rom.nds"), {"p1": 4, "p2": 7}
            t.soul_status("rom.nds", "S", active=True, team="auto")
            t._soul_ko("p1")
            report = t.soul_status("rom.nds", "S", active=True, lost=["t1"])
            self.assertEqual(set(report["faint"]), {"p1"})

    def x4(self, snaps, main_battle=False):
        procs = [SimpleNamespace(pid=10 + i, args=["melonDS.exe"], poll=lambda: None) for i in range(len(snaps))]
        readers = {proc.pid: Mock(**{"faint_party.return_value": {"p1"}, "snapshot.return_value": snap})
                   for proc, snap in zip(procs, snaps)}
        state = SimpleNamespace(mem=object(), nds=Mock(), nds_party_addr=0x2234000, log=Mock())
        ns = app_functions("soul_faint", "_x4_soul_faint", STATE=state, _in_battle=lambda: main_battle,
                           _log_ignored=Mock(), shiny4=SimpleNamespace(active=lambda: True, S={"procs": procs}),
                           _x4_soul_reader=lambda proc: readers[proc.pid], _x4_soul_forget=Mock(), _X4_SOUL_READERS={})
        return ns["soul_faint"]({"p1"}), readers, state

    def test_x4_knocks_out_in_every_window(self):
        done, readers, state = self.x4([(0x2234000 + i, [], [], False) for i in range(4)])
        self.assertEqual(done, {"p1"})
        for i, reader in enumerate(readers.values()):
            reader.faint_party.assert_called_once_with(0x2234000 + i, {"p1"})
        state.nds.faint_party.assert_not_called()

    def test_x4_skips_only_windows_in_battle_or_unreadable(self):
        snaps = [(0x2234000, [], [1], True), (0x2234000, [], [], False), None, (0x2234000, [], [], False)]
        done, readers, _ = self.x4(snaps, main_battle=True)
        self.assertEqual(done, {"p1"})
        called = [pid for pid, reader in readers.items() if reader.faint_party.called]
        self.assertEqual(called, [11, 13])

    def test_soul_link_keeps_syncing_during_coop_hunt(self):
        hunt = SimpleNamespace(wake=threading.Event(), target="next")
        soul = Mock()
        story = Mock()
        story._state.return_value = {"soulStarted": True}

        def pulse(state):
            hunt.wake.set()

        soul.pulse.side_effect = pulse
        ns = app_functions("_coop_hunt_standby", "_finish_coop_hunt", ThreadPoolExecutor=ThreadPoolExecutor,
                           time=__import__("time"), CoopPartyMovement=type("C", (), {}), SocialError=Exception,
                           _log_ignored=Mock(), _COOP_HUNT=hunt)
        direct = Mock()
        self.assertEqual(ns["_coop_hunt_standby"](hunt, direct, story, soul), "next")
        soul.pulse.assert_called_with({"soulStarted": True})


if __name__ == "__main__":
    unittest.main()

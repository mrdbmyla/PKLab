import os
import sys
import tempfile
import threading
import types
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import app
import shiny4

ON_WINDOWS = sys.platform == "win32"


class Proc:
    pid = 4242

    def __init__(self, exe="melonDS.exe"):
        self.args = [exe]
        self.dead = False
        self.killed = 0

    def poll(self):
        return 1 if self.dead else None

    def kill(self):
        self.killed += 1
        self.dead = True

    def wait(self, timeout=None):
        return 1


def toml(folder, layout):
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "melonDS.toml").write_text(f"[Instance0.Window0]\nScreenLayout = {layout}\n", encoding="utf-8")


class ExitCase(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        saved = dict(shiny4.S)
        self.addCleanup(lambda: (shiny4.S.clear(), shiny4.S.update(saved)))
        self.normal, self.hunt = self.root / "melonds", self.root / "shiny4" / "2"
        toml(self.normal, 0)
        toml(self.hunt, 2)
        self.proc = Proc(str(self.hunt / "melonDS.exe"))
        self.kept = {"index": 1, "proc": self.proc, "hwnd": 77, "dir": str(self.hunt), "stem": "jeu", "rom": "jeu.nds"}
        shiny4.S.update(active=False, kept=self.kept)
        self.user32 = mock.Mock()
        self.logs = []
        for name, value in {"BASE_DIR": str(self.root), "CURRENT_EMULATOR_PROC": self.proc, "CURRENT_ENGINE_KEY": "melonds",
                            "CURRENT_CANVAS_HWND": 77, "CURRENT_ROM_PATH": "jeu.nds", "_DS_RATIO": [None, 0, 2 / 3],
                            "_user32": lambda: self.user32, "_resize_embedded_canvas": mock.Mock(),
                            "STATE": types.SimpleNamespace(log=self.logs.append)}.items():
            patch = mock.patch.object(app, name, value)
            patch.start()
            self.addCleanup(patch.stop)

    def restore(self, set_layout):
        with mock.patch.dict(sys.modules, melon_layout=types.SimpleNamespace(set_layout=set_layout)), \
                mock.patch.object(app.time, "sleep"):
            app._shiny4_restore_layout(self.kept)


class KeptLayoutTests(ExitCase):
    def test_ratio_follows_the_restored_layout(self):
        during = []

        def set_layout(hwnd, name):
            during.append((hwnd, name, app._game_ratio("PLATINUM")))

        self.restore(set_layout)
        self.assertEqual([(77, "Natural")], [d[:2] for d in during])
        self.assertAlmostEqual(8 / 3, during[0][2], places=2)
        self.assertAlmostEqual(2 / 3, app._game_ratio("PLATINUM"), places=2)
        app._resize_embedded_canvas.assert_called_once()

    def test_ratio_stays_on_the_file_when_the_menu_fails(self):
        self.restore(lambda hwnd, name: "menu introuvable")
        self.assertAlmostEqual(8 / 3, app._game_ratio("PLATINUM"), places=2)
        self.assertEqual(1, len(self.logs))
        self.assertIn("menu introuvable", self.logs[0])

    def test_player_layout_comes_back(self):
        toml(self.normal, 3)
        names = []
        self.restore(lambda hwnd, name: names.append(name))
        self.assertEqual(["Hybrid"], names)

    def test_side_by_side_player_needs_no_menu(self):
        toml(self.normal, 2)
        set_layout = mock.Mock()
        self.restore(set_layout)
        set_layout.assert_not_called()
        self.assertAlmostEqual(8 / 3, app._game_ratio("PLATINUM"), places=2)

    def test_waits_for_a_window_hidden_by_a_dialog_or_locked_by_friends(self):
        self.user32.IsWindowVisible.side_effect = [False, True, True]
        self.user32.IsWindowEnabled.side_effect = [False, True]
        set_layout = mock.Mock(return_value=None)
        self.restore(set_layout)
        self.assertEqual(3, self.user32.IsWindowVisible.call_count)
        set_layout.assert_called_once_with(77, "Natural")

    def test_ratio_ignored_once_another_game_runs(self):
        self.restore(lambda hwnd, name: None)
        other = Proc(str(self.normal / "melonDS.exe"))
        toml(self.normal, 2)
        with mock.patch.object(app, "CURRENT_EMULATOR_PROC", other):
            self.assertAlmostEqual(8 / 3, app._game_ratio("PLATINUM"), places=2)


class KeptQuickStateTests(ExitCase):
    def setUp(self):
        super().setUp()
        self.src, self.dst = self.hunt / "jeu.ml1", self.root / "etats" / "jeu.ml1"
        self.dst.parent.mkdir()
        self.src.write_bytes(b"MELNancien")
        self.dst.write_bytes(b"MELNancien")
        self.kept.update(pairs=[(str(self.hunt / "jeu.sav"), str(self.root / "jeu.sav")), (str(self.src), str(self.dst))],
                         seen={str(self.src): os.path.getmtime(self.src)}, backed=set())
        patch = mock.patch.object(app, "state1_path", return_value=str(self.dst))
        patch.start()
        self.addCleanup(patch.stop)

    def test_save_reaches_the_library_state(self):
        def hotkey(load=False, settle=None):
            self.src.write_bytes(b"MELNnouveau")
            os.utime(self.src, (2_000_000_000, 2_000_000_000))
            return True

        with mock.patch.object(app, "_send_emulator_state_hotkey", hotkey):
            self.assertTrue(app.send_save_state_hotkey(load=False))
        self.assertEqual(b"MELNnouveau", self.dst.read_bytes())
        self.assertTrue(app.melonds_states.matches(self.dst))

    def test_save_that_never_lands_is_reported(self):
        with mock.patch.object(app, "_send_emulator_state_hotkey", return_value=True), \
                mock.patch.object(app, "_wait_new_file", return_value=False):
            self.assertFalse(app.send_save_state_hotkey(load=False))
        self.assertEqual(b"MELNancien", self.dst.read_bytes())

    def test_load_uses_the_kept_window(self):
        with mock.patch.object(app, "_send_emulator_state_hotkey", return_value=True) as hotkey:
            self.assertTrue(app.send_save_state_hotkey(load=True))
        hotkey.assert_called_once_with(True, None)

    def test_buttons_are_offered(self):
        self.assertTrue(app.shiny4_status()["quickState"])


class HuntWindowTests(ExitCase):
    def test_others_die_at_once_and_the_kept_one_survives(self):
        procs = [Proc() for _ in range(4)]
        shiny4.S.update(active=True, kept=None, procs=procs, hwnds=[1, 2, 3, 4], dirs=["a", "b", "c", "d"], stem="jeu", rom="jeu.nds")
        with mock.patch.object(shiny4.subprocess, "run") as run:
            self.assertEqual(3, shiny4.promote(2)["hwnd"])
        self.assertEqual([1, 1, 0, 1], [p.killed for p in procs])
        run.assert_not_called()

    def test_late_retile_cannot_clip_the_kept_window(self):
        entered, leave, clipped = threading.Event(), threading.Event(), []
        shiny4.S.update(active=True, kept=None, procs=[Proc()], hwnds=[1], dirs=["a"], stem="jeu", rom="jeu.nds", own=9, layout=2, pads={},
                        geom=lambda: (0, 0, 800, 600))

        def pad(hwnd, pads):
            entered.set()
            leave.wait(2)
            return 16, 39

        with mock.patch.multiple(shiny4, _pad=pad, _dpi=lambda h: 1.0, _menu_height=lambda h, f: 25, _u=lambda: mock.Mock(),
                                 _clip=lambda *a: clipped.append(shiny4.S["active"]), create=True), \
                mock.patch.object(shiny4.ctypes, "windll", mock.Mock(), create=True):
            tiling = threading.Thread(target=shiny4.tile)
            tiling.start()
            entered.wait(2)
            keeping = threading.Thread(target=shiny4.promote, args=(0,))
            keeping.start()
            keeping.join(0.2)
            leave.set()
            tiling.join()
            keeping.join()
        self.assertEqual([True], clipped)


class SingleWindowFitTests(ExitCase):
    def fit(self, pads):
        shiny4.S["pads"] = pads
        size = [0, 0]
        moves, clips = [], []

        def place(hwnd, after, x, y, w, h, flags):
            size[:] = w, h
            moves.append((x, y, w, h))

        self.user32.SetWindowPos.side_effect = place
        with mock.patch.object(app, "_window_rect", lambda u, h: (0, 0, *size)), mock.patch.object(app, "_embed_geometry"), \
                mock.patch.object(shiny4, "_clip", lambda *a: clips.append(a)):
            app._fit_and_center(self.user32, 77, 320, 48, 1064, 813)
        return moves, clips

    def test_game_fills_the_area_despite_the_stale_qt_frame(self):
        moves, clips = self.fit({77: (16, 39)})
        self.assertEqual([(320, 48, 1080, 852)], moves)
        self.assertEqual([(77, 1064, 813, True)], clips)

    def drift(self, *found):
        with mock.patch.object(shiny4, "measured_pad", side_effect=found), mock.patch.object(app, "_PAD_SEEN", [None, None]):
            return [app._pad_drifted(77) for _ in found]

    def test_a_late_qt_resize_does_not_change_the_margin(self):
        shiny4.S["pads"] = {77: (16, 39)}
        self.assertEqual([False] * 4, self.drift((32, 78), (16, 39), None, (0, 0)))
        self.assertEqual({77: (16, 39)}, shiny4.S["pads"])

    def test_a_lasting_margin_change_is_followed(self):
        shiny4.S["pads"] = {77: (16, 39)}
        self.assertEqual([False, True], self.drift((0, 0), (0, 0)))
        self.assertEqual({77: (0, 0)}, shiny4.S["pads"])

    def test_no_frame_gap_means_no_clip(self):
        moves, clips = self.fit({})
        self.assertEqual([(320, 48, 1064, 813)], moves)
        self.assertFalse(clips[0][3])


@unittest.skipUnless(ON_WINDOWS, "UI Automation : Windows")
class QuitLoadTests(ExitCase):
    def restore_with(self, hunt):
        calls = []
        with mock.patch.object(app, "_launch_emulator", return_value=(True, None)), \
                mock.patch.object(app, "_shiny4_quit_load", lambda *a: calls.append(a)), \
                mock.patch.object(app, "STATE", None):
            self.assertEqual((True, None), app._shiny4_restore("jeu.nds", hunt))
            for t in threading.enumerate():
                if t is not threading.current_thread() and t.daemon and getattr(t, "_target", None):
                    t.join(0.2)
        return calls

    def test_the_normal_launch_is_the_only_one_to_load_the_state(self):
        self.assertEqual([], self.restore_with(None))

    def test_coop_still_loads_its_state(self):
        hunt = object()
        self.assertEqual([(self.proc, hunt)], self.restore_with(hunt))

    def coop_presses(self, scores):
        scores = iter(scores)
        presses, clock = [], [0.0]
        hunt = object()
        probe = None if scores is None else (lambda: next(scores), 0.6)
        with mock.patch.object(app.shiny4, "_running", return_value=True), \
                mock.patch.object(app.shiny4, "_fake_activate"), \
                mock.patch.object(app.shiny4, "_post_key", lambda h, vk, up: up or presses.append(vk)), \
                mock.patch.object(app, "_state1_for_resume", return_value="jeu.ml1"), \
                mock.patch.object(app, "_state_loaded_probe", return_value=probe), \
                mock.patch.object(app, "_finish_coop_hunt") as finish, \
                mock.patch.object(app.time, "time", lambda: clock[0]), \
                mock.patch.object(app.time, "sleep", lambda s: clock.__setitem__(0, clock[0] + s)):
            app._shiny4_quit_load(self.proc, hunt)
        finish.assert_called_once_with(hunt, self.proc)
        return len(presses)

    def test_coop_does_not_load_twice_once_the_state_is_there(self):
        self.assertEqual(1, self.coop_presses([0.1, 0.97]))

    def test_coop_tries_again_when_the_key_was_lost(self):
        self.assertEqual(2, self.coop_presses([0.1, 0.1, 0.97]))


class MenuTests(unittest.TestCase):
    def run_pick(self, results):
        import melon_layout
        pick = mock.Mock(side_effect=results)
        with mock.patch.object(melon_layout, "_pick", pick), mock.patch.object(melon_layout.time, "sleep"), \
                mock.patch.object(melon_layout, "_close_popups", return_value=True) as close:
            return melon_layout.set_layout(1, "Natural"), pick.call_count, close.call_count

    def test_retries_then_succeeds_and_always_closes_menus(self):
        self.assertEqual((None, 3, 3), self.run_pick(["menu introuvable", OSError("occupé"), None]))

    def test_reports_the_reason_after_three_failures(self):
        self.assertEqual(("menu introuvable", 3, 3), self.run_pick(["menu introuvable"] * 3))


if __name__ == "__main__":
    unittest.main()

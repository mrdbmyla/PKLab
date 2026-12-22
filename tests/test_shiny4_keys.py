import sys
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import osdep
import shiny4


@unittest.skipUnless(osdep.IS_WIN, "Windows")
class KeyTests(unittest.TestCase):
    def setUp(self):
        saved = dict(shiny4.S)
        self.addCleanup(lambda: (shiny4.S.clear(), shiny4.S.update(saved)))
        shiny4.S.update(active=True, hwnds=[1, 2, 3, 4], gen=50, loading=False, loader=None, slots=[{}], own=9, input_blocked=None,
                        engine="melonds")
        self.sent = []

    def test_reset_reaches_the_four_windows_together(self):
        with mock.patch.multiple(shiny4, AFTER_LOAD=None, _fake_activate=lambda _h: None,
                                 _post_key=lambda hs, vk, up: self.sent.append((tuple(hs), vk, up))):
            self.assertTrue(shiny4.load_all())
        self.assertEqual(self.sent, [((1, 2, 3, 4), shiny4.VK_F1, False), ((1, 2, 3, 4), shiny4.VK_F1, True)])

    def run_loop(self, wanted, blocked=lambda: False):
        class Pad:
            def XInputGetState(self, _i, _ref):
                return 0
        shiny4.S["input_blocked"] = blocked
        with mock.patch.multiple(shiny4, _xinput=lambda: Pad(), _ours=lambda _u: False, pad_keys=lambda _g: set(wanted),
                                 _post_key=lambda hs, vk, up: self.sent.append((tuple(hs), vk, up))):
            thread = threading.Thread(target=shiny4._input_loop, args=(50,))
            thread.start()
            yield
            shiny4.S["gen"] = 51
            thread.join(2)
        self.assertFalse(thread.is_alive())

    def wait(self, count):
        end = time.time() + 2
        while len(self.sent) < count and time.time() < end:
            time.sleep(0.002)

    def test_a_held_key_is_pressed_once_and_released_when_the_hunt_ends(self):
        for _ in self.run_loop({0x41}):
            self.wait(1)
            time.sleep(0.05)
            self.assertEqual(self.sent, [((1, 2, 3, 4), 0x41, False)])
        self.assertEqual(self.sent[1:], [((1, 2, 3, 4), 0x41, True)])

    def test_a_blocked_keyboard_releases_the_held_key(self):
        block = []
        for _ in self.run_loop({0x41}, lambda: bool(block)):
            self.wait(1)
            block.append(1)
            self.wait(2)
            time.sleep(0.03)
        self.assertEqual(self.sent, [((1, 2, 3, 4), 0x41, False), ((1, 2, 3, 4), 0x41, True)])


if __name__ == "__main__":
    unittest.main()

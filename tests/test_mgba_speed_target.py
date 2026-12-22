import struct
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import app

BASE = 0x10000


def lock(spin):
    return struct.pack("<qiiQQQ", -1, -1, 0, 0, 0, spin)


def sync(spin, water=0x930, fps=60.0, first=0x020007D0):
    return lock(first) + struct.pack("<QQQQ", 0, 0x311FFF770, 1, 0x1A08C0F9480) + lock(spin) + struct.pack("<QfI", water, fps, 0)


class FakePm:
    def __init__(self, data):
        self.data = data

    def read_bytes(self, address, size):
        return bytes(self.data[address - BASE:address - BASE + size])


def find(*blocks, gap=64, start=0):
    data = bytearray(start)
    places = []
    for block in blocks:
        places.append(BASE + len(data) + 0x78)
        data += block + bytes(gap)
    pm = FakePm(bytes(data))
    with mock.patch.object(app, "IS_WIN", True), mock.patch.object(app, "_speed_regions", lambda *a: [(BASE, len(data))]):
        return app._find_speed_target(pm, "mgba"), places


class MgbaSpeedTargetTests(unittest.TestCase):
    def test_target_is_found_whatever_windows_did_to_the_spin_count(self):
        for spin in (0x020007D0, 0x020007CF, 0x020007AA, 0x02000001, 0x02000FA0):
            with self.subTest(spin=hex(spin)):
                found, places = find(sync(spin))
                self.assertEqual((places[0], "<f", 60.0), found)

    def test_target_across_two_scan_blocks(self):
        for shift in range(0, 0x88, 8):
            found, places = find(sync(0x020007AA), start=app._SPEED_SCAN_CHUNK - shift)
            self.assertEqual(places[0], found and found[0], hex(shift))

    def test_other_locks_are_ignored(self):
        found, places = find(sync(0x020007D0, water=0x1A08BDEAA30), sync(0x020007AA), sync(0x020007AA, fps=0.0), sync(0x0, fps=59.7253))
        self.assertEqual(places[1], found and found[0])

    def test_a_lone_lock_followed_by_a_likely_value_is_not_the_target(self):
        decoy = bytes(0x48) + lock(0x020007D0) + struct.pack("<Qf", 0, 59.521)
        for blocks, index in (((decoy, sync(0x020007A1)), 1), ((sync(0x020007A1), decoy), 0)):
            found, places = find(*blocks)
            self.assertEqual((places[index], "<f", 60.0), found)

    def test_two_candidates_change_nothing(self):
        self.assertIsNone(find(sync(0x020007AA), sync(0x020007D0))[0])


class WritablePm(FakePm):
    def write_bytes(self, address, data, size):
        self.data[address - BASE:address - BASE + size] = data[:size]


class MgbaMaxSpeedTests(unittest.TestCase):
    def target(self, waiting):
        block = bytearray(sync(0x020007AA))
        block[0x38] = waiting
        self.pm = WritablePm(block)
        return {"pid": 7, "addr": BASE + 0x78, "fmt": "<f", "base": 60.0, "pm": self.pm}

    def write(self, t, speed):
        with mock.patch.object(app, "IS_WIN", True):
            app._write_speed(t, speed)
        return struct.unpack_from("<f", self.pm.data, 0x78)[0], self.pm.data[0x38]

    def test_max_stops_waiting_for_the_sound_and_other_steps_wait_again(self):
        t = self.target(1)
        self.assertEqual([(60.0 * s, int(s != 100)) for s in (1, 20, 100, 100, 5, 100, 1)],
                         [self.write(t, s) for s in (1, 20, 100, 100, 5, 100, 1)])

    def test_a_player_without_sound_sync_keeps_it_off(self):
        t = self.target(0)
        self.assertEqual([0, 0, 0], [self.write(t, s)[1] for s in (1, 100, 2)])

    def screen(self, waiting, video):
        block = bytearray(8) + bytearray(sync(0x020007AA))
        block[0x40], block[4] = waiting, video
        self.pm = WritablePm(block)
        t = {"pid": 7, "addr": BASE + 0x80, "fmt": "<f", "base": 60.0, "pm": self.pm}

        def write(speed):
            with mock.patch.object(app, "IS_WIN", True):
                app._write_speed(t, speed)
            return self.pm.data[0x40], self.pm.data[4]
        return write

    def test_fast_speeds_stop_waiting_for_the_screen_and_normal_speed_gives_it_back(self):
        for sound in (0, 1):
            write = self.screen(sound, 1)
            self.assertEqual([(sound, 1), (1, 0), (1, 0), (0, 0), (1, 0), (sound, 1), (1, 0)],
                             [write(s) for s in (1, 5, 5, 100, 20, 1, 2)])

    def test_a_player_without_screen_sync_never_gets_it(self):
        write = self.screen(1, 0)
        self.assertEqual([(1, 0), (0, 0), (1, 0)], [write(s) for s in (5, 100, 1)])

    def test_a_choice_made_in_the_mgba_menu_meanwhile_is_kept(self):
        write = self.screen(0, 1)
        write(5)
        self.pm.data[0x40] = 0
        self.assertEqual((0, 1), write(1))

    def test_unknown_flags_are_left_alone(self):
        write = self.screen(0, 1)
        self.pm.data[4] = 7
        self.assertEqual((0, 7), write(5))

    def test_a_new_process_is_read_again(self):
        t = self.target(0)
        self.write(t, 2)
        other = self.target(1)
        t.update(pid=8, pm=other["pm"])
        self.assertEqual((6000.0, 0), self.write(t, 100))
        self.assertEqual((60.0, 1), self.write(t, 1))


if __name__ == "__main__":
    unittest.main()

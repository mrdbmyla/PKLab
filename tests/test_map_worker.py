import os
import sys
import threading
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import gen3_maps
import gen4_maps
import gen5_maps
import map_worker
import nds_rebuild
import osdep


class FillTests(unittest.TestCase):
    def test_a_slow_drawing_is_left_to_the_worker_with_the_zone_already_named(self):
        jobs = []
        bundle = map_worker.fill({"name": "Z", "image": None}, lambda: False, lambda: ("/a.png", 4, 5, 6, 7), self.fail, jobs.append)
        self.assertEqual(bundle, {"name": "Z", "image": None, "pending": True})
        jobs[0]()
        self.assertEqual(bundle, {"name": "Z", "image": "/a.png", "width": 4, "height": 5, "originX": 6, "originY": 7})

    def test_a_cached_drawing_is_used_at_once(self):
        bundle = map_worker.fill({}, lambda: True, lambda: ("/a.png", 4, 5), self.fail, self.fail)
        self.assertEqual(bundle, {"image": "/a.png", "width": 4, "height": 5})

    def test_a_failed_drawing_stops_waiting_and_is_reported(self):
        jobs, errors = [], []

        def broken():
            raise OSError("x")
        bundle = map_worker.fill({"image": None}, lambda: False, broken, errors.append, jobs.append)
        jobs[0]()
        self.assertEqual(bundle, {"image": None})
        self.assertEqual(len(errors), 1)


class WorkerTests(unittest.TestCase):
    def test_only_the_last_zone_waits_behind_a_running_drawing(self):
        worker, gate, started, done, seen = map_worker.MapWorker(), threading.Event(), threading.Event(), threading.Event(), []
        worker(lambda: (started.set(), gate.wait(5), seen.append("a")))
        self.assertTrue(started.wait(5))
        worker(lambda: seen.append("b"))
        worker(lambda: (seen.append("c"), done.set()))
        self.assertEqual(seen, [])
        gate.set()
        self.assertTrue(done.wait(5))
        self.assertEqual(seen, ["a", "c"])
        done.clear()
        worker(done.set)
        self.assertTrue(done.wait(5))


class ZoneBundleTests(unittest.TestCase):
    def test_gen4_zone_is_known_before_its_map_is_drawn(self):
        jobs = []

        def plan(*_args, draw=True):
            return ("/z.png", 1, 2, 3, 4) if draw else False
        with mock.patch.multiple(gen4_maps, zone_header=lambda *_: "ROUTE_1", zone_display_name=lambda *_: "Route 1", is_cave=lambda *_: False,
                                 _raw_encounters=lambda *_: [], soul_area=lambda *_: 9, zone_plan=plan):
            bundle = gen4_maps.get_zone_bundle(next(iter(gen4_maps.GAMES)), 3, later=jobs.append)
            self.assertEqual((bundle["displayName"], bundle["soulArea"], bundle["image"], bundle["pending"]), ("Route 1", 9, None, True))
            jobs[0]()
        self.assertEqual((bundle["image"], bundle["originY"], "pending" in bundle), ("/z.png", 4, False))

    def test_gen3_zone_is_known_before_its_map_is_drawn(self):
        jobs = []
        game = next(iter(gen3_maps.GEN3_REPO_BY_GAME))
        with mock.patch.multiple(gen3_maps, map_name_from_group_num=lambda *_: "Route1", _load_map_json=lambda *_: {"id": "M"}, get_encounters=lambda *_: None,
                                 zone_display_name=lambda *_: "Route 1", soul_area=lambda *_: 9, _ROM_PATH={"path": None}, _image_cached=lambda *_: False,
                                 get_map_image=lambda *_a, **_k: (os.path.join(gen3_maps._BASE_DIR, "m.png"), 5, 6)):
            bundle = gen3_maps.get_map_bundle(game, 0, 1, later=jobs.append)
            self.assertEqual((bundle["displayName"], bundle["image"], bundle["pending"]), ("Route 1", None, True))
            jobs[0]()
        self.assertEqual((bundle["image"], bundle["width"], bundle["height"]), ("/m.png", 5, 6))

    def test_platinum_encounter_table_is_found_without_a_download_per_zone(self):
        areas = b'\x00\x00\x02\x06\x16\x14\x15\x15\x1f\x1f\x1f"""""""\x15\x1f\x1f\x1f\x1f\x14\x1f\x1f\x1f\x1f(\x1f\x1f\x14\x14\x0f\x16\x18\x15\x15\x1f\x1f'
        count = 60
        table = bytearray(24 * count)
        for zone in range(count):
            table[24 * zone] = areas[zone] if zone < len(areas) else 9
            table[24 * zone + 14:24 * zone + 16] = (zone % 7).to_bytes(2, "little")
        arm9 = b"\xAA" * 101 + bytes(table) + b"\xAA" * 50
        fetched = []
        with mock.patch.object(nds_rebuild, "arm9_read", lambda _rom: (arm9,)), \
                mock.patch.multiple(gen4_maps, _lines=lambda *_: ["MAP"] * count, _zone_header_json=lambda _game, zone: fetched.append(zone)):
            ids = gen4_maps._pt_encounter_ids(b"", 7)
        self.assertEqual(fetched, [])
        self.assertEqual(ids, [zone % 7 for zone in range(count)])

    def test_every_generation_accepts_the_worker(self):
        for function in (gen3_maps.get_map_bundle, gen4_maps.get_zone_bundle, gen5_maps.get_zone_bundle):
            self.assertIn("later", function.__code__.co_varnames)


@unittest.skipUnless(osdep.IS_WIN, "Windows")
class ProcessHandleTests(unittest.TestCase):
    def test_a_forgotten_reader_gives_its_process_handle_back(self):
        import ctypes
        import nds_mem
        mem = nds_mem.NdsMemory(os.path.basename(sys.executable), os.getpid(), require_pid=True)
        mem.attach()
        kernel, count = ctypes.windll.kernel32, ctypes.c_ulong()
        kernel.GetCurrentProcess.restype = ctypes.c_void_p
        me = ctypes.c_void_p(kernel.GetCurrentProcess())
        kernel.GetProcessHandleCount(me, ctypes.byref(count))
        before = count.value
        with mock.patch.object(nds_mem.NdsMemory, "candidates", lambda _self: [os.getpid()]):
            for _ in range(20):
                nds_mem.NdsMemory("x", os.getpid()).attach()
        kernel.GetProcessHandleCount(me, ctypes.byref(count))
        self.assertLess(count.value - before, 10)
        mem.close()


if __name__ == "__main__":
    unittest.main()

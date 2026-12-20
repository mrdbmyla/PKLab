import builtins
import json
import os
import sys
import tempfile
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

APP = str(Path(__file__).resolve().parents[1] / "app")
if APP not in sys.path:
    sys.path.insert(0, APP)

import gen3_maps
import gen4_maps

_real_open = builtins.open


class _Crashing:
    def __init__(self, f):
        self.f = f

    def __enter__(self):
        return self

    def __exit__(self, *a):
        self.f.close()
        return False

    def write(self, data):
        self.f.write(data[:len(data) // 2])
        self.f.flush()
        raise OSError("disque plein")

    def __getattr__(self, name):
        return getattr(self.f, name)


def crashing_open(file, mode="r", *a, **k):
    f = _real_open(file, mode, *a, **k)
    if "w" in mode:
        return _Crashing(f)
    return f


def leftovers(root):
    return [p for p in Path(root).rglob("*") if p.is_file()]


class MapCacheAtomicTests(unittest.TestCase):
    def test_gen3_interrupted_download_leaves_no_partial_cache_file(self):
        with tempfile.TemporaryDirectory() as d:
            target = os.path.join(d, "pokeemerald", "map_groups.json")
            payload = json.dumps({"group_order": ["a", "b", "c"]}).encode()
            with mock.patch.object(gen3_maps, "CACHE_DIR_ROOT", d), \
                    mock.patch.object(gen3_maps, "_fetch", return_value=payload), \
                    mock.patch("builtins.open", crashing_open):
                with self.assertRaises(OSError):
                    gen3_maps._fetch_json_cached("u", target)
            self.assertFalse(os.path.exists(target))
            with mock.patch.object(gen3_maps, "CACHE_DIR_ROOT", d), \
                    mock.patch.object(gen3_maps, "_fetch", return_value=payload):
                self.assertEqual(gen3_maps._fetch_json_cached("u", target), json.loads(payload))
            self.assertEqual(Path(target).read_bytes(), payload)
            self.assertEqual(len(leftovers(d)), 1)

    def test_gen4_interrupted_download_leaves_no_partial_cache_file(self):
        with tempfile.TemporaryDirectory() as d:
            payload = b'{"k": [1, 2, 3, 4]}'
            repo = next(g["repo"] for g in gen4_maps.GAMES.values())
            target = os.path.join(d, repo, "groups.json")
            response = mock.MagicMock()
            response.__enter__.return_value.read.return_value = payload
            with mock.patch.object(gen4_maps, "CACHE_DIR_ROOT", d), \
                    mock.patch("urllib.request.urlopen", return_value=response), \
                    mock.patch("builtins.open", crashing_open):
                with self.assertRaises(OSError):
                    gen4_maps._fetch_cached(repo, "x/groups.json", "groups.json")
            self.assertFalse(os.path.exists(target))
            with mock.patch.object(gen4_maps, "CACHE_DIR_ROOT", d), \
                    mock.patch("urllib.request.urlopen", return_value=response):
                self.assertEqual(gen4_maps._fetch_cached(repo, "x/groups.json", "groups.json"), payload)
            self.assertEqual(Path(target).read_bytes(), payload)
            self.assertEqual(len(leftovers(d)), 1)

    def test_gen4_missing_marker_is_still_written(self):
        with tempfile.TemporaryDirectory() as d:
            repo = next(g["repo"] for g in gen4_maps.GAMES.values())
            err = urllib.error.HTTPError("u", 404, "nf", {}, None)
            with mock.patch.object(gen4_maps, "CACHE_DIR_ROOT", d), \
                    mock.patch("urllib.request.urlopen", side_effect=err):
                self.assertIsNone(gen4_maps._fetch_cached(repo, "x/a.json", "a.json"))
                self.assertTrue(os.path.exists(os.path.join(d, repo, "a.json.none")))

    def test_gen3_interrupted_metadata_write_does_not_poison_rendered_map(self):
        with tempfile.TemporaryDirectory() as d:
            repo = "pokeemerald"
            img_dir = os.path.join(d, repo, "images")
            with mock.patch.object(gen3_maps, "CACHE_DIR_ROOT", d), \
                    mock.patch.object(gen3_maps, "_load_map_json", return_value={"layout": "L"}), \
                    mock.patch.object(gen3_maps, "_load_layouts",
                                      return_value={"L": {"width": 1, "height": 1, "primary_tileset": "p",
                                                          "secondary_tileset": "s", "blockdata_filepath": "b.bin"}}), \
                    mock.patch.object(gen3_maps, "_load_tileset", return_value=None), \
                    mock.patch.object(gen3_maps, "_fetch_cached", return_value=b"\0\0"), \
                    mock.patch.object(gen3_maps, "_metatile_image", return_value=None):
                def open_crash_on_json(file, mode="r", *a, **k):
                    if "w" in mode and ".json" in os.path.basename(str(file)):
                        return crashing_open(file, mode, *a, **k)
                    return _real_open(file, mode, *a, **k)

                with mock.patch("builtins.open", open_crash_on_json):
                    with self.assertRaises(OSError):
                        gen3_maps.get_map_image(repo, "M")
                path, w, h = gen3_maps.get_map_image(repo, "M")
                self.assertEqual((w, h), (1, 1))
                self.assertTrue(os.path.exists(path))
            self.assertFalse([p for p in leftovers(img_dir) if ".tmp" in p.name])


if __name__ == "__main__":
    unittest.main()

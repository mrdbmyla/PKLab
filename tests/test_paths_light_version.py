import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import paths


class LightVersionTests(unittest.TestCase):
    def run_with(self, content):
        tmp = tempfile.mkdtemp()
        maj = os.path.join(tmp, "maj_installee.json")
        with open(maj, "w", encoding="utf-8") as f:
            f.write(content)
        with mock.patch.multiple(paths, UPDATABLE=True, MAJ_FILE=maj, BASE_DIR=tmp):
            return paths._light_version(), os.path.exists(maj)

    def test_malformed_files_fall_back_to_the_exe_version(self):
        for content in ("[]", "123", '"1.0.9"', '{"version": 2}', '{"version": [1, 2]}', '{"version": "9.0.0", "min_exe": 5}'):
            with self.subTest(content=content):
                version, kept = self.run_with(content)
                self.assertIsInstance(version, str)
                if content.startswith('{"version": "9'):
                    self.assertEqual(version, paths.APP_VERSION if paths.ver_tuple("5") > paths.ver_tuple(paths.APP_VERSION) else "9.0.0")
                else:
                    self.assertEqual(version, paths.APP_VERSION)
                    self.assertFalse(kept)

    def test_valid_newer_light_update_is_kept(self):
        version, kept = self.run_with(json.dumps({"version": "99.0.0", "min_exe": "0.0.1"}))
        self.assertEqual((version, kept), ("99.0.0", True))

    def test_ver_tuple_accepts_any_value(self):
        self.assertEqual(paths.ver_tuple(2), (2,))
        self.assertEqual(paths.ver_tuple(None), ())
        self.assertEqual(paths.ver_tuple([1, 2]), (1, 2))


if __name__ == "__main__":
    unittest.main()

import os
import runpy
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock


class SourcePathsTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name) / "PKLab déplacé"
        (self.root / "app").mkdir(parents=True)
        self.script = self.root / "app" / "paths.py"
        shutil.copyfile(Path(__file__).resolve().parents[1] / "app" / "paths.py", self.script)
        (self.root / "pklab.html").write_text("isolated interface", encoding="utf-8")

    def load_paths(self, platform="win32", **environment):
        env = dict(os.environ)
        for key in ("PKLAB_RES_DIR", "PKLAB_PORT", "PKLAB_TEST_DATA_DIR"):
            env.pop(key, None)
        env.update(environment)
        with mock.patch.dict(os.environ, env, clear=True):
            with mock.patch.object(sys, "frozen", False, create=True):
                with mock.patch.object(sys, "platform", platform):
                    return runpy.run_path(str(self.script))

    def test_relocated_source_uses_its_own_root_and_interface(self):
        for platform in ("win32", "linux"):
            with self.subTest(platform=platform):
                paths = self.load_paths(platform)
                self.assertEqual(paths["BASE_DIR"], self.root.as_posix())
                self.assertEqual(paths["RES_DIR"], self.root.as_posix())
                self.assertEqual(Path(paths["res"]("pklab.html")).read_text(encoding="utf-8"), "isolated interface")
                self.assertFalse(paths["UPDATABLE"])

    def test_test_data_override_keeps_separate_resources(self):
        data = self.root / "test data"
        paths = self.load_paths(PKLAB_PORT="8732", PKLAB_TEST_DATA_DIR=str(data), PKLAB_RES_DIR=str(self.root))
        self.assertEqual(paths["BASE_DIR"], data.as_posix())
        self.assertTrue(data.is_dir())
        self.assertEqual(Path(paths["res"]("pklab.html")), self.root / "pklab.html")

    def test_resource_override_keeps_bundled_data_location(self):
        local = self.root / "local data"
        paths = self.load_paths(PKLAB_RES_DIR=str(self.root), LOCALAPPDATA=str(local))
        self.assertEqual(Path(paths["BASE_DIR"]), local / "PKLab")
        self.assertEqual(paths["RES_DIR"], self.root.as_posix())
        self.assertFalse(paths["UPDATABLE"])


if __name__ == "__main__":
    unittest.main()

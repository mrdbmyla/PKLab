import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from randomizer_output import available_path


class RandomizerOutputTests(unittest.TestCase):
    def test_existing_default_output_gets_the_first_free_suffix(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "Game (Random 42).nds"
            path.write_bytes(b"old")
            Path(directory, "Game (Random 42) (2).nds").write_bytes(b"older")
            self.assertEqual(available_path(str(path)), str(Path(directory) / "Game (Random 42) (3).nds"))
            self.assertEqual(path.read_bytes(), b"old")

    def test_unused_output_path_is_unchanged(self):
        with tempfile.TemporaryDirectory() as directory:
            path = str(Path(directory) / "Game.nds")
            self.assertEqual(available_path(path), path)


if __name__ == "__main__":
    unittest.main()

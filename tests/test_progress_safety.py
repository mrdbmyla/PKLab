import json
import sqlite3
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import rom_finder
import social_progress


class ProgressSafetyTests(unittest.TestCase):
    def test_only_real_supported_game_ids_are_accepted(self):
        games = (set(rom_finder.NDS_TITLES) | set(rom_finder.GBA_TITLES.values())
                 | set(rom_finder.GBC_TITLES.values()) | set(rom_finder.CTR_TITLES.values()))
        self.assertEqual(games, social_progress.GAMES)
        self.assertTrue(all(social_progress.valid_game(game) for game in games))
        self.assertFalse(social_progress.valid_game("FAKE GAME 123"))
        self.assertFalse(social_progress.valid_game(None))

    def test_install_removes_fake_rows_but_keeps_real_progress(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        db.executescript("CREATE TABLE profiles(id TEXT PRIMARY KEY); CREATE TABLE rooms(id TEXT PRIMARY KEY);")
        social_progress.install(db)
        for game in ("FAKE GAME", "POKEMON B2"):
            db.execute("INSERT INTO progress VALUES(?,?,?,?,?)", ("me", game, "a" * 32, json.dumps({"captures": 3}), 1))
        social_progress.install(db)
        self.assertEqual(db.execute("SELECT game FROM progress").fetchall(), [("POKEMON B2",)])
        social_progress.record(db, "me", "FAKE GAME", {"friends": True, "run": "a" * 32, "snapshot": {}}, 2)
        self.assertEqual(db.execute("SELECT game FROM progress").fetchall(), [("POKEMON B2",)])


if __name__ == "__main__":
    unittest.main()

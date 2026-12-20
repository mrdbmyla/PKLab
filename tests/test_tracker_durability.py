import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
from tracker import Tracker


class TrackerDurabilityTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.tracker = Tracker(directory.name, str)
        self.rom = "test.nds"
        self.path = Path(self.tracker.path(self.rom))
        self.path.parent.mkdir()

    def test_truncated_journal_survives_next_save(self):
        broken = b'{"captures":120,"nuzlocke":true,"routes":{'
        self.path.write_bytes(broken)
        data = self.tracker.load(self.rom)
        self.assertEqual(data["captures"], 0)
        self.tracker._store(self.rom, data)
        self.assertEqual(self.path.with_suffix(".corrompu").read_bytes(), broken)
        self.assertEqual(self.tracker.load(self.rom), data)

    def test_read_failure_does_not_switch_to_empty_journal(self):
        self.tracker._switch("other.nds")
        with patch("builtins.open", side_effect=PermissionError), self.assertRaises(PermissionError):
            self.tracker._switch(self.rom)
        self.assertEqual(self.tracker.rom, "other.nds")

    def test_every_corrupt_journal_gets_its_own_backup(self):
        contents = [b"{trunc", b"[]", b"null", b"{again"]
        with patch("time.time_ns", return_value=1):
            for content in contents:
                self.path.write_bytes(content)
                self.assertEqual(self.tracker.load(self.rom)["captures"], 0)
        backups = sorted(p.read_bytes() for p in self.path.parent.glob("*.corrompu"))
        self.assertEqual(backups, sorted(contents))
        self.assertFalse(self.path.exists())

    def test_locked_journal_is_reported_once_and_never_replaced(self):
        self.path.write_bytes(b'{"captures":120}')
        self.tracker._switch("other.nds")
        with patch("builtins.open", side_effect=PermissionError("locked")):
            with self.assertRaises(PermissionError):
                self.tracker.update(self.rom, [], [], None, None)
            for _ in range(3):
                self.tracker.update(self.rom, [], [], None, None)
        self.assertEqual(self.tracker.rom, "other.nds")
        self.tracker.update(self.rom, [], [], None, None)
        self.assertEqual(self.tracker.rom, self.rom)
        self.assertEqual(self.tracker.data["captures"], 120)
        self.tracker._switch("other.nds")
        with patch("builtins.open", side_effect=PermissionError("locked")), self.assertRaises(PermissionError):
            self.tracker.update(self.rom, [], [], None, None)
        self.assertEqual(self.tracker.load(self.rom)["captures"], 120)

    def test_sync_failure_preserves_previous_journal(self):
        self.path.write_bytes(b'{"captures":120}')
        with patch("os.fsync", side_effect=OSError), self.assertRaises(OSError):
            self.tracker._store(self.rom, {"captures": 121})
        self.assertEqual(self.tracker.load(self.rom)["captures"], 120)

import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import nds_reader as nds


class ScanBudget(unittest.TestCase):
    def setUp(self):
        self.total = 0
        self.data = b""
        self.reader = nds.NdsReader(SimpleNamespace(pm=self), 0, "POKEMON B2")

    def read_bytes(self, address, size):
        self.total += size
        return self.data.ljust(size, b"\0")

    def test_exhausted_slots_skip_ram_copy(self):
        r = self.reader
        r.live_miss = {100: 3, 500: 4}
        r._apply_live_hp5(100, [{"pid": 1}], 500, [{"pid": 2}])
        self.assertEqual(self.total, 0)
        r.live_miss[500] = 2
        with patch.object(r, "_find_bpp5", return_value=None) as find:
            r._apply_live_hp5(100, [{"pid": 1}], 500, [{"pid": 2}])
            self.assertEqual(self.total, 4 * 1024 * 1024)
            self.assertEqual([call.args[1] for call in find.call_args_list], [500])

    def test_dialogue_backoff_and_recovery(self):
        r = self.reader
        with patch("nds_reader.time.monotonic") as clock, patch.object(r, "_dialogue_from_core5", return_value="OK") as text:
            for t, scans in [(10, 1), (10.31, 2), (10.7, 2), (11, 3), (12, 3), (12.3, 4), (14, 4)]:
                clock.return_value = t
                self.assertIsNone(r._battle_dialogue5())
                self.assertEqual(self.total, scans * nds.NDS_RAM_SIZE)
            self.data = nds.BATTLE_VIEW5
            clock.return_value = 15
            self.assertEqual(r._battle_dialogue5(), "OK")
            self.assertEqual(r._battle_dialogue5(), "OK")
            self.assertEqual(self.total, 5 * nds.NDS_RAM_SIZE)
            text.return_value = None
            clock.return_value = 15.31
            self.assertIsNone(r._battle_dialogue5())
            self.assertEqual(self.total, 6 * nds.NDS_RAM_SIZE)

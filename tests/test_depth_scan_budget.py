import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import melon_depth


class DepthScanBudget(unittest.TestCase):
    def test_failed_alignment_scans_once(self):
        depth = melon_depth.MelonDepth()
        with patch.object(melon_depth, "_layers", return_value=[100]) as layers, \
                patch.object(melon_depth, "_align", return_value=None):
            depth._search(None, object)
            layers.assert_called_once()
            self.assertIsNone(depth.origin)

    def test_stale_origins_still_get_one_fresh_scan(self):
        depth = melon_depth.MelonDepth()
        depth.origins = [100]
        with patch.object(melon_depth, "_layers", return_value=[200]) as layers, \
                patch.object(melon_depth, "_align", side_effect=[None, 0]):
            depth._search(None, object)
            layers.assert_called_once()
            self.assertEqual((depth.origin, depth.offset), (200, 0))

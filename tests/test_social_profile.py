import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import social_client


class SocialProfileFileTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "profile.json"
        patcher = mock.patch.dict(os.environ, {"PKLAB_SOCIAL_CONFIG": str(self.path)})
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_truncated_profile_is_set_aside_instead_of_breaking_friends(self):
        for broken in (b"{", b"", b"[1, 2]", b"\xff\xfe"):
            self.path.write_bytes(broken)
            self.assertEqual(social_client.SocialClient().load(), {})
            self.assertFalse(self.path.exists())
            self.assertEqual(self.path.with_suffix(".corrompu").read_bytes(), broken)

    def test_profile_is_synced_before_it_replaces_the_old_one(self):
        with mock.patch("os.fsync") as fsync:
            social_client.SocialClient().save({"token": "t"})
        fsync.assert_called_once()
        self.assertEqual(social_client.SocialClient().load(), {"token": "t"})


if __name__ == "__main__":
    unittest.main()

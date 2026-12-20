import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock
from urllib.error import HTTPError, URLError

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import social_client


class FakeRelay:
    def __init__(self, status=None, body=None, error=None):
        self.status, self.body, self.error, self.actions = status, body, error, []

    def open(self, req, timeout):
        self.actions.append(json.loads(req.data)["action"])
        if self.error:
            raise self.error
        body = json.dumps(self.body).encode()
        if self.status:
            raise HTTPError(req.full_url, self.status, "x", {}, io.BytesIO(body))
        return io.BytesIO(body)


class DeleteAccountTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "profile.json"
        patcher = mock.patch.dict(os.environ, {"PKLAB_SOCIAL_CONFIG": str(self.path),
                                               "PKLAB_SOCIAL_RELAY": "https://example.invalid"})
        patcher.start()
        self.addCleanup(patcher.stop)
        self.client = social_client.SocialClient()
        self.client.save({"relay": "https://example.invalid", "nickname": "x", "token": "T" * 43,
                          "share": False, "registered": True})

    def test_identity_unknown_to_relay_counts_as_already_deleted(self):
        self.client.opener = FakeRelay(401, {"ok": False, "error": "identity"})
        self.assertEqual(self.client.request({"action": "delete_account"}), {"ok": True, "ready": False})
        self.assertFalse(self.path.exists())
        self.client.opener = FakeRelay(body={"ok": True})
        self.assertEqual(self.client.request({"action": "setup", "nickname": "x"}), {"ok": True})

    def test_network_error_keeps_local_profile(self):
        self.client.opener = FakeRelay(error=URLError("down"))
        with self.assertRaises(social_client.SocialError) as caught:
            self.client.request({"action": "delete_account"})
        self.assertEqual(str(caught.exception), "unavailable")
        self.assertTrue(self.path.exists())
        self.assertTrue(self.client.load()["registered"])

    def test_other_relay_refusal_keeps_local_profile(self):
        self.client.opener = FakeRelay(429, {"ok": False, "error": "rate"})
        with self.assertRaises(social_client.SocialError):
            self.client.request({"action": "delete_account"})
        self.assertTrue(self.path.exists())


if __name__ == "__main__":
    unittest.main()

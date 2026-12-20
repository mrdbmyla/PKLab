import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import social_relay
from social_coop import CoopError

SESSION = "a" * 32


class Stream:
    def __init__(self):
        self.offers, self.closed = [], False

    def offer(self, *args):
        self.offers.append(args)

    def disconnect(self):
        self.closed = True


class RelayCoopLockTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.store = social_relay.SocialStore(str(Path(directory.name) / "relay.db"))

    def test_publish_is_not_blocked_while_a_subscriber_waits_for_the_database(self):
        entered, release = threading.Event(), threading.Event()

        def slow_pair(token, session):
            entered.set()
            release.wait(5)
            return "A", "B"

        with mock.patch.object(self.store, "coop_pair", side_effect=slow_pair):
            worker = threading.Thread(target=self.store.subscribe_coop, args=("t", SESSION, Stream()))
            worker.start()
            self.assertTrue(entered.wait(2))
            started = time.monotonic()
            self.store.coop_packets.publish(SESSION, "C", "D", None, [], False)
            elapsed = time.monotonic() - started
            release.set()
            worker.join(5)
        self.assertLess(elapsed, 0.5)

    def test_access_revoked_during_subscription_leaves_no_stream(self):
        stream = Stream()
        answers = iter([("A", "B"), CoopError("coop_session_inactive")])

        def pair(token, session):
            answer = next(answers)
            if isinstance(answer, Exception):
                raise answer
            return answer

        with mock.patch.object(self.store, "coop_pair", side_effect=pair):
            with self.assertRaises(CoopError):
                self.store.subscribe_coop("t", SESSION, stream)
        self.assertNotIn((SESSION, "A"), self.store.coop_packets.streams)

    def test_normal_subscription_is_kept(self):
        stream = Stream()
        with mock.patch.object(self.store, "coop_pair", return_value=("A", "B")):
            self.assertEqual(self.store.subscribe_coop("t", SESSION, stream), ("A", "B"))
        self.assertEqual(self.store.coop_packets.streams[(SESSION, "A")], ("B", stream))


if __name__ == "__main__":
    unittest.main()

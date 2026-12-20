import asyncio
import sqlite3
import sys
import tempfile
import time
import unittest
from contextlib import closing
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import coop_battle_stream
from coop_battle_stream import BattleRelay
from social_relay import SocialStore


class Headers:
    def __init__(self, values):
        self.values = values

    def get_all(self, name):
        return self.values.get(name, [])


class FakeSocket:
    def __init__(self, headers, clock, limit, on_recv=None):
        self.request = SimpleNamespace(headers=Headers(headers))
        self.clock, self.limit, self.on_recv = clock, limit, on_recv
        self.received = 0
        self.closed = None
        self.sent = []

    async def recv(self):
        self.received += 1
        self.clock[0] += 1
        if self.on_recv:
            await self.on_recv(self.received)
        if self.received > self.limit:
            raise OSError("end")
        return '{"chat": 0}'

    async def send(self, data):
        self.sent.append(data)

    async def close(self, code=1000, reason=""):
        self.closed = code, reason


GROUP = {"X-PKLab-Battle-Chat": ["group"]}


def run_handle(headers, limit, role="watch", on_recv=None, blocks=None, admissions_size=1):
    clock = [0.0]
    fake_time = SimpleNamespace(monotonic=lambda: clock[0], time=time.time)
    store = Mock()
    store.coop_pair.return_value = ("V", "P")
    loader = Mock(return_value=set()) if blocks is None else blocks

    async def main():
        admissions = asyncio.Semaphore(admissions_size)
        socket = FakeSocket(headers, clock, limit, on_recv and (lambda n: on_recv(n, admissions)))
        with patch.object(coop_battle_stream, "time", fake_time), \
                patch.object(coop_battle_stream, "blocked_peers", loader):
            await BattleRelay().handle(socket, store, admissions, "t" * 43, "a" * 32, role)
        return socket

    return asyncio.run(main()), store, loader


class BattleStreamLoadTests(unittest.TestCase):
    def test_reverse_block_index_exists_and_serves_blocked_lookups(self):
        with tempfile.TemporaryDirectory() as directory:
            path = str(Path(directory) / "social.db")
            SocialStore(path)
            store = SocialStore(path)
            with closing(store.connect()) as db:
                plan = " ".join(row[-1] for row in db.execute(
                    "EXPLAIN QUERY PLAN SELECT blocker FROM blocks WHERE blocked = ?", ("A",)))
        self.assertIn("blocks_blocked", plan)

    def test_connections_without_group_chat_or_notices_never_read_blocks(self):
        socket, store, loader = run_handle({}, 6)
        self.assertEqual(loader.call_count, 0)
        self.assertGreaterEqual(store.coop_pair.call_count, 2)
        socket, store, loader = run_handle(GROUP, 6)
        self.assertGreaterEqual(loader.call_count, 2)

    def test_full_admissions_at_reauthentication_keep_a_healthy_connection(self):
        async def hold(count, admissions):
            if count == 1:
                await admissions.acquire()
            if count == 6:
                admissions.release()

        socket, store, loader = run_handle(GROUP, 9, on_recv=hold)
        self.assertEqual(socket.received, 10)
        self.assertGreaterEqual(store.coop_pair.call_count, 2)

    def test_reauthentication_starved_too_long_closes_the_connection(self):
        async def hold(count, admissions):
            if count == 1:
                await admissions.acquire()

        socket, store, loader = run_handle(GROUP, 40, on_recv=hold)
        self.assertLess(socket.received, 20)


    def test_storage_error_at_entry_is_logged_and_closes_cleanly(self):
        failing = Mock(side_effect=sqlite3.OperationalError("database is locked"))
        with self.assertLogs("pklab.battle", "WARNING"):
            socket, store, loader = run_handle(GROUP, 6, blocks=failing)
        self.assertEqual(socket.closed[0], 1011)
        self.assertEqual(socket.received, 0)

    def test_storage_error_at_refresh_is_logged_and_sends_no_stale_chat(self):
        failing = Mock(side_effect=[set(), sqlite3.OperationalError("disk I/O error")])
        with self.assertLogs("pklab.battle", "WARNING"):
            socket, store, loader = run_handle(GROUP, 6, blocks=failing)
        self.assertEqual(socket.closed[0], 1011)
        self.assertLess(socket.received, 6)
        self.assertFalse([data for data in socket.sent if "battle_chat" in str(data)])


if __name__ == "__main__":
    unittest.main()

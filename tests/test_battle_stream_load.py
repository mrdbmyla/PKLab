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
from coop_battle_stream import BattleRelay, VideoPeer
from social_relay import SocialStore


class Headers:
    def __init__(self, values):
        self.values = values

    def get_all(self, name):
        return self.values.get(name, [])


class FakeSocket:
    def __init__(self, headers, clock, limit, on_recv=None, messages=()):
        self.request = SimpleNamespace(headers=Headers(headers))
        self.clock, self.limit, self.on_recv = clock, limit, on_recv
        self.messages = list(messages)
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
        await asyncio.sleep(0)
        return self.messages.pop(0) if self.messages else '{"chat": 0}'

    async def send(self, data):
        self.sent.append(data)

    async def close(self, code=1000, reason=""):
        self.closed = code, reason


GROUP = {"X-PKLab-Battle-Chat": ["group"]}


def run_handle(headers, limit, role="watch", on_recv=None, blocks=None, admissions_size=1, relay=None,
               messages=(), store=None):
    clock = [0.0]
    fake_time = SimpleNamespace(monotonic=lambda: clock[0], time=time.time)
    if store is None:
        store = Mock()
        store.coop_pair.return_value = ("V", "P")
    loader = Mock(return_value=set()) if blocks is None else blocks
    relay = relay or BattleRelay()

    async def main():
        admissions = asyncio.Semaphore(admissions_size)
        socket = FakeSocket(headers, clock, limit, on_recv and (lambda n: on_recv(n, admissions)), messages)
        with patch.object(coop_battle_stream, "time", fake_time), \
                patch.object(coop_battle_stream, "blocked_peers", loader):
            await relay.handle(socket, store, admissions, "t" * 43, LINK, role)
        return socket

    return asyncio.run(main()), store, loader


LINK = "a" * 32
ROOM = "c" * 32


class LoopRelay(BattleRelay):
    async def handle(self, *args):
        self.loop = asyncio.get_running_loop()
        return await super().handle(*args)


def relay_with_fighter(notices=False):
    relay = BattleRelay()
    fighter = VideoPeer(Mock())
    fighter.me, fighter.peer, fighter.publisher, fighter.group_chat = "P", "V", True, True
    fighter.accepts_notices, fighter.accepts_lossless = notices, False
    relay.publishers[(LINK, "P")] = fighter
    relay.announce_room("P", fighter, None, ROOM)
    return relay, fighter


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

    def block_race(self, racing_call):
        relay = LoopRelay()
        state = {"calls": 0, "changed": False, "seen": []}
        changed = relay.blocks_changed

        def apply(*args):
            state["changed"] = True
            changed(*args)

        def loader(store, me):
            state["calls"] += 1
            if state["calls"] == racing_call:
                relay.loop.call_soon_threadsafe(apply, "V", "B", True)
                return set()
            return set() if state["calls"] < racing_call else {"B"}

        async def watch(count, admissions):
            stream = relay.viewers.get((LINK, "P"))
            if state["changed"] and stream is not None:
                state["seen"].append(stream.blocked)

        run_handle(GROUP, 8, relay=relay, blocks=loader, on_recv=watch)
        self.assertTrue(state["changed"])
        return state["seen"]

    def test_refresh_read_started_before_a_block_change_never_restores_the_old_list(self):
        seen = self.block_race(2)
        self.assertTrue(seen)
        self.assertTrue(all(blocked == {"B"} for blocked in seen), seen)

    def test_admission_read_started_before_a_block_change_is_read_again(self):
        seen = self.block_race(1)
        self.assertTrue(seen)
        self.assertTrue(all(blocked == {"B"} for blocked in seen), seen)

    def test_queued_notices_from_a_newly_blocked_player_are_dropped(self):
        relay, fighter = relay_with_fighter(notices=True)
        fighter.offer_group_notice({"sender": "B", "body": "x", "nickname": "b"})
        fighter.offer_group_notice({"sender": "A", "body": "y", "nickname": "a"})
        relay.blocks_changed("P", "B", True)
        self.assertEqual([message["body"] for _, message in fighter.notices], ["y"])
        fighter.offer_notice({"id": 3, "body": "dm", "nickname": "v"}, "V")
        fighter.apply_blocks({"A", "B"})
        self.assertEqual([message["body"] for _, message in fighter.notices], ["dm"])

    def test_storage_error_reading_the_chat_author_is_logged_and_refused(self):
        relay, fighter = relay_with_fighter()
        store = Mock()
        store.coop_pair.return_value = ("V", "P")
        store.battle_chat_author.side_effect = sqlite3.OperationalError("database is locked")
        group = '{"group": "salut", "room": "%s", "nonce": "0123456789abcdef"}' % ROOM
        with self.assertLogs("pklab.battle", "WARNING"):
            socket, store, loader = run_handle(GROUP, 4, relay=relay, messages=[group], store=store)
        self.assertIn('{"battle_ack": "0123456789abcdef", "result": "battle_group_unavailable"}', socket.sent)
        self.assertEqual(socket.received, 5)
        self.assertFalse(fighter.chat_room.messages)

    def test_storage_error_reading_a_battle_notice_is_logged_and_skipped(self):
        relay, fighter = relay_with_fighter(notices=True)
        store = Mock()
        store.coop_pair.return_value = ("V", "P")
        store.battle_notice.side_effect = sqlite3.OperationalError("disk I/O error")
        with self.assertLogs("pklab.battle", "WARNING"):
            socket, store, loader = run_handle(GROUP, 4, relay=relay, messages=['{"chat": 7}'], store=store)
        self.assertEqual(socket.received, 5)
        self.assertFalse(fighter.notices)


if __name__ == "__main__":
    unittest.main()

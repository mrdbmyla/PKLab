import argparse
import importlib
import json
import os
import secrets
import sqlite3
import sys
import tempfile
import threading
import time
import unittest
import uuid
from collections import Counter
from contextlib import closing
from pathlib import Path

from relay_banc import APP, ESSAI, PKMN, Relay

sys.path[:0] = [str(APP), str(PKMN / "tests")]
import rom_finder
import coop_soul_link
import coop_trade_store
import social_coop
import social_progress
import social_relay

PythonStore = social_relay.SocialStore
SocialError, CoopError = social_relay.SocialError, social_coop.CoopError
CUTTING = {"block", "delete_account", "remove_friend", "coop_close", "coop_kick"}
KIND = "rust"
RELAYS = {}

INTERNAL = "fonction interne : test Rust équivalent"
CLIENT = "côté client, hors du serveur"
SKIPPED = {
    "test_battle_chat_blocks.BattleChatBlockTests": (INTERNAL + " (battle::tests, store::tests)", {
        "test_blocked_peers_are_loaded_in_both_directions"}),
    "test_battle_stream_load.BattleStreamLoadTests": (INTERNAL + " (battle::tests)", {
        "test_reverse_block_index_exists_and_serves_blocked_lookups"}),
    "test_relay_coop_lock.RelayCoopLockTests": (INTERNAL + " (store::tests)", set()),
    "test_relay_body.RelayBodyTests": (INTERNAL + " (http::tests)", set()),
    "test_social_safety.SocialSafetyTests.test_https_transport_pair_lookup_is_cached_for_one_second_and_disconnect_invalidates_it":
        (INTERNAL + " (transport::tests)", set()),
    "test_progress_safety.ProgressSafetyTests.test_install_removes_fake_rows_but_keeps_real_progress":
        (INTERNAL + " (progress::tests)", set()),
    "test_crash_reports.CrashClientTests": (CLIENT, set()),
    "test_live_safety": (CLIENT, set()),
    "test_social_delete_account": (CLIENT, set()),
    "test_trade_durability": (CLIENT, set()),
    "test_trade_mon_size": (CLIENT, set()),
    "test_soul_fix.TrackerFixTests": (CLIENT, set()),
    "test_soul_fix.ClientFixTests": (CLIENT, set()),
    "test_soul_team.TrackerTeamTests": (CLIENT, set()),
    "test_soul_team.ClientTeamTests": (CLIENT, set()),
}
MODULES = [
    "test_battle_chat_blocks", "test_battle_stream_load", "test_coop_kick", "test_coop_pair_keys",
    "test_crash_reports", "test_live_safety", "test_progress_safety", "test_relay_body",
    "test_relay_coop_lock", "test_social_blocks", "test_social_delete_account", "test_social_safety",
    "test_soul_fix", "test_soul_team", "test_trade_durability", "test_trade_mon_size",
]


class Watcher:
    def __init__(self, store, token, link, me, peer, stream):
        from websockets.sync.client import connect
        self.key, self.peer, self.stream = (link, me), peer, stream
        self.socket = connect(f"ws://127.0.0.1:{store.relay.stream_port}/v1/coop-stream", proxy=None,
                              additional_headers={"Authorization": f"Bearer {token}", "X-PKLab-Coop": link})
        if json.loads(self.socket.recv(5)) != {"ready": True}:
            raise AssertionError("flux refusé")
        self.closed = threading.Event()
        store.streams.append(self)
        threading.Thread(target=self.follow, daemon=True).start()

    def follow(self):
        try:
            while True:
                self.socket.recv()
        except Exception:
            self.stream.disconnect()
            self.closed.set()


class Quiet:
    def disconnect(self):
        pass


class Packets:
    def __init__(self, store):
        self.store = store

    @property
    def streams(self):
        return {w.key: (w.peer, w.stream) for w in self.store.streams if not w.closed.is_set()}

    def disconnect(self, **_):
        pass


class NetworkStore:
    _credential = staticmethod(PythonStore._credential)
    connect = PythonStore.connect
    purged = None

    def __init__(self, path):
        self.path = path
        self.streams = []
        self.coop_packets = Packets(self)
        known = RELAYS.get(path)
        if known:
            self.relay, self.tokens = known
            self.relay.restart()
        else:
            self.relay = Relay(KIND, path, ESSAI / f"horloge_{uuid.uuid4().hex}.txt")
            self.tokens = {}
            RELAYS[path] = self.relay, self.tokens

    def send(self, token, action, data, address=None, moment=None):
        self.relay.clock.write_text(repr(float(time.time() if moment is None else moment)), "ascii")
        status, answer = self.relay.call(token, action, data, address or secrets.token_hex(8))
        if status == 503:
            raise sqlite3.OperationalError("unavailable")
        if status is None:
            raise AssertionError("connexion coupée")
        if answer.pop("ok"):
            assert status == 200
            return answer
        assert status == (401 if answer["error"] == "identity" else 400), (status, answer)
        raise SocialError(answer["error"])

    def request(self, token, action, data, address=None):
        kicked = self.open_links(data) if action == "coop_kick" else []
        answer = self.send(token, action, data, address)
        if action == "register":
            self.tokens[self._credential(token)] = token
        if action in CUTTING:
            limit = time.monotonic() + 1
            while time.monotonic() < limit and any(not w.closed.is_set() for w in self.streams):
                time.sleep(0.01)
        for watcher in kicked:
            if watcher.closed.is_set():
                self.coop_packets.disconnect(session=watcher.key[0])
        return answer

    def open_links(self, data):
        with closing(self.connect()) as db:
            links = db.execute("SELECT * FROM coop_links WHERE session = ?", (data["session"],)).fetchall()
            tokens = {row["id"]: self.token(db, row["id"]) for row in db.execute("SELECT id FROM profiles")}
        return [Watcher(self, tokens[me], link["id"], me, peer, Quiet())
                for link in links
                for me, peer in ((link["left_player"], link["right_player"]), (link["right_player"], link["left_player"]))]

    def token(self, db, player):
        return self.tokens.get(db.execute("SELECT credential FROM profiles WHERE id = ?", (player,)).fetchone()[0])

    def coop_pair(self, token, session):
        try:
            self.send(token, "battle_chat", {"session": session})
        except SocialError as error:
            if str(error) == "identity":
                raise
            raise CoopError(str(error)) from error
        with closing(self.connect()) as db:
            me = db.execute("SELECT id FROM profiles WHERE credential = ?", (self._credential(token),)).fetchone()[0]
            left, right = db.execute("SELECT left_player, right_player FROM coop_links WHERE id = ?", (session,)).fetchone()
        return me, right if me == left else left

    def subscribe_coop(self, token, session, stream):
        me, peer = self.coop_pair(token, session)
        Watcher(self, token, session, me, peer, stream)
        return me, peer

    def purge(self, db, now):
        db.commit()
        if self.purged is not None:
            self.purged = None
            self.relay.restart()
        token = "purge".ljust(43, "-")
        self.send(token, "register", {"nickname": "purge"})
        self.send(token, "sync", {}, moment=now)


def store_of(db):
    path = db.execute("PRAGMA database_list").fetchone()[2]
    relay, tokens = next(known for name, known in RELAYS.items() if os.path.samefile(name, path))
    store = NetworkStore.__new__(NetworkStore)
    store.path, store.relay, store.tokens, store.streams = path, relay, tokens, []
    store.coop_packets = Packets(store)
    return store


def as_player(db, player, action, data, error):
    db.commit()
    store = store_of(db)
    try:
        return store.request(store.token(db, player), action, data)
    except SocialError as refused:
        raise error(str(refused)) from refused


def trade_request(db, session, me, peer, action, data, error, *, can_trade):
    assert can_trade
    return as_player(db, me, action, {**data, "session": session, "peer": peer}, error)


class SoulRun:
    runs = {}

    def __init__(self, names):
        self.directory = tempfile.TemporaryDirectory(dir=ESSAI, ignore_cleanup_errors=True)
        self.store = NetworkStore(str(Path(self.directory.name) / "soul.db"))
        tokens = [secrets.token_urlsafe(32) for _ in names]
        for token in tokens:
            self.store.request(token, "register", {"nickname": "soul"})
        found = sorted((self.store.request(token, "sync", {})["me"], token) for token in tokens)
        self.names = {name: found[i][0] for i, name in enumerate(names)}
        self.tokens = {name: found[i][1] for i, name in enumerate(names)}
        host, *guests = names
        with closing(self.store.connect()) as db, db:
            for guest in guests:
                db.execute("INSERT INTO friends VALUES (?, ?, 1)", (self.names[host], self.names[guest]))
        game = {"game": "POKEMON B2", "rom": "c" * 64}
        self.session = self.store.request(self.tokens[host], "coop_create", {
            **game, "peer": self.names[guests[0]], "nonce": secrets.token_hex(16)})["session"]["id"]
        for guest in guests:
            if guest != guests[0]:
                self.store.request(self.tokens[host], "coop_invite", {"session": self.session, "peer": self.names[guest]})
            self.store.request(self.tokens[guest], "coop_join", {**game, "session": self.session})

    @classmethod
    def of(cls, db, players):
        if id(db) not in cls.runs:
            cls.runs[id(db)] = cls(players)
        return cls.runs[id(db)]

    def request(self, player, action, data, error):
        try:
            answer = self.store.request(self.tokens[player], action, {**data, "session": self.session})
        except SocialError as refused:
            raise error(str(refused)) from refused
        text = json.dumps(answer)
        for name, identifier in self.names.items():
            text = text.replace(f'"{identifier}"', json.dumps(name))
        return json.loads(text)


def soul_request(db, session, me, players, action, data, error):
    return SoulRun.of(db, players).request(me, action, data, error)


def soul_state(db, session, players):
    return SoulRun.of(db, players).request(players[0], "coop_soul_state", {}, AssertionError)["soul"]


class ForwardingHandler:
    @staticmethod
    def do_POST(handler):
        relay = handler.server.store.relay
        status, _, _ = relay.post(handler.rfile.read(), dict(handler.headers.items()))
        handler.send_response(status)


def probe_games():
    directory = tempfile.TemporaryDirectory(dir=ESSAI, ignore_cleanup_errors=True)
    store = NetworkStore(str(Path(directory.name) / "jeux.db"))
    tokens = ["a" * 43, "b" * 43]
    for token in tokens:
        store.request(token, "register", {"nickname": "jeux"})
    first, second = (store.request(token, "sync", {})["me"] for token in tokens)
    with closing(store.connect()) as db, db:
        db.execute("INSERT INTO friends VALUES (?, ?, 1)", (first, second))

    def valid(game):
        try:
            made = store.request(tokens[0], "coop_create", {
                "peer": second, "nonce": secrets.token_hex(16), "rom": "c" * 64, "game": game})
        except SocialError as error:
            assert str(error) == "coop_rom_required", error
            return False
        store.request(tokens[0], "coop_close", {"session": made["session"]["id"]})
        return True

    candidates = set(social_progress.GAMES) | {"FAKE GAME 123", "POKEMON", "pokemon b2", "POKEMON B2 ", "YELLOW", "BLUE", "RED"}
    for name in ("NDS_TITLES", "GBA_TITLES", "GBC_TITLES", "CTR_TITLES"):
        titles = getattr(rom_finder, name)
        candidates |= set(titles) | set(titles.values() if isinstance(titles, dict) else ())
    social_progress.GAMES = frozenset(game for game in candidates if isinstance(game, str) and valid(game))
    social_progress.valid_game = valid
    return directory


def install():
    social_relay.SocialStore = NetworkStore
    social_relay.RelayHandler = ForwardingHandler
    social_coop._create = lambda db, me, data: as_player(db, me, "coop_create", data, CoopError)["session"]
    social_coop.request = lambda db, me, action, data: as_player(db, me, action, data, CoopError)
    coop_trade_store.request = trade_request
    coop_soul_link.install = lambda db: None
    coop_soul_link.request = soul_request
    coop_soul_link.state = soul_state


def reason_for(name):
    for prefix, (reason, kept) in SKIPPED.items():
        if (name == prefix or name.startswith(prefix + ".")) and name.rsplit(".", 1)[1] not in kept:
            return reason
    return None


def flatten(suite):
    for item in suite:
        yield from flatten(item) if isinstance(item, unittest.TestSuite) else (item,)


class Result(unittest.TextTestResult):
    kept = None

    def stopTest(self, test):
        for relay, _ in RELAYS.values():
            if relay is not self.kept:
                relay.stop()
                relay.clock.unlink(missing_ok=True)
        for path in [path for path, known in RELAYS.items() if known[0] is not self.kept]:
            del RELAYS[path]
        SoulRun.runs.clear()
        super().stopTest(test)


def main():
    global KIND
    parser = argparse.ArgumentParser()
    parser.add_argument("--serveur", choices=("rust", "python"), default="rust")
    parser.add_argument("modules", nargs="*", default=MODULES)
    options = parser.parse_args()
    KIND = options.serveur
    install()
    games = probe_games()
    Result.kept = next(iter(RELAYS.values()))[0]
    chosen, skipped = unittest.TestSuite(), []
    for name in options.modules or MODULES:
        module = importlib.import_module(name)
        assert Path(module.__file__).parent == PKMN / "tests", module.__file__
        for test in flatten(unittest.defaultTestLoader.loadTestsFromModule(module)):
            reason = reason_for(test.id())
            if reason:
                skipped.append((test.id(), reason))
            else:
                chosen.addTest(test)
    result = unittest.TextTestRunner(resultclass=Result, verbosity=2, stream=sys.stdout).run(chosen)
    Result.kept.stop()
    Result.kept.clock.unlink(missing_ok=True)
    games.cleanup()
    print(f"\nserveur {KIND} : {result.testsRun} joués, {len(result.failures)} échecs, {len(result.errors)} erreurs, "
          f"{len(skipped)} non joués")
    for (name, reason), count in Counter((name.rsplit(".", 1)[0], reason) for name, reason in skipped).items():
        print(f"  non joués : {name} ({count}) : {reason}")
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    sys.exit(main())

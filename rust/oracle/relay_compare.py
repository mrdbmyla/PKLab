import argparse
import base64
import json
import random
import re
import shutil
import socket
import sqlite3
import sys
import tempfile
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path

from relay_banc import APP, ESSAI, Relay

sys.path.insert(0, str(APP))
import crash_report
from social_relay import SocialStore

TOKEN = re.compile(r'(?<![0-9A-Za-z])(?:[0-9a-f]{32}|[0-9A-F]{16})(?![0-9A-Za-z])|(?<=")[0-9]{6}(?=\\?")')
IGNORED = {"server", "date"}
PLAYERS = 7
GAMES = ["POKEMON B2", "POKEMON W2", "CRYSTAL", "EMERALD", "POKEMON X"]
ROM = "c" * 64
JPEG = b"\xff\xd8\xff\xc0\x00\x0b\x08\x00\x90\x01\x00\x01\x01\x11\x00\xff\xd9"
HOSTILE = [None, True, False, 0, 1, -1, 2**31, 2**53, 2**63, 2**64, 10**40, 1.0, 1.5, -0.0, float("nan"), float("inf"), "",
           " ", "a", "A" * 16, "0" * 16, "f" * 32, "x" * 41, "é" * 24, "é" * 25, "\ud800", "a\ud83d", "😀" * 12, "\x00", "a\x7f",
           "\u2028ligne\u2028", "\xa0x\xa0", "١٢٣٤٥٦", "1234-5678", "0123-4567-89AB-CDEF", "123 456", "12.34.56", [], {}, [None], [[]],
           {"a": 1}, ["a" * 32], "' OR 1=1 --", "%s", "POKEMON B2", "captures", "local", {"id": 25, "level": 5, "shiny": True}]


class Gap(Exception):
    pass


class Mirror:
    def __init__(self):
        self.forward, self.back = {}, {}

    def same(self, left, right, where):
        a, b = TOKEN.findall(left), TOKEN.findall(right)
        if TOKEN.sub("#", left) != TOKEN.sub("#", right) or len(a) != len(b):
            raise Gap(f"{where}\n  python : {left[:1500]}\n  rust   : {right[:1500]}")
        for x, y in zip(a, b):
            if self.forward.setdefault(x, y) != y or self.back.setdefault(y, x) != x:
                raise Gap(f"{where} : identifiant {x} contre {y}, attendu {self.forward.get(x)}\n  {left[:800]}\n  {right[:800]}")

    def carry(self, text):
        return TOKEN.sub(lambda found: self.forward.get(found[0], found[0]), text)


def headers_of(pairs):
    return [(name, value) for name, value in pairs if name.lower() not in IGNORED]


class Duel:
    def __init__(self, directory, stream=False):
        self.directory = Path(directory)
        self.moment = 1_798_000_000.25
        self.clock = self.directory / "horloge.txt"
        self.paths = [self.directory / "python.db", self.directory / "rust.db"]
        self.mirror = Mirror()
        self.counts = Counter()
        self.seed()
        self.advance(0)
        self.relays = [Relay(kind, path, self.clock, stream) for kind, path in zip(("python", "rust"), self.paths)]

    def seed(self):
        store = SocialStore(str(self.paths[0]))
        self.tokens = [chr(97 + i) * 43 for i in range(PLAYERS)]
        self.ids = [f"{(i * 37 + 11) % 251:02X}" * 8 for i in range(PLAYERS)]
        with closing(store.connect()) as db, db:
            for i, (token, player) in enumerate(zip(self.tokens, self.ids)):
                db.execute("INSERT INTO profiles(id, credential, nickname) VALUES (?, ?, ?)",
                           (player, store._credential(token), f"joueur {i}"))
            for i in range(PLAYERS):
                for j in range(i):
                    if (i + j) % 3:
                        db.execute("INSERT INTO friends VALUES (?, ?, 1)", (self.ids[i], self.ids[j]))
        with closing(store.connect()) as db:
            db.execute("PRAGMA wal_checkpoint(TRUNCATE)")
        shutil.copy(*self.paths)

    def advance(self, seconds):
        self.moment += seconds
        self.clock.write_text(repr(self.moment), "ascii")

    def post(self, body, headers, where):
        answers = [self.relays[0].post(body, headers), self.relays[1].post(self.mirror.carry(body.decode("latin-1")).encode("latin-1"), headers)]
        self.compare(answers, where)
        return answers[0][0], answers[0][1]

    def compare(self, answers, where):
        (status, body, heads), (other, twin, others) = answers
        if status != other or headers_of(heads) != headers_of(others):
            raise Gap(f"{where}\n  python : {status} {headers_of(heads)} {body[:600]}\n  rust   : {other} {headers_of(others)} {twin[:600]}")
        self.mirror.same(body.decode("latin-1"), twin.decode("latin-1"), where)

    def call(self, token, action, data, address=None):
        body = json.dumps({**data, "action": action}).encode()
        headers = {"Content-Type": "application/json", "Authorization": f"Bearer {token}"}
        if address:
            headers["X-Forwarded-For"] = address
        status, answer = self.post(body, headers, f"{action} {body[:700]!r}")
        out = json.loads(answer) if answer else {"error": "coupure"}
        self.counts[action if isinstance(action, str) and action in ACTIONS else "autre", status, out.get("error", "ok")] += 1
        return out

    def bases(self):
        dumps = []
        for path in self.paths:
            with closing(sqlite3.connect(path)) as db:
                assert db.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
                assert not db.execute("PRAGMA foreign_key_check").fetchall()
                schema = db.execute("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY rowid").fetchall()
                pragmas = [db.execute(f"PRAGMA {name}").fetchone() for name in ("journal_mode", "user_version", "encoding", "page_size", "auto_vacuum")]
                tables = {name: db.execute(f"SELECT rowid, * FROM {name} ORDER BY rowid").fetchall()
                          for kind, name, *_ in schema if kind == "table"}
            dumps.append((schema, pragmas, tables))
        (schema, pragmas, tables), (schema2, pragmas2, tables2) = dumps
        if schema != schema2 or pragmas != pragmas2:
            raise Gap(f"schéma différent {pragmas} {pragmas2}")
        for name, rows in tables.items():
            if len(rows) != len(tables2[name]):
                raise Gap(f"table {name} : {len(rows)} lignes contre {len(tables2[name])}")
            for row, twin in zip(rows, tables2[name]):
                self.mirror.same(json.dumps(row), json.dumps(twin), f"table {name}")
        return {name: len(rows) for name, rows in tables.items() if rows}

    def close(self):
        for relay in self.relays:
            relay.stop()


ACTIONS = {
    "sync": 14, "watch": 2, "block": 0.5, "unblock": 3, "report": 3, "add_friend": 5, "accept_friend": 5, "remove_friend": 0.4,
    "create_room": 2, "join_room": 4, "leave_room": 0.5, "rotate_invite": 1, "send": 6, "share_shiny": 3, "send_dm": 6,
    "battle_chat": 5, "coop_name_color": 1, "set_avatar": 2, "create_challenge": 3, "join_challenge": 4, "close_challenge": 1,
    "crash_report": 4, "coop_create": 4, "coop_list": 2, "coop_join": 6, "coop_state": 4, "coop_checkpoint": 3, "coop_saved": 4,
    "coop_close": 0.5, "coop_move": 6, "coop_live_win": 5, "coop_invite": 4, "coop_kick": 0.5, "coop_trade_begin": 4,
    "coop_trade_state": 3, "coop_trade_offer": 6, "coop_trade_prepare": 5, "coop_trade_cancel": 1, "coop_trade_done": 4,
    "coop_soul_state": 2, "coop_soul_join": 5, "coop_soul_leave": 1, "coop_soul_sync": 6, "coop_soul_plan": 1, "coop_soul_fix": 5,
    "coop_soul_rules": 2, "coop_transport": 8, "coop_spectate": 10, "register": 1,
}


class Storm:
    def __init__(self, duel, seed):
        self.duel, self.dice = duel, random.Random(seed)
        self.pool = {name: [] for name in ("session", "link", "room", "invite", "trade", "challenge", "short")}
        self.revisions, self.count = {}, 0
        self.views, self.rooms, self.trades = {}, {}, {}
        self.sequence = 0

    def pick(self, name):
        found = self.pool[name]
        return self.dice.choice(found[-6:]) if found else "f" * 32

    def keep(self, name, value):
        if isinstance(value, str) and value not in self.pool[name]:
            self.pool[name].append(value)

    def learn(self, out, me, data):
        session = out.get("session")
        for view in [session] if isinstance(session, dict) else out.get("sessions", []):
            self.keep("session", view["id"])
            self.revisions[view["id"]] = view["revision"]
            self.views[view["id"]] = view
            for link in view["links"]:
                self.keep("link", link["id"])
        for room in out.get("rooms", []):
            self.keep("room", room["id"])
            self.keep("invite", room["invite"])
            self.rooms.setdefault(room["id"], set()).add(me)
        self.keep("room", out.get("room"))
        self.keep("link", out.get("link"))
        self.keep("short", out.get("short"))
        if isinstance(out.get("trade"), dict):
            self.keep("trade", out["trade"]["id"])
            self.revisions[out["trade"]["id"]] = out["trade"]["revision"]
            self.trades[data["session"], frozenset((self.duel.ids[me], data["peer"]))] = out["trade"]["id"]
        if isinstance(out.get("challenge"), dict):
            self.keep("challenge", out["challenge"]["id"])
            self.rooms.setdefault("défi", {})[data["room"]] = out["challenge"]

    def data(self, action, me):
        dice, pick = self.dice, self.pick
        self.count += 1
        other = dice.choice(self.duel.ids)
        nonce = f"n{self.count}" if dice.random() < 0.9 else "n1"
        run = "ab"[dice.random() < 0.2] * 32
        body = dice.choice(["salut", "é" * 500, "x" * 501, " a ", "😀", "\\ \" </b>"])
        species = {"id": dice.randint(0, 1026), "level": dice.randint(1, 101), "shiny": dice.random() < 0.8}
        revision = dice.choice([0, 0, 0, 1, -1])
        if action == "sync":
            data = {"game": dice.choice([*GAMES, "", None, "AUTRE"]), "team": [species] * dice.randint(0, 7), "inbox": dice.random() < 0.5,
                    "compare": dice.random() < 0.5, "rankGame": dice.choice(GAMES), "rankMetric": dice.choice(["captures", "shinies", "trainers", "x"])}
            if dice.random() < 0.7:
                snapshot = {key: dice.randint(0, 200) for key in ("captures", "shinies", "trainers", "areas", "play", "badges")}
                snapshot["nuzlocke"] = dice.choice([None, {"alive": 3, "dead": 1.0, "miss": True}])
                data["progress"] = {"friends": dice.random() < 0.8, "community": dice.random() < 0.7, "run": run, "snapshot": snapshot}
            data[dice.choice(["peer", "room"])] = dice.choice([other, pick("room")])
            return data
        if action in ("watch", "send_dm"):
            return {"peer": other, "body": body, "nonce": nonce}
        if action in ("block", "unblock", "accept_friend", "remove_friend", "add_friend"):
            return {"code": dice.choice([other, other, f"{other[:4]}-{other[4:]}", other.lower(), pick("short")])}
        if action == "report":
            return {"code": other, "reason": dice.choice(["spam", "other", "harassment", "x"]), "room": dice.choice([None, pick("room")])}
        if action in ("create_room", "register"):
            return {"name": f"Salon {self.count}", "nickname": f"n {self.count}"}
        if action == "join_room":
            return {"code": pick("invite")}
        if action in ("leave_room", "rotate_invite", "send", "share_shiny"):
            return {"room": pick("room"), "body": body, "nonce": nonce, "pokemon": species}
        if action in ("create_challenge", "join_challenge", "close_challenge"):
            return {"room": pick("room"), "challenge": pick("challenge"), "game": dice.choice(GAMES[:2]),
                    "metric": dice.choice(["captures", "shinies"]), "goal": dice.randint(0, 101)}
        if action == "coop_name_color":
            return {"color": dice.choice(["#aBcDeF", "#12345", "#12345g", "123456#"])}
        if action == "set_avatar":
            return {"species": dice.choice([None, 1, 4, 6, 7, 25, 133, 150, 151, 9999, 25.0, True])}
        if action == "crash_report":
            stack = dice.choice(["un\ndeux\ntrois", "a\r\nb", "x" * 4000, "File \"C:\\Users\\Zed\\x.py\", line 3", "ligne\u2028 1\x85 2\x0b"])
            report = crash_report.prepare("js", f"erreur {dice.randint(1, 5)} {dice.choice('abc')}", stack, "1.2.3", "windows", "C:/x", "Zed", "D:/y")
            if dice.random() < 0.3:
                report["message"] = dice.choice(["a@b.fr", "1.2.3.4", "::1:2", "Bearer x", "a/b", "K" * 43, "٣ x", "ok", "ſ:ſ:ſ"])
                report["signature"] = crash_report.signature(report["kind"], report["message"], report["stack"])
            return report
        if action == "coop_create":
            return {"peer": other, "nonce": f"{dice.randint(0, 400):032x}", "rom": ROM, "game": dice.choice(GAMES[:2] * 3 + GAMES)}
        if action == "coop_spectate":
            self.sequence += dice.random() < 0.7
            return {"session": dice.choice([pick("link")] * 5 + [pick("session")]), "op": dice.choice(["offer", "frame", "frame", "stop", "watch", "watch", "watch", "x"]),
                    "ticket": dice.choice("123") * 32, "seq": self.sequence,
                    "frame": base64.b64encode(JPEG if dice.random() < 0.8 else JPEG[:-1]).decode()}
        if action == "coop_transport":
            return {"session": pick("link"), "packet": dice.choice([None, f"{self.count:0106x}", "A" * 106]), "direct": dice.random() < 0.5,
                    "candidates": dice.choice([[], [["192.168.1.2", 5000]], [["1.2.3.4", 1024], ["10.0.0.1", 65535]], [["127.0.0.1", 80]],
                                               [["240.0.0.1", 2000]], [["255.255.255.255", 2000]], [["01.2.3.4", 2000]], [["1.2.3.4", True]]])}
        if action == "battle_chat":
            data = {"session": dice.choice([pick("link"), pick("link"), pick("session")]), "nonce": nonce}
            return {**data, "body": body} if dice.random() < 0.6 else data
        session = pick("session")
        data = {"session": session, "peer": other, "game": dice.choice(GAMES[:3]), "rom": ROM}
        if "trade" in action:
            trade = pick("trade")
            size = dice.choice([73, 80, 136, 232, 81])
            return {**data, "trade": trade, "revision": self.revisions.get(trade, 0) + revision, "offer": dice.choice([
                {"kind": "money", "count": dice.choice([1, 100, 9999999, 10000000])}, {"kind": "item", "item": 4, "count": 99, "x": 1},
                {"kind": "pokemon", "raw": base64.b64encode(bytes(size)).decode()}, {"kind": "pokemon", "raw": "a\nb="}, {"kind": "x"}])}
        if "soul" in action:
            entry = {"area": dice.choice(["starter", "t1", "t6", "t7", "z1", "z999", "m1234", "z0123"]), "label": dice.choice(["Route 1", "é", ""]),
                     "species": dice.randint(1, 811), "status": dice.choice(["alive", "alive", "dead", "miss", "x"])}
            return {**data, **entry, "encounters": [entry] * dice.randint(0, 2), "clear": dice.random() < 0.1, "bury": dice.random() < 0.15,
                    "rules": dice.choice([{"types": True}, {"dupes": False, "legend": True}, {"x": True}, {"types": 1}])}
        current = self.revisions.get(session, 0)
        limits = {"zone": 614, "x": 1 << 29, "height": 5, "z": 77, "facing": 3}
        return {**data, "revision": max(0, current + dice.choice([0, 1])), "sequence": self.count,
                "event": dice.choice(["aspertia.gym.pedro", "aspertia.gym.serena", "aspertia.gym.cheren", "histoire", "live.x", "Z"]),
                "pose": dice.choice([None, limits, {**limits, "facing": 4}])}

    def aim(self, action, me, data):
        dice, ids = self.dice, self.duel.ids
        rooms = [room for room in self.rooms if room != "défi" and self.rooms[room]][-3:]
        if data.get("room") and rooms and action != "report":
            room = dice.choice(rooms)
            me, data["room"] = dice.choice(sorted(self.rooms[room])), room
            known = self.rooms.get("défi", {}).get(room)
            if known and "challenge" in data:
                data["challenge"] = known["id"]
        if action == "sync" and rooms and dice.random() < 0.5:
            room = dice.choice(rooms)
            me = dice.choice(sorted(self.rooms[room]))
            data.pop("peer", None)
            known = self.rooms.get("défi", {}).get(room)
            data.update(room=room, game=known["game"] if known else GAMES[0])
        views = [view for view in self.views.values() if not view["closed"] and len(view["members"]) > 1][-4:]
        if not views or "session" not in data:
            return me, data
        view = dice.choice(views)
        joined = [player for player, member in view["members"].items() if member["joined"]]
        waiting = [player for player in view["members"] if player not in joined]
        player = dice.choice(waiting if action == "coop_join" and waiting else joined)
        if action in ("coop_kick", "coop_invite", "coop_soul_plan"):
            player = view["host"]
        linked = action in ("coop_transport", "coop_spectate", "battle_chat")
        others = [other for other in joined if other != player]
        if linked:
            if not view["links"]:
                return me, data
            data["session"] = dice.choice(view["links"])["id"]
        else:
            data.update(session=view["id"], game=view["game"], rom=view["rom"])
            if action != "coop_invite" and others:
                data["peer"] = dice.choice(others)
            if "revision" in data:
                data["revision"] = view["revision"] + (action == "coop_checkpoint")
        if "trade" in action:
            trade = self.trades.get((view["id"], frozenset((player, data["peer"]))))
            data.update(trade=trade, revision=self.revisions.get(trade, 0))
        return ids.index(player), data

    def spoil(self, data):
        if self.dice.random() < 0.12 and data:
            key = self.dice.choice(list(data))
            if self.dice.random() < 0.2:
                del data[key]
            else:
                data[key] = self.dice.choice(HOSTILE)
        return data

    def step(self):
        dice, duel = self.dice, self.duel
        roll = dice.random()
        duel.advance(dice.choice([0, 0.25, 1, 2, 3]) if roll < 0.93 else dice.choice([13, 21, 61]) if roll < 0.99
                     else dice.choice([3601, 86401, 31 * 86400]))
        me = dice.randrange(PLAYERS)
        action = dice.choices(list(ACTIONS), ACTIONS.values())[0]
        token = duel.tokens[me]
        if action == "register":
            token = f"{self.count:043d}"
        data = self.data(action, me)
        if action != "register" and dice.random() < 0.85:
            me, data = self.aim(action, me, data)
            token = duel.tokens[me]
        data = self.spoil(data)
        if dice.random() < 0.01:
            action = dice.choice([None, 1, [], {}, "inconnu", "coop_x", "sync ", True])
        elif dice.random() < 0.01:
            token = dice.choice(["", "x", "é" * 43, "a" * 42 + "é", "z" * 43])
            token = token.encode("utf-8").decode("latin-1")
        address = f"10.0.0.{dice.randint(1, 3)}" if action == "register" else None
        self.learn(duel.call(token, action, data, address), me, data)


def trade_to_the_end(duel):
    host, guest = duel.tokens[0], duel.tokens[1]
    game = {"game": GAMES[0], "rom": ROM}
    for token, other in ((host, 1), (guest, 0)):
        duel.call(token, "unblock", {"code": duel.ids[other]})
    for token, other in ((host, 1), (guest, 0)):
        duel.call(token, "add_friend", {"code": duel.ids[other]})
    made = duel.call(host, "coop_create", {"peer": duel.ids[1], "nonce": "e" * 32, **game})
    if "session" not in made:
        return
    session = made["session"]["id"]
    duel.call(guest, "coop_join", {"session": session, **game})
    trade = {}

    def play(who, action, **data):
        nonlocal trade
        answer = duel.call(duel.tokens[who], action, {"session": session, "peer": duel.ids[1 - who], "trade": trade.get("id"),
                                                      "revision": trade.get("revision"), **data})
        trade = answer.get("trade") or trade

    play(0, "coop_trade_begin")
    play(0, "coop_trade_offer", offer={"kind": "money", "count": 5})
    play(1, "coop_trade_offer", offer={"kind": "item", "item": 4, "count": 2})
    for action in ("coop_trade_prepare", "coop_trade_done"):
        for who in (0, 0, 1, 1):
            play(who, action)
    play(0, "coop_trade_begin")


def run_limits(duel):
    me, ids = duel.tokens[3], duel.ids
    seen = Counter()

    def many(count, action, data, token=me, address=None):
        for index in range(count):
            made = data(index) if callable(data) else data
            seen[duel.call(token(index) if callable(token) else token, action, made, address).get("error", "ok")] += 1

    many(7, "register", {"nickname": "x"}, lambda index: f"L{index:042d}", "9.9.9.9")
    many(32, "add_friend", {"code": "000000"})
    room = duel.call(me, "create_room", {"name": "limites"})["room"]
    many(10, "send", lambda index: {"room": room, "body": "x", "nonce": f"s{index}"})
    many(10, "send_dm", lambda index: {"peer": ids[4], "body": "x", "nonce": f"d{index}"})
    many(22, "report", {"code": ids[4], "reason": "spam"})
    report = crash_report.prepare("js", "limite", "a", "1.2.3", "windows", "C:/x", "Zed", "D:/y")
    many(22, "crash_report", report)
    many(21, "create_room", {"name": "x"})
    game = {"rom": ROM, "game": GAMES[0]}
    many(22, "coop_create", lambda index: {"peer": ids[4], "nonce": f"{index:032x}", **game})
    locks = [sqlite3.connect(path, isolation_level=None) for path in duel.paths]
    for lock in locks:
        lock.execute("BEGIN IMMEDIATE")
    many(1, "sync", {})
    many(1, "coop_transport", {"session": "f" * 32})
    for lock in locks:
        lock.close()
    results = []
    for relay in duel.relays:
        start, idle, born = time.monotonic(), [], []
        for _ in range(32):
            idle.append(socket.create_connection(("127.0.0.1", relay.port), 20))
            born.append(time.monotonic())
        opening = born[-1] - start
        idle[0].sendall(b"POST /v1/social HTTP/1.1\r\n")
        born[0] = time.monotonic()
        idle[1].sendall(raw_request(b"{}")[:-1])
        time.sleep(0.5)
        full = relay.raw(raw_request(b"{}"))

        def follow(link, since):
            reply = b"".join(iter(lambda: link.recv(65536), b""))
            return split_raw(reply), time.monotonic() - since

        with ThreadPoolExecutor(32) as pool:
            replies = list(pool.map(follow, idle, born))
        spans = [span for index, (_, span) in enumerate(replies) if index != 1]
        print(f"  {relay.kind} : ouverture des 32 en {opening:.2f} s, coupure entre {min(spans):.2f} et {max(spans):.2f} s", flush=True)
        results.append((full, [reply for reply, _ in replies], [round(span) for span in spans]))
        for link in idle:
            link.close()
    if results[0] != results[1]:
        raise Gap(f"32 connexions\n  python : {results[0]}\n  rust   : {results[1]}")
    print("limites identiques :", dict(seen), "; 33e connexion :", results[0][0], "; connexions muettes coupées après", set(results[0][2]), "s", flush=True)


def raw_request(body=b"{}", line=b"POST /v1/social HTTP/1.1", heads=None, extra=b""):
    heads = heads if heads is not None else [b"Content-Type: application/json", b"Content-Length: %d" % len(body), b"Authorization: Bearer " + b"a" * 43]
    return b"\r\n".join([line, *heads, extra]) + (b"\r\n\r\n" if extra else b"\r\n") + body


def raw_cases():
    kind, auth = b"Content-Type: application/json", b"Authorization: Bearer " + b"a" * 43
    post = b"POST /v1/social HTTP/1.1"
    sync = b'{"action":"set_avatar","species":25}'

    def sized(body, *heads):
        return raw_request(body, heads=[kind, b"Content-Length: %d" % len(body), auth, *heads])

    for line in (b"", b"GET", b"GET /", b"GET / HTTP/1.1", b"POST /", b"HEAD /v1/social HTTP/1.1", b"PUT /v1/social HTTP/1.1", b"post /v1/social HTTP/1.1",
                 b"POST / HTTP/1.1", b"POST //v1/social HTTP/1.1", b"POST ///v1/social HTTP/1.0", b"POST /v1/social?x HTTP/1.1", b"POST /v1/social/ HTTP/1.1",
                 b"POST /v1/social HTTP/0.9", b"POST /v1/social HTTP/2.0", b"POST /v1/social HTTP/1", b"POST /v1/social HTTP/1.1.1", b"POST /v1/social HTTP/x.1",
                 b"POST /v1/social HTTP/1.99999999999", b"POST /v1/social HTTP/01.1", b"POST /v1/social http/1.1", b"POST /v1/social ABC", b"a b c d", b"a b c HTTP/1.1",
                 b"POST  /v1/social\tHTTP/1.1", b"<b>&'\" /x HTTP/1.1", b"\xe9\xff /x HTTP/1.1", b"G'E\"T / HTTP/1.1", b"POST\x1c/v1/social\x85HTTP/1.1", b"G\x00T\x1b / HTTP/1.1",
                 b"POST /" + b"a" * 65528 + b" HTTP/1.1", b"POST /" + b"a" * 70000):
        yield raw_request(sync, line=line)
    for length in (b"0", b"-1", b"+36", b" 36 ", b"3_6", b"_36", b"36_", b"0x24", b"036", b"", b"abc", b"36.0", b"33280", b"33281", b"53248", b"53249", b"9" * 30,
                   b"9" * 4301, b"\xb2", b"\xa036", b"37", b"35", b"36, 36", b"36;x"):
        yield raw_request(sync, heads=[kind, b"Content-Length: " + length, auth])
    for value in (b"application/json", b"application/json; charset=utf-8", b"APPLICATION/JSON", b"text/plain", b"", b"application/json;", b" application/json ",
                  b"application/json,x", b"application", b"a/b/c", b";application/json"):
        yield raw_request(sync, heads=[b"Content-Type: " + value, b"Content-Length: 36", auth])
    yield raw_request(sync, heads=[b"Content-Length: 36", auth])
    yield raw_request(sync, heads=[kind, auth])
    for value in (b"Bearer " + b"a" * 43, b"bearer " + b"a" * 43, b"Bearer  " + b"a" * 43, b"Bearer", b"Bearer " + b"a" * 43 + b" ", b"Bearer\t" + b"a" * 43,
                  b"Basic x", b"", b"Bearer " + b"\xe9" * 43, b"Bearer " + b"a" * 42, b"Bearer " + b"a" * 44):
        yield raw_request(sync, heads=[kind, b"Content-Length: 36", b"Authorization: " + value])
    for heads in ([b"X: 1", b" suite", kind], [b" X: 1", kind], [b"sans deux points", kind], [b"X : 1", kind], [b": vide", kind], [b"From moi", kind], [b"X\xe9: 1", kind],
                  [b"content-type: application/json"], [kind, b"Content-Type: text/plain"], [b"Content-Type: text/plain", kind], [b"X: a\rContent-Type: text/plain", kind],
                  [b"Content-Type:", b" application/json"], [b"Content-Type: application/json", b"\t; x"], [b"X: \x0bContent-Type: text/plain", kind], [b"X\x00: 1", kind],
                  [b"Expect: 100-continue", kind], [b"Connection: keep-alive", kind], [b"Transfer-Encoding: chunked", kind]):
        yield raw_request(sync, heads=[*heads, b"Content-Length: 36", auth])
    for count in (97, 98, 99, 100, 101, 150):
        yield raw_request(sync, heads=[kind, b"Content-Length: 36", auth, *[b"X: 1"] * (count - 3)])
    for size in (65532, 65533, 65534, 65535, 70000):
        yield raw_request(sync, heads=[kind, b"Content-Length: 36", auth, b"X: " + b"a" * (size - 3)])
    yield raw_request(sync).replace(b"\r\n", b"\n")
    yield raw_request(sync)[:60]
    yield post + b"\r\n" + kind + b"\r\nContent-Length: 36\r\n" + auth + b"\r\n"
    yield b"\r\n" + raw_request(sync)
    yield raw_request(sync) + raw_request(sync)
    for body in (b"", b"{", b"[]", b"null", b"1", b'"x"', b"{}", b'{"action":null}', b'{"action":"sync",}', b"\xef\xbb\xbf" + sync, b"\xff\xfe", b"\xff", b'{"a":"\xc3"}',
                 b'{"a":"\xed\xa0\x80"}', b'{"a":"\xf4\x90\x80\x80"}', b'{"a":"\x01"}', b'{"a":"\\u12"}', b'{"a":"\\ud800\\u0041"}', b'{"a":NaN,"b":-Infinity}', b'{"a":-}', b'{"a":01}',
                 b'{"a":1e999}', b'{"a":' + b"9" * 4300 + b"}", b'{"a":' + b"9" * 4301 + b"}", b'{"a":-' + b"9" * 4301 + b"}", b"\x00" * 4, sync + b"\x00", b" \t\r\n" + sync + b"\n", b"\x0b" + sync,
                 b'{"action":"sync","action":"inconnu"}', b'{"action":"set_avatar","species":25,"species":151}', b'{"a":tru}', b'{a:1}', b"{'a':1}", b'{"a" 1}', b'{"a":1 "b":2}', b'[1,2',
                 *(sync.decode().encode(code) for code in ("utf-16", "utf-16-le", "utf-16-be", "utf-32", "utf-32-le", "utf-32-be")),
                 *(b'{"a":' + b"[" * n + b"]" * n + b"}" for n in (900, 983, 984, 985, 986, 4000)),
                 *(b'{"a":' * n + b"1" + b"}" * n for n in (984, 985, 986, 1200)), b"[" * 8000):
        yield sized(body)
    for size in (8191, 8192, 8193, 33280):
        for action in (b"set_avatar", b"crash_report", b"coop_spectate"):
            body = b'{"action":"' + action + b'","op":"frame","species":25,"x":"'
            yield sized(body + b"a" * (size - len(body) - 2) + b'"}')
    body = b'{"action":"crash_report","x":"'
    for size in (53248, 53249):
        yield sized(body + b"a" * (size - len(body) - 2) + b'"}')


def split_raw(answer):
    head, _, body = answer.partition(b"\r\n\r\n")
    lines = head.split(b"\r\n")
    kept = [line for line in lines if line.split(b":")[0].lower() not in (b"server", b"date")]
    return b"\r\n".join(kept) + b"\r\n\r\n" + body


def run_raw(duel):
    total = 0
    for case in raw_cases():
        answers = [split_raw(relay.raw(case)) for relay in duel.relays]
        if answers[0] != answers[1]:
            raise Gap(f"HTTP brut {case[:300]!r} ({len(case)} octets)\n  python : {answers[0][:900]!r}\n  rust   : {answers[1][:900]!r}")
        total += 1
    return total


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--graines", type=int, default=6)
    parser.add_argument("--premiere", type=int, default=1)
    parser.add_argument("--requetes", type=int, default=3000)
    options = parser.parse_args()
    gaps, counts = 0, Counter()
    with tempfile.TemporaryDirectory(dir=ESSAI, ignore_cleanup_errors=True) as directory:
        duel = Duel(directory)
        try:
            print(f"HTTP brut : {run_raw(duel)} requêtes identiques", flush=True)
            run_limits(duel)
            duel.bases()
        except Gap as gap:
            gaps += 1
            print("ÉCART", gap, flush=True)
        finally:
            duel.close()
    for seed in range(options.premiere, options.premiere + options.graines):
        with tempfile.TemporaryDirectory(dir=ESSAI, ignore_cleanup_errors=True) as directory:
            duel = Duel(directory)
            storm = Storm(duel, seed)
            step = 0
            try:
                for step in range(options.requetes):
                    storm.step()
                    if step % 500 == 499:
                        duel.bases()
                trade_to_the_end(duel)
                tables = duel.bases()
                print(f"graine {seed} : {options.requetes} requêtes identiques, bases identiques ({sum(tables.values())} lignes, {len(tables)} tables)", flush=True)
            except Gap as gap:
                gaps += 1
                print(f"ÉCART graine {seed}, requête {step} : {gap}", flush=True)
            finally:
                duel.close()
            counts += duel.counts
    accepted = Counter()
    for (action, status, error), count in counts.items():
        accepted[action] += count if error == "ok" else 0
    print("acceptées par action :", dict(sorted(accepted.items())))
    print("jamais acceptées :", sorted(set(ACTIONS) - {name for name, count in accepted.items() if count}))
    replies = Counter()
    for (_, status, error), count in counts.items():
        replies[f"{status} {error}"] += count
    print("réponses :", dict(sorted(replies.items())))
    print("ÉCARTS :", gaps)
    return 1 if gaps else 0


if __name__ == "__main__":
    sys.exit(main())

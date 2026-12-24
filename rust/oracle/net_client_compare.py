import argparse
import json
import os
import random
import re
import shutil
import socket
import struct
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path
from unittest.mock import patch

from net_banc import Rust, Scripted
from net_pilote import Broken, Python, Refused

import social_client

TOKEN = "Ab-_" + "x" * 39
SESSION, PEER, LINK = "a" * 32, "b" * 32, "c" * 32


def outcome(driver, op, **call):
    try:
        return "ok", driver(op, **call)
    except Refused as error:
        return "refused", str(error)
    except Broken:
        return "error", None


def reply_for(head, body):
    action = body["action"]
    if action == "coop_list" or body.get("nickname") == "refuse":
        return {"ok": False, "error": "nickname_taken"}
    if action in ("coop_state", "coop_saved", "coop_live_win"):
        return {"ok": True, "session": {
            "id": body["session"], "transport_version": 2, "members": {PEER: {"nickname": "Ami"}}, "game": "POKEMON B2",
            "revision": 3, "checkpoint": "badge.1", "links": [{"id": LINK, "peer": PEER, "offer": True}]}}
    if action == "watch":
        return {"ok": True, "link": LINK}
    if action.startswith("coop_trade_"):
        return {"ok": True, "trade": {"revision": 2, "names": ["é", "😀"]}}
    if action == "sync":
        return {"ok": True, "me": PEER, "watchers": [PEER, "z", 4], "trophies": ["zeta", "first_catch"],
                "friends": [{"id": PEER, "nickname": "Ami é", "state": "friend", "unread": 3},
                            {"id": "d" * 32, "nickname": "B", "state": "friend", "unread": 0},
                            {"id": "e" * 32, "nickname": "C", "state": "sent"}]}
    return {"ok": True, "echo": body}


class Bench:
    def __init__(self, folder):
        self.folder = folder
        self.count = self.gaps = 0
        self.kinds = Counter()
        self.res = folder / "res"
        self.res.mkdir()
        self.profile = folder / "PKLabSocial" / "profile.json"
        os.environ["PKLAB_SOCIAL_CONFIG"] = str(self.profile)
        os.environ.pop("PKLAB_SOCIAL_RELAY", None)
        self.python, self.rust = Python(), Rust()

    def check(self, label, first, second):
        self.count += 1
        if first != second:
            self.gaps += 1
            if self.gaps <= 25:
                print(f"ECART {label}\n  python {str(first)[:900]}\n  rust   {str(second)[:900]}")

    def compare(self, label, profile, server, *calls, mask=False):
        seen = []
        for driver in (self.python, self.rust):
            shutil.rmtree(self.profile.parent, ignore_errors=True)
            if profile is not None:
                self.profile.parent.mkdir()
                raw = profile if isinstance(profile, bytes) else json.dumps(profile, ensure_ascii=False).encode()
                self.profile.write_bytes(raw)
            driver("new", id=0, res=str(self.res))
            results = [outcome(driver, **call) for call in calls]
            self.kinds.update(f"{driver.kind} {kind}" for kind, _ in results)
            results.append(outcome(driver, "seen", id=0))
            files = {path.name: path.read_bytes() for path in self.profile.parent.glob("*")} if self.profile.parent.exists() else {}
            sent = server.take() if server else []
            row = repr((results, sorted(files.items()), sent))
            if mask:
                row = re.sub(r"[A-Za-z0-9_-]{43}", "JETON", row)
            seen.append(row)
        self.check(label, *seen)


def fuzz_text(rng):
    parts = ["C:/Users/Alice/x", "\\\\srv\\part", "alice", "ALICE", "Alıce", " ", "\n", "\r\n", "\r", "@", "a@b.c", "é@ç", "1.2.3.4", "192.168.1.255",
             "1234.5.6.7", "::1", "fe80::1", "a:b:c", "12:34:56", "bearer ", "Bearer x", "BEARER\n tok", "/home/x", "<home>", "<path>", "<HOME>/a",
             "file:", "file:///x", "FİLE:/x", "k:/z", "\u212a:/z", "x" * 43, "x" * 42, "x" * 44, "-", "é", "_", "\x00", "\x1b", "\u202e", "\x85", "\u2028",
             "\"", "'", "<", ">", "9", "٣", "abc", ":", "::", ".", "D:/My Games/PKLab", "d:\\my games\\pklab\\", "SecretNom", "ſecretnom", "😀",
             "x" * 260 + "@y", "f" * 5 + ":" + ":", "0" * 400]
    return "".join(rng.choice(parts) for _ in range(rng.randrange(12)))


def crash_fuzz(bench, rounds):
    rng = random.Random(20261224)
    for turn in range(rounds):
        call = {"home": rng.choice(["C:\\Users\\Alice", "/home/alice/", ""]), "username": rng.choice(["Alice", "", "é"]),
                "base": rng.choice(["D:\\My Games\\PKLab", "d:/my games", ""]), "kind": rng.choice(["js", "python"]),
                "message": fuzz_text(rng), "stack": fuzz_text(rng), "secret": rng.choice(["SecretNom", "x" * 43, ""])}
        bench.check(f"rapport {turn} {call}", outcome(bench.python, "prepare", **call), outcome(bench.rust, "prepare", **call))


def requests(bench):
    server = Scripted(reply_for)
    base = {"relay": server.url, "nickname": "José 😀", "token": TOKEN, "share": True, "registered": True}
    bench.compare("statut", base, None, {"op": "request", "data": {"action": "status"}})
    os.environ["PKLAB_SOCIAL_RELAY"] = server.url + "/"
    bench.rust.close()
    bench.rust = Rust()
    for name in ("  Léa ", "", " ", "x" * 24, "x" * 25, 5, None, "refuse"):
        call = {"op": "request", "data": {"action": "setup", "nickname": name}}
        bench.compare(f"inscription {name!r}", None, server, call, {"op": "request", "data": {"action": "status"}}, mask=True)
        bench.compare(f"reprise {name!r}", {**base, "registered": False}, server, call)
        bench.compare(f"autre relais {name!r}", {**base, "registered": False, "relay": "https://x.invalid"}, server, call, mask=True)
        bench.compare(f"déjà inscrit {name!r}", base, server, call)
    del os.environ["PKLAB_SOCIAL_RELAY"]
    bench.rust.close()
    bench.rust = Rust()
    simple = {
        "add_friend": {"code": "123 456"}, "accept_friend": {"code": "A"}, "remove_friend": {}, "block": {"code": 5}, "unblock": {"code": "x"},
        "report": {"code": "c", "reason": "é", "room": "r"}, "create_room": {"name": "Salon 😀"}, "join_room": {"code": "x"},
        "leave_room": {"room": "r"}, "rotate_invite": {"room": "r"}, "send": {"room": "r", "body": "a\n\"b\"", "nonce": "n"},
        "send_dm": {"peer": PEER, "body": "\u007f\u2028", "nonce": "n"}, "set_avatar": {"species": 25}, "coop_name_color": {"color": 3},
        "create_challenge": {"room": "r", "game": "g", "metric": "m", "goal": 1.5}, "join_challenge": {"room": "r", "challenge": "c"},
        "close_challenge": {"room": "r", "challenge": "c"}, "coop_soul_plan": {"session": SESSION},
        "coop_soul_rules": {"session": SESSION, "rules": {"level": 5}}, "inconnu": {}, "coop_cap": {"cap": 5}, "delete_account": {}, "status": {},
    }
    for action, data in simple.items():
        bench.compare(action, base, server, {"op": "request", "data": {"action": action, **data, "de trop": 1}})
        bench.compare(action + " sans compte", None, server, {"op": "request", "data": {"action": action, **data}})
    for cap in (-1, 6, True, "1", None, 0):
        bench.compare(f"couleur {cap!r}", {**base, "coopCap": cap}, server, {"op": "request", "data": {"action": "coop_cap", "cap": cap}})
    for raw in (b"", b"[]", b"{", b"\xff", b"{\"registered\": 1}", b"\xef\xbb\xbf{}", b"null", b"{\"registered\": true, \"registered\": false}"):
        bench.compare(f"profil {raw!r}", raw, server, {"op": "request", "data": {"action": "status"}}, {"op": "request", "data": {"action": "sync"}})
    now = time.time()
    mons = [{"id": 25, "level": 12, "shiny": True, "x": 1}, {"id": 0, "level": 1}, {"id": 1025, "level": 100}, "x", {"id": 1, "level": 5.0},
            {"id": 7, "level": 7, "shiny": True}, {"id": 8, "level": 8, "shiny": True}]
    events = [{"k": "capture", "shiny": True, "sp": 5, "level": 3, "t": 1700000000 + i, "n": i} for i in range(38)]
    events += [{"k": "capture", "shiny": 1, "sp": 5, "level": 3, "t": 12.5}, {"k": "capture", "shiny": True, "sp": 2000, "level": 3},
               {"k": "death"}, {"k": "capture", "shiny": True, "sp": 9, "level": 9}, {"k": "capture", "shiny": True, "sp": 9, "level": 9, "t": "é"}]
    journals = [None, {}, {"live": True, "rom": "C:/Jeux/./É/../Ünï.NDS", "captures": 12, "shiny": 2, "trainers": 11, "areas": ["a", "b"], "play": 3600.9,
                           "nuzlocke": True, "routes": {str(i): {"st": s} for i, s in enumerate(["alive"] * 5 + ["dead", "miss", "pending", "x", None])},
                           "events": events},
                {"live": True, "rom": "jeux\\a.nds", "captures": -1, "shiny": True, "trainers": 10**9, "areas": None, "play": "3", "nuzlocke": False, "events": events[-3:]},
                {"live": False, "rom": "x"}, {"live": 1, "rom": "//SRV/part/İI.nds", "play": True, "nuzlocke": 1, "routes": {}}]
    shapes = [base, {**base, "share": False, "shareProgress": True, "community": True, "trophies": ["first_catch", "vieux"], "coopCap": 3},
              {**base, "community": True, "badges": {"0" * 32: 4}}]
    calls = [{"action": "sync", "room": "r", "peer": PEER, "rankGame": "g", "rankMetric": "m", "compare": True}, {"action": "sync"},
             {"action": "share_team", "share": True}, {"action": "share_team", "share": 1},
             {"action": "progress_settings", "shareProgress": True, "community": False}, {"action": "set_badges", "count": 8},
             {"action": "set_badges", "count": 16}, {"action": "set_badges", "count": True}, {"action": "share_shiny", "key": "party-0-25", "room": "r", "nonce": "n"},
             {"action": "share_shiny", "key": "catch-1700000037-35-5"}, {"action": "share_shiny", "key": "catch-None-38-9"}, {"action": "share_shiny", "key": 5}]
    snapshots = [None, {"game": "POKEMON B2", "updated": now + 3600, "playerMons": mons}, {"game": "EMERALD", "updated": 5, "playerMons": mons},
                 {"game": "GOLD", "updated": now + 3600}, {"game": "POKEMON S", "updated": now + 3600, "playerMons": []}, {"game": "", "updated": 1}]
    for s, snapshot in enumerate(snapshots):
        for j, journal in enumerate(journals):
            for p, shape in enumerate(shapes):
                script = [{"op": "request", "data": data, "snapshot": snapshot, "journal": journal} for data in calls]
                bench.compare(f"synchro {s}/{j}/{p}", shape, server, *script)
    script = []
    for action in ("coop_create", "coop_list", "coop_invite", "coop_kick", "coop_join", "coop_state", "coop_soul_state", "coop_soul_join", "coop_soul_leave",
                   "coop_soul_sync", "coop_soul_fix", "coop_checkpoint", "coop_saved", "coop_live_win", "coop_close", "nul"):
        for args in ({"session": SESSION}, {"session": LINK, "peer": PEER, "nonce": "n", "revision": 3, "event": "badge.1", "encounters": [{"zone": 1}],
                                            "fix": {"a": 1, "session": "x"}, "game": "POKEMON B2", "rom_path": str(bench.folder / "absent.nds")}):
            script.append({"op": "coop", "action": action, "args": args})
    gba = bytearray(0x160)
    gba[0xA0:0xAC], gba[0xB2] = b"POKEMON EMER", 0x96
    rom = bench.folder / "é meraude.gba"
    rom.write_bytes(gba)
    for game in ("EMERALD", "RUBY", "POKEMON W2"):
        for expected in (None, "0" * 64, social_client.coop_game_digest("EMERALD")):
            script.append({"op": "coop", "action": "coop_join", "args": {"session": SESSION, "game": game, "rom_path": str(rom), "expected_rom": expected}})
    script += [{"op": "spectate", "session": SESSION, "what": "watch", "data": {"peer": PEER}}, {"op": "watch", "peer": PEER},
               {"op": "battle_chat", "session": LINK, "data": {"body": "é", "nonce": "n"}}, {"op": "transport", "session": LINK, "data": {"cursor": 0, "packets": []}},
               {"op": "trade", "what": "open", "session": SESSION, "peer": PEER, "data": {"revision": 1}},
               {"op": "badge", "session": SESSION, "revision": 3, "save": str(bench.folder / "absent.sav"), "game": "POKEMON B2"},
               {"op": "badge", "session": SESSION, "revision": 2, "save": "x", "game": "POKEMON B2"},
               {"op": "badge", "session": SESSION, "revision": 3, "save": "x", "game": "POKEMON B"}]
    bench.compare("coop", {**base, "coopCap": 4}, server, *script)
    bench.compare("coop sans compte", None, server, *script)
    server.close()


def big_answer(peer):
    peer.sendall(b"HTTP/1.1 200 OK\r\n\r\n" + json.dumps({"ok": True, "x": "a" * 1_100_000}).encode())


def slow_answer(peer):
    text = b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\n{\"ok\": true}"
    for byte in text:
        peer.sendall(bytes([byte]))
        time.sleep(0.02)


def reset_answer(peer):
    peer.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("hh", 1, 0))


def chunk(*parts):
    return b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n" + b"".join(b"%x\r\n%s\r\n" % (len(p), p) for p in parts) + b"0\r\n\r\n"


def answers(bench, slow):
    ok = b'{"ok": true, "x": 1}'
    odd = {
        "refus": b"HTTP/1.1 401 No\r\nContent-Length: 34\r\n\r\n" + b'{"ok": false, "error": "identity"}',
        "refus sans raison": b'HTTP/1.1 400 No\r\n\r\n{"ok": false}', "succès en 500": b"HTTP/1.1 500 No\r\n\r\n" + ok,
        "raison bizarre": b'HTTP/1.1 400 No\r\n\r\n{"ok": false, "error": 12}', "redirection": b"HTTP/1.1 302 F\r\nLocation: http://127.0.0.1:1/\r\n\r\n",
        "redirection avec corps": b"HTTP/1.1 302 F\r\nLocation: http://127.0.0.1:1/\r\n\r\n" + ok, "liste": b"HTTP/1.1 200 OK\r\n\r\n[]",
        "pas json": b"HTTP/1.1 200 OK\r\n\r\n<html>", "vide": b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", "204": b"HTTP/1.1 204 No\r\n\r\n" + ok,
        "tronquée": b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\n" + ok, "tronquée json": b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\n" + ok[:9],
        "trop longue": b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n" + ok, "morceaux": chunk(ok[:5], ok[5:]),
        "100 puis 200": b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\n\r\n" + ok, "http 1.0": b"HTTP/1.0 200 OK\r\n\r\n" + ok,
        "utf-16": b"HTTP/1.1 200 OK\r\n\r\n" + ok.decode().encode("utf-16"), "énorme": big_answer, "coupure": reset_answer, "goutte": slow_answer,
        "ok à 1": b'HTTP/1.1 200 OK\r\n\r\n{"ok": 1, "error": "x"}', "silence": b"",
    }
    strict = {"charabia": b"\x00\xff garbage\r\n\r\n", "statut faux": b"HTTP/1.1 abc OK\r\n\r\n" + ok, "ligne sans fin": b"HTTP/1.1 200 OK\r\nX: " + b"a" * 70000,
              "morceau faux": b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nabc", "morceau coupé": chunk(ok)[:-30],
              "morceau géant": b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffffffff\r\nabc", "entêtes coupées": b"HTTP/1.1 200 OK\r\nA: b"}
    current = [None]
    server = Scripted(lambda head, body: current[0])
    base = {"relay": server.url, "nickname": "N", "token": TOKEN, "share": False, "registered": True}
    call = {"op": "battle_chat", "session": LINK, "data": {}}
    for label, current[0] in odd.items():
        bench.compare("réponse " + label, base, server, call)
    escaped = 0
    for label, current[0] in strict.items():
        bench.profile.parent.mkdir(exist_ok=True)
        bench.profile.write_text(json.dumps(base))
        python, rust = outcome(bench.python, **call), outcome(bench.rust, **call)
        bench.check("réponse hostile " + label, ("refused", "unavailable"), rust)
        escaped += python[0] == "error"
    print(f"réponses hostiles où Python laisse fuir une exception HTTP : {escaped}/{len(strict)}")
    if slow:
        current[0] = lambda peer: time.sleep(9)
        for driver in (bench.python, bench.rust):
            start = time.monotonic()
            found = outcome(driver, **call)
            took = time.monotonic() - start
            bench.check(f"relais muet {driver.kind}", (("refused", "unavailable"), True), (found, 3.8 < took < 5.5))
            print(f"relais muet, {driver.kind} : {took:.2f} s")
    server.close()
    bench.compare("port fermé", base, None, call)
    for relay in ("https://", "http://exemple.invalid", "pas une adresse", "https://a.invalid/b", " ", "https://u@a.invalid", "HTTP://localhost", "https://a.invalid?b"):
        os.environ["PKLAB_SOCIAL_RELAY"] = relay
        bench.rust.close()
        bench.rust = Rust()
        os.environ["PKLAB_SOCIAL_RELAY"] = relay
        bench.compare(f"adresse {relay!r}", None, None, {"op": "request", "data": {"action": "setup", "nickname": "N"}}, mask=True)
    del os.environ["PKLAB_SOCIAL_RELAY"]
    for text in ("https://", "http://exemple.invalid", " http://127.0.0.1:1/ \n", "é"):
        (bench.res / "social_endpoint.txt").write_text(text, encoding="utf-8")
        bench.rust.close()
        bench.rust = Rust()
        with patch.object(social_client, "RES_DIR", str(bench.res)):
            bench.compare(f"fichier {text!r}", None, None, {"op": "request", "data": {"action": "setup", "nickname": "N"}}, mask=True)
    (bench.res / "social_endpoint.txt").unlink()


def reporter(bench):
    server = Scripted(reply_for)
    base = {"relay": server.url, "nickname": "Surnom", "token": TOKEN, "share": True, "registered": True}
    rows = []
    for driver in (bench.python, bench.rust):
        folder = bench.folder / "PKLab"
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir()
        bench.profile.parent.mkdir(exist_ok=True)
        bench.profile.write_text(json.dumps(base))
        driver("new", id=0, res=str(bench.res))
        row = [outcome(driver, "reporter", id=0, base=str(folder)), outcome(driver, "crash", id=0, kind="js", message="avant", stack="")]
        for value in (1, "x", None, True):
            row.append(outcome(driver, "crash_enable", id=0, value=value))
        row.append((folder / "crash-setting.json").read_bytes())
        row.append(outcome(driver, "reporter", id=0, base=str(folder)))
        for message in (f"Erreur dans {folder}\\x.py de Surnom", "seconde trop tôt"):
            row.append(outcome(driver, "crash", id=0, kind="js", message=message, stack="a\nb"))
        row.append(outcome(driver, "crash_enable", id=0, value=False))
        row.append(outcome(driver, "crash", id=0, kind="js", message="après", stack=""))
        row.append(server.take())
        rows.append(row)
    bench.check("rapporteur", *rows)
    server.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--rapports", type=int, default=20000)
    parser.add_argument("--lent", action="store_true")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        bench = Bench(Path(folder))
        for step in (requests, lambda b: answers(b, options.lent), reporter, lambda b: crash_fuzz(b, options.rapports)):
            before, start = bench.count, time.monotonic()
            step(bench)
            print(f"{bench.count - before} comparaisons, {bench.gaps} écarts, {time.monotonic() - start:.1f} s", flush=True)
        bench.rust.close()
        print("issues des appels :", dict(bench.kinds))
    return 1 if bench.gaps else 0


if __name__ == "__main__":
    sys.exit(main())

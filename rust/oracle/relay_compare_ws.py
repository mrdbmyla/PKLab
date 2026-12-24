import argparse
import hashlib
import json
import socket
import struct
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor

from relay_banc import ESSAI
from relay_compare import GAMES, JPEG, ROM, Duel, Gap

KEY = b"dGhlIHNhbXBsZSBub25jZQ=="
IDLE = 0.35
PACKET = bytes(range(53))
ROOM = "c" * 32
WEBP = b"RIFF" + struct.pack("<I", 24) + b"WEBPVP8L" + struct.pack("<I", 5) + b"\x2f" + struct.pack("<I", 99 | 49 << 14) + b"\0" * 7


def frame(first, data=b"", mask=b"\1\2\3\4", size=None):
    size = len(data) if size is None else size
    bit = 128 if mask else 0
    head = bytes([first, bit | size]) if size < 126 else bytes([first, bit | 126]) + struct.pack(">H", size) if size < 65536 \
        else bytes([first, bit | 127]) + struct.pack(">Q", size)
    return head + (mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data)) if mask else data)


def text(value):
    return frame(0x81, (value if isinstance(value, str) else json.dumps(value)).encode("utf-8", "surrogatepass"))


def upgrade(*extra, path=b"/v1/coop-stream", base=True):
    heads = [b"Host: x", b"Upgrade: websocket", b"Connection: Upgrade", b"Sec-WebSocket-Key: " + KEY, b"Sec-WebSocket-Version: 13"] if base else []
    return b"\r\n".join([b"GET " + path + b" HTTP/1.1", *heads, *extra, b"", b""])


class Wire:
    def __init__(self, port, hello):
        self.link = socket.create_connection(("127.0.0.1", port), 10)
        self.link.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.buffer, self.opened, self.ended = b"", False, False
        self.send(hello)

    def send(self, *chunks):
        try:
            for chunk in chunks:
                self.link.sendall(chunk)
        except OSError:
            pass
        return self

    def take(self):
        if not self.opened:
            head, mark, rest = self.buffer.partition(b"\r\n\r\n")
            if not mark or not head.startswith(b"HTTP/1.1 101"):
                return None
            self.opened, self.buffer = True, rest
            return "entete " + clean(head)
        if len(self.buffer) < 2:
            return None
        first, size, at = self.buffer[0], self.buffer[1], 2
        if size == 126:
            size, at = int.from_bytes(self.buffer[2:4], "big"), 4
        elif size == 127:
            size, at = int.from_bytes(self.buffer[2:10], "big"), 10
        if len(self.buffer) < at + size:
            return None
        data, self.buffer = self.buffer[at:at + size], self.buffer[at + size:]
        if first == 0x88:
            self.send(frame(0x88, data))
            return f"fermeture {int.from_bytes(data[:2], 'big') if data else None} {data[2:].decode('utf-8', 'replace')}"
        if first == 0x89:
            return f"ping {len(data)}"
        return f"{first:02x} " + (data.decode() if first == 0x81 else hashlib.sha256(data).hexdigest()[:20] + f" ({len(data)})")

    def read(self, idle=IDLE, first=0):
        out = []
        while not self.ended:
            while (event := self.take()) is not None:
                out.append(event)
            try:
                self.link.settimeout(idle if out else max(idle, first))
                chunk = self.link.recv(65536)
            except TimeoutError:
                return out
            except OSError:
                chunk = b""
            self.buffer += chunk
            if not chunk:
                self.ended = True
                while (event := self.take()) is not None:
                    out.append(event)
                if self.buffer:
                    head, mark, rest = self.buffer.partition(b"\r\n\r\n")
                    out.append("reste " + clean(head) + rest.decode("latin-1"))
                out.append("FIN")
        return out


def clean(head):
    return "\r\n".join(line for line in head.decode("latin-1").split("\r\n") if line.split(":")[0].lower() not in ("server", "date"))


class Side:
    def __init__(self, duel, relay):
        self.duel, self.relay, self.wires, self.log = duel, relay, [], []

    def http(self, who, action, **data):
        status, out = self.relay.call(self.duel.tokens[who], action, data)
        self.log.append(f"http {action} {status} {json.dumps(out)}")
        return out

    def quiet(self, who, action, **data):
        return self.relay.call(self.duel.tokens[who], action, data)[1]

    def raw(self, hello):
        self.wires.append(Wire(self.relay.stream_port, hello))
        return self.wires[-1]

    def open(self, who, link, *extra, token=None):
        token = self.duel.tokens[who] if token is None else token
        return self.raw(upgrade(b"Authorization: Bearer " + token.encode(), b"X-PKLab-Coop: " + link.encode(), *extra))

    def battle(self, who, link, role, *extra):
        return self.open(who, link, b"X-PKLab-Battle: " + role, *extra)

    def look(self, *wires, idle=IDLE):
        for wire in wires:
            self.log.append(f"flux {self.wires.index(wire)} " + " | ".join(wire.read(idle, 0 if wire.opened else 3)))

    def start(self, who, link, role=None, *extra):
        wire = self.battle(who, link, role, *extra) if role else self.open(who, link, *extra)
        self.look(wire)
        return wire

    def farewell(self, *wires):
        for wire in wires:
            events = [event for event in wire.read(3.6) if event not in ('81 {"watching": false}', '81 {"sharing": false}')]
            self.log.append(f"adieu {self.wires.index(wire)} " + " | ".join(events))

    def friends(self, a, b):
        ids = self.duel.ids
        self.quiet(a, "unblock", code=ids[b])
        self.quiet(b, "unblock", code=ids[a])
        self.quiet(a, "add_friend", code=ids[b])
        self.quiet(b, "add_friend", code=ids[a])
        return self.quiet(a, "watch", peer=ids[b])["link"]

    def party(self, nonce):
        ids = self.duel.ids
        self.friends(0, 1)
        self.friends(0, 2)
        game = {"game": GAMES[0], "rom": ROM}
        session = self.quiet(0, "coop_create", peer=ids[1], nonce=nonce * 32, **game)["session"]["id"]
        self.quiet(1, "coop_join", session=session, **game)
        self.quiet(0, "coop_invite", session=session, peer=ids[2])
        view = self.quiet(2, "coop_join", session=session, **game)["session"]
        return session, {link["peer"]: link["id"] for link in view["links"]}


GROUP = b"X-PKLab-Battle-Chat: group"
NOTES = b"X-PKLab-Battle-Notifications: chat"
LOSSLESS = b"X-PKLab-Battle-Format: webp"
MON = {"id": 25, "level": 5, "shiny": 1}
FULL = {**MON, "hpCur": 3, "hpMax": 20, "type1": "Eau", "type2": "x", "status": "slp", "abilityId": 255, "nature": "Hardi", "moves": [1, 1000], "pp": [64], "ppMaxMoves": [65]}


def group(body, nonce: str | None = "0" * 16, room: str | None = ROOM):
    return text({"group": body, "nonce": nonce, "room": room})


SCENES = {}


def scene(function):
    SCENES[function.__name__] = function
    return function


def handshakes():
    kinds = [b"Upgrade: websocket", b"Connection: Upgrade", b"Sec-WebSocket-Key: " + KEY, b"Sec-WebSocket-Version: 13"]
    yield upgrade()
    yield upgrade(path=b"/")
    yield upgrade(path=b"/v1/coop-stream?x=1")
    for index in range(4):
        yield upgrade(*kinds[:index], *kinds[index + 1:], base=False)
        yield upgrade(*kinds, kinds[index], base=False)
    for index, values in enumerate(([b"WebSocket", b"h2c, websocket", b"websocket/13", b"", b"a b", b",websocket,", b"websocket;", b"\xe9"],
                                    [b"keep-alive, Upgrade", b"upgrade", b"close", b"", b"a/b", b", ,Upgrade", b"Upgrade,,x", b"Upgrade x", b'"Upgrade"'],
                                    [b"", b"x", b"AAAA", KEY + b"AA==", KEY[:-1], b"!" * 24, b"dGhlIHNhbXBsZSBub25jZQ", b"\xe9" * 24, b"A" * 24, b"dGhl IHNhbXBsZSBub25jZQ=="],
                                    [b"12", b"", b"13 ", b"013", b"13, 8", b"x"])):
        for value in values:
            names = [kind.split(b":")[0] for kind in kinds]
            yield upgrade(*kinds[:index], names[index] + b": " + value, *kinds[index + 1:], base=False)
    good = upgrade()
    for line in (b"POST /v1/coop-stream HTTP/1.1", b"GET /v1/coop-stream HTTP/1.0", b"GET /v1/coop-stream HTTP/2", b"GET  /x HTTP/1.1", b"GET /x", b"", b"G\xe9T / HTTP/1.1",
                 b"GET /\xe9 HTTP/1.1", b"HEAD / HTTP/1.1", b"GET /" + b"a" * 8170 + b" HTTP/1.1", b"GET /" + b"a" * 8200 + b" HTTP/1.1"):
        yield line + good[good.index(b"\r\n"):]
    for extra in (b"Origin: a", b"Origin: a\r\nOrigin: b", b"Content-Length: 0", b"Content-Length: 5", b"Transfer-Encoding: chunked", b"sans", b" suite: 1", b"X : 1", b"X\xe9: 1", b"X: \xe9",
                  b"X: a\x01", b"X: a\tb", b"X: " + b"a" * 8186, b"X: " + b"a" * 8187, b"X: " + b"a" * 9000, b"Sec-WebSocket-Protocol: a, b", b"Sec-WebSocket-Protocol: a b",
                  b"Sec-WebSocket-Protocol: ", b"Sec-WebSocket-Extensions: permessage-deflate", b"Sec-WebSocket-Extensions: ;;", b"Expect: 100-continue"):
        yield upgrade(extra)
    for count in (122, 123, 124, 200):
        yield upgrade(*[b"X: 1"] * count)
    yield good.replace(b"\r\n", b"\n")
    yield b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03" + b"\0" * 60 + b"\n"
    token, link = b"Authorization: Bearer " + b"a" * 43, b"X-PKLab-Coop: " + b"f" * 32
    for heads in ([token], [link], [token, token, link], [token, link, link], [b"Authorization: bearer x", link], [b"Authorization: Bearer", link], [token, link],
                  [b"Authorization: Bearer x", link], [token, b"X-PKLab-Coop: "], [token, b"X-PKLab-Coop: \xe9"], [token, link, b"X-PKLab-Battle: watch"],
                  [token, link, b"X-PKLab-Battle: publish"], [token, link, b"X-PKLab-Battle: x"], [token, link, b"X-PKLab-Battle: "], [token, link, b"X-PKLab-Battle: watch", b"X-PKLab-Battle: watch"]):
        yield upgrade(*heads)


@scene
def poignees(side):
    for index, hello in enumerate(handshakes()):
        side.log.append(f"poignée {index} {hello[:90]!r}")
        side.look(side.raw(hello), idle=1.2)


def bad_frames():
    yield frame(0x81, b"{}", mask=b"")
    for first in (0x83, 0x8b, 0xc1, 0xa1, 0x91, 0x80, 0x00, 0x09, 0x08, 0xc9):
        yield frame(first, b"{}")
    yield frame(0x89, b"a" * 125) + frame(0x8a, b"x") + frame(0x89)
    yield frame(0x89, b"a" * 126)
    for size in (98304, 98305, 2**32, 2**63, 2**64 - 1):
        yield frame(0x82, b"", size=size)[:14] + b"a" * 10
    for data in (b"", b"a", b"\3\xe8", b"\3\xe8ok", b"\3\xe8\xff", b"\3\xed", b"\3\xec", b"\3\xf7", b"\0\0", b"\x0b\xb8", b"\x13\x88", b"\3\xeaa\xc3\xa9", b"\3\xf2", b"\3\xe8" + b"a" * 123):
        yield frame(0x88, data)
    yield frame(0x01, b'{"direct":tr') + frame(0x89, b"p") + frame(0x80, b'ue,"candidates":[]}')
    yield frame(0x01, b"{") + frame(0x81, b"{}")
    yield frame(0x01, b"{") + frame(0x88, b"\3\xe8")
    yield frame(0x02, PACKET[:20]) + frame(0x00, PACKET[20:40]) + frame(0x80, PACKET[40:])
    yield frame(0x02, b"a" * 98000) + frame(0x80, b"a" * 305)
    yield frame(0x01) + frame(0x00) * 4095 + frame(0x80)
    yield frame(0x81, b"\xff")
    yield frame(0x81, b"\xc3")
    yield frame(0x81, b"ab\xe2\x28\xa1")
    yield frame(0x81, b"\xed\xa0\x80")
    yield frame(0x01, b"\xc3") + frame(0x80, b"\xa9")
    for size in (0, 52, 54, 53, 1000):
        yield frame(0x82, b"\7" * size)
    for value in ("", "{", "[]", "null", "{}", {"direct": 1, "candidates": []}, {"direct": True}, {"direct": True, "candidates": [[1, 2]]}, {"direct": True, "candidates": [["1.2.3.4", 5000]] * 4},
                  {"direct": True, "candidates": [["1.2.3.4", 5000]] * 3}, {"direct": False, "candidates": [["0.0.0.0", 5000]]}, {"direct": False, "candidates": [["224.0.0.1", 5000]]},
                  {"direct": False, "candidates": [["1.2.3.4", 5000.0]]}, {"direct": False, "candidates": [["1.2.3.4", 5000, 1]]}, "\ufeff{}", '{"direct":NaN}', '"\ud800"',
                  '{"direct":true,"candidates":[],"x":' + "9" * 4301 + "}", "[" * 983 + "]" * 983, "[" * 985 + "]" * 985):
        yield text(value)


@scene
def trames(side):
    link = side.friends(3, 4)
    for role in (None, b"watch"):
        for index, data in enumerate(bad_frames()):
            wire = side.battle(3, link, role, GROUP) if role else side.open(3, link)
            side.log.append(f"trame {role} {index} {data[:40]!r}")
            side.look(wire, idle=0.15)
            side.look(wire.send(data), idle=0.25)
            wire.link.close()


@scene
def deplacement(side):
    link = side.friends(3, 4)
    a, b = side.start(3, link), side.start(4, link)
    a.send(text({"direct": True, "candidates": [["1.2.3.4", 5000]], "x": 1}))
    side.look(b, a)
    a.send(frame(0x82, PACKET))
    side.look(b)
    a.send(text({"direct": True, "candidates": [["1.2.3.4", 5000]]}))
    side.look(b)
    side.http(4, "coop_transport", session=link, packet="ab" * 53, direct=False, candidates=[])
    again = side.open(3, link)
    side.look(a, again, b)
    side.look(b.send(frame(0x82, PACKET[::-1])), again)
    again.send(frame(0x88, b"\3\xe8"))
    side.look(again, b)
    third = side.open(3, link)
    side.look(third, b)
    third.send(*[frame(0x82, PACKET)] * 40)
    side.look(third)


def ending(name, finish):
    def play(side):
        link = side.friends(3, 4)
        a, b = side.start(3, link), side.start(4, link)
        up, down = side.start(3, link, b"publish", GROUP, NOTES), side.start(4, link, b"watch", GROUP)
        side.look(up)
        finish(side)
        side.look(a, b)
        side.farewell(up, down)
        side.look(side.open(3, link), side.battle(4, link, b"watch"))
    SCENES[name] = play


ending("fin_blocage_3", lambda side: side.http(3, "block", code=side.duel.ids[4]))
ending("fin_blocage_4", lambda side: side.http(4, "block", code=side.duel.ids[3]))
ending("fin_amitie", lambda side: side.http(4, "remove_friend", code=side.duel.ids[3]))


def party_ending(name, nonce, finish):
    def play(side):
        session, links = side.party(nonce)
        link = links[side.duel.ids[1]]
        wires = [side.start(who, link) for who in (1, 2)] + [side.start(1, link, b"publish"), side.start(2, link, b"watch")]
        side.look(*wires)
        finish(side, session)
        side.look(*wires[:2])
        side.farewell(*wires[2:])
        side.look(side.open(1, link), side.battle(2, link, b"watch"))
    SCENES[name] = play


party_ending("fin_expulsion", "1", lambda side, session: side.http(0, "coop_kick", session=session, peer=side.duel.ids[2]))
party_ending("fin_partie", "2", lambda side, session: side.http(0, "coop_close", session=session))
party_ending("fin_blocage_invites", "3", lambda side, session: side.http(2, "block", code=side.duel.ids[1]))


@scene
def combat(side):
    link = side.friends(3, 4)
    down = side.battle(4, link, b"watch", GROUP, LOSSLESS)
    side.look(down)
    up = side.battle(3, link, b"publish", GROUP, NOTES)
    side.look(up, down)
    up.send(text({"team": [FULL, MON], "room": ROOM}))
    side.look(up, down)
    for index, picture in enumerate((JPEG.replace(b"\x00\x90\x01\x00", b"\x05\xa0\x0a\x00"), WEBP)):
        up.send(frame(0x82, picture))
        side.look(down)
    time.sleep(0.5)
    up.send(text({"team": []}))
    side.look(down)
    for wire, body, nonce in ((down, "salut é😀", "1" * 16), (up, "réponse", "2" * 16), (down, "trop vite", "3" * 16)):
        side.look(wire.send(group(body, nonce)), side.wires[0] if wire is side.wires[1] else side.wires[1])
    time.sleep(0.7)
    for wire in (down, up):
        for body, room in (("", ROOM), ("x" * 501, ROOM), (5, ROOM), ("a\nb", ROOM), ("ok", "d" * 32), ("ok", None)):
            side.look(wire.send(group(body, room=room)), idle=0.2)
    for nonce in ("1" * 15, "G" * 16, None):
        down.send(group("ignoré", nonce))
    side.look(down, up)
    side.http(4, "send_dm", peer=side.duel.ids[3], body="message privé", nonce="ws1")
    ident = side.http(4, "battle_chat", session=link)["messages"][-1]["id"]
    for value in (ident, ident, 0, -1, True, 1.5, 2**63, None, "x"):
        side.look(down.send(text({"chat": value})), up, idle=0.2)
    late = side.battle(4, link, b"watch", GROUP)
    side.look(late, down, up)
    up.send(frame(0x82, WEBP), frame(0x82, JPEG))
    side.look(late)
    again = side.battle(3, link, b"publish", GROUP)
    side.look(again, up, late)
    again.send(text({"team": [MON], "room": "e" * 32}))
    side.look(again, late)
    again.link.close()
    side.look(late)


@scene
def salon_filtre(side):
    session, links = side.party("4")
    ids = side.duel.ids
    host = {link["peer"]: link["id"] for link in side.quiet(0, "coop_state", session=session)["session"]["links"]}
    ups = [side.start(0, host[ids[who]], b"publish", GROUP, NOTES) for who in (1, 2)]
    downs = [side.start(who, host[ids[who]], b"watch", GROUP) for who in (1, 2)]
    side.look(*ups, *downs)
    for up in ups:
        up.send(text({"team": [MON], "room": ROOM}))
    side.look(*ups, *downs)
    side.look(downs[0].send(group("de un")), *ups, downs[1])
    side.look(downs[1].send(group("de deux")), *ups, downs[0])
    side.http(1, "block", code=ids[2])
    side.look(*ups, *downs)
    side.look(downs[1].send(group("après", "5" * 16)), *ups, downs[0])
    alone = side.battle(1, host[ids[1]], b"watch", GROUP)
    side.look(alone, downs[0], *ups)
    side.http(1, "unblock", code=ids[2])
    side.look(alone, idle=2.6)


@scene
def charges(side):
    link = side.friends(3, 4)
    values = ["[]", "1", "null", "{", "{}", {"team": None}, {"team": [MON] * 7}, {"team": [{"id": 0}]}, {"team": [None]}, {"team": [{**FULL, "hpCur": 21, "nature": "", "moves": [1] * 5, "pp": [True]}]},
              {"team": [{**FULL, "nature": "\ud800", "ability": 1}]}, {"team": [], "room": 5}, {"team": [], "room": "C" * 32}, {"team": [], "x": "a" * 3100}, {"team": [], "x": "a" * 6450},
              {"team": [], "x": "a" * 6500}, {"team": [], "x": "é" * 3040}, {"group": "x", "nonce": "1" * 16}, {"group": "x"}, {"chat": []}]
    for role in (b"publish", b"watch"):
        for index, value in enumerate(values):
            wire = side.battle(3, link, role, GROUP)
            side.log.append(f"charge {role} {index} {str(value)[:60]}")
            side.look(wire, idle=0.15)
            side.look(wire.send(text(value)), idle=0.25)
            side.look(wire.send(text({"team": []})), idle=0.15)
            wire.link.close()
    for role in (b"publish", b"watch"):
        for data in (JPEG, JPEG[:-1], b"", b"RIFF", WEBP[:-1], WEBP, WEBP[:20] + b"\0" + WEBP[21:], b"a" * 98304, JPEG.replace(b"\x00\x90\x01\x00", b"\x05\xa1\x01\x00"),
                     JPEG.replace(b"\x00\x90\x01\x00", b"\x00\x0f\x01\x00")):
            wire = side.battle(3, link, role)
            side.look(wire, idle=0.15)
            side.look(wire.send(frame(0x82, data)), idle=0.25)
            wire.link.close()


@scene
def durees(side):
    link = side.friends(3, 4)
    wires = [side.raw(b""), side.raw(b"GET / HTTP/1.1\r\n"), side.open(3, link), side.battle(4, link, b"watch")]
    start = time.monotonic()

    def follow(wire):
        out = []
        while time.monotonic() - start < 34 and not wire.ended:
            out += [f"{round((time.monotonic() - start) / 2) * 2} s : {event}" for event in wire.read(0.2)]
        return out

    with ThreadPoolExecutor(4) as pool:
        for out in pool.map(follow, wires):
            side.log.append(" | ".join(out))


@scene
def suppression(side):
    link = side.friends(5, 6)
    a, b = side.start(5, link), side.start(6, link)
    up, down = side.start(5, link, b"publish"), side.start(6, link, b"watch")
    side.look(up)
    side.http(6, "delete_account")
    side.look(a, b)
    side.farewell(up, down)
    side.look(side.open(5, link), side.open(6, link))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("scenes", nargs="*", default=[])
    parser.add_argument("--detail", action="store_true")
    options = parser.parse_args()
    gaps = events = 0
    with tempfile.TemporaryDirectory(dir=ESSAI, ignore_cleanup_errors=True) as directory:
        duel = Duel(directory, stream=True)
        try:
            for name in options.scenes or SCENES:
                sides = [Side(duel, relay) for relay in duel.relays]
                with ThreadPoolExecutor(2) as pool:
                    list(pool.map(SCENES[name], sides))
                found = 0
                logs = [side.log for side in sides]
                for index, (left, right) in enumerate(zip(*logs)):
                    if options.detail:
                        print("   ", left[:400])
                    try:
                        duel.mirror.same(left, right, f"{name}, étape {index}, après {logs[0][index - 1][:200]}")
                    except Gap as gap:
                        found += 1
                        if found <= 12:
                            print("ÉCART", gap, flush=True)
                found += len(logs[0]) != len(logs[1])
                gaps += found
                events += len(logs[0])
                print(f"{name} : {len(logs[0])} étapes, {found} écarts", flush=True)
                for side in sides:
                    for wire in side.wires:
                        wire.link.close()
            duel.bases()
            print("bases identiques")
        finally:
            duel.close()
    print(f"ÉCARTS : {gaps} sur {events} étapes")
    return 1 if gaps else 0


if __name__ == "__main__":
    sys.exit(main())

import argparse
import base64
import hashlib
import json
import random
import re
import socket
import struct
import sys
import tempfile
import threading
import time
from pathlib import Path

from net_banc import Broken, Driver, Refused, Scripted

LINK = "a" * 32
PACKET = bytes(range(53))
READY = '{"ready": 1}'


def attempt(driver, op, **call):
    try:
        return "ok", driver(op, id=0, **call)
    except Refused as error:
        return "refus", str(error)
    except Broken:
        return "erreur", None


def both(drivers, work):
    out = [None, None]

    def run(at):
        try:
            out[at] = work(drivers[at])
        except Exception as error:
            out[at] = ("PANNE", repr(error)[:300])

    threads = [threading.Thread(target=run, args=(at,)) for at in range(2)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    return out


class Tally:
    def __init__(self):
        self.count, self.gaps, self.known = {}, 0, []

    def check(self, family, label, found, known=False):
        self.count[family] = self.count.get(family, 0) + 1
        if found[0] != found[1] or "PANNE" in str(found):
            if known and "PANNE" not in str(found):
                self.known.append(label)
                return
            self.gaps += 1
            if self.gaps <= 12:
                print("ÉCART", family, label, *(json.dumps(side, ensure_ascii=False)[:900] for side in found), sep="\n  ", flush=True)


def random_pose(rng, near=None):
    if rng.random() < 0.08:
        return None
    far = rng.random() < 0.1 or near is None
    span = 1 << 16
    pose = {"zone": near["zone"] if near and rng.random() < 0.93 else rng.randrange(4)}
    for axis in ("x", "height", "z"):
        pose[axis] = rng.randrange(-0x2000 << 16, 0x2000 << 16) if far else near[axis] + rng.choice([0, 0, span, -span, rng.randrange(-3 * span, 3 * span)])
    pose["facing"] = rng.randrange(4)
    if rng.random() < 0.8:
        pose["gait"] = rng.randrange(3)
    if rng.random() < 0.5:
        pose["cap"] = rng.randrange(6)
    return pose


def poses(drivers, tally, games):
    for game in range(games):
        rng = random.Random(f"poses {game}")
        steps, now, near = [("pose_reset", {})], 100.0, None
        for _ in range(120):
            now += rng.choice([0.0, 0.016, 0.03, 0.1, 0.25, 0.7, 2.5]) * rng.random()
            pose = random_pose(rng, near)
            near = pose or near
            steps.append(rng.choice([("pose_observe", {"pose": pose, "now": now}), ("pose_receive", {"pose": pose, "now": now}),
                                     ("pose_at", {"now": now}), ("pose_at", {"now": now}), ("pose_packet", {"now": now, "battle": rng.random() < 0.3})]))
        found = both(drivers, lambda driver: [attempt(driver, op, **call) for op, call in steps])
        for at, (op, call) in enumerate(steps):
            sides = [side[at] for side in found] if isinstance(found[0], list) and isinstance(found[1], list) else found
            tally.check("positions", (game, at, op, call), sides)
            if sides[0] != sides[1]:
                break


def teams(drivers, tally, count):
    rng = random.Random("équipes")
    odd = [None, True, False, 0, -1, 1.5, 1e300, "", "x", "é" * 40, [], [1], {}, 2**63, 70000]
    keys = ["id", "level", "shiny", "hpCur", "hpMax", "type1", "type2", "moves", "nature", "nickname", "item", "ability", "secret", "form", "gender"]
    for number in range(count):
        def mon():
            made = {"id": rng.randrange(1, 650), "level": rng.randrange(1, 101), "shiny": rng.random() < 0.5, "hpCur": rng.randrange(400),
                    "hpMax": rng.randrange(1, 400), "type1": "Eau", "type2": None, "moves": [rng.randrange(560) for _ in range(4)], "nature": "Timide", "secret": 5}
            for _ in range(rng.choice([0, 0, 1, 2])):
                made[rng.choice(keys)] = rng.choice(odd)
            return made if rng.random() < 0.95 else rng.choice(odd)
        snapshot = {"playerMons": [mon() for _ in range(rng.randrange(8))], "game": "EMERALD", "updated": 5}
        if rng.random() < 0.1:
            snapshot = rng.choice([None, {}, {"playerMons": rng.choice(odd)}])
        tally.check("équipes", snapshot, both(drivers, lambda driver: attempt(driver, "team", snapshot=snapshot)))


def frame(opcode, body, fin=True, mask=False, bits=0):
    head = bytes([(fin << 7) | bits | opcode])
    size = len(body)
    flag = mask << 7
    head += bytes([flag | size]) if size < 126 else bytes([flag | 126]) + struct.pack(">H", size) if size < 65536 else bytes([flag | 127]) + struct.pack(">Q", size)
    return head + (b"\0\0\0\0" if mask else b"") + body


def text(body):
    return frame(1, body.encode())


LATE = {}


class Flow:
    def __init__(self, handshake, script):
        self.handshake, self.script = handshake, script
        self.requests, self.sent, self.connections = [], b"", 0
        self.over = threading.Event()
        self.server = socket.create_server(("127.0.0.1", 0))
        self.port = self.server.getsockname()[1]
        self.url = f"http://127.0.0.1:{self.port}"
        threading.Thread(target=self.run, daemon=True).start()

    def run(self):
        while True:
            try:
                peer, _ = self.server.accept()
            except OSError:
                return
            self.connections += 1
            threading.Thread(target=self.serve, args=(peer, self.connections == 1), daemon=True).start()

    def serve(self, peer, first):
        with peer:
            try:
                peer.settimeout(6)
                data = b""
                while b"\r\n\r\n" not in data:
                    part = peer.recv(65536)
                    if not part:
                        return
                    data += part
                if not first:
                    peer.sendall(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                    return
                self.requests.append(data)
                key = re.search(rb"(?i)sec-websocket-key: *(\S+)", data)[1]
                accept = base64.b64encode(hashlib.sha1(key + b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest())
                for part in self.handshake(accept):
                    if part is None:
                        time.sleep(0.05)
                    else:
                        peer.sendall(part)
                threading.Thread(target=self.listen, args=(peer,), daemon=True).start()
                for part in self.script:
                    if part is None:
                        time.sleep(0.2)
                    else:
                        peer.sendall(part)
                if self.script and self.script[-1] == b"":
                    peer.shutdown(socket.SHUT_WR)
                time.sleep(1.2)
                end = time.monotonic() + 3
                while time.monotonic() < end and not self.over.wait(0.02) and not any(code == 136 for code, _ in self.frames()):
                    pass
            except OSError:
                pass
            finally:
                if first:
                    self.over.set()

    def listen(self, peer):
        try:
            while part := peer.recv(65536):
                self.sent += part
        except OSError:
            pass
        self.over.set()

    def ending(self, kind):
        begin = time.monotonic()
        early = any(code == 136 for code, _ in self.frames())
        while not self.over.is_set() and time.monotonic() - begin < 3 and not any(code == 136 for code, _ in self.frames()):
            time.sleep(0.001)
        sent = self.frames()
        if not early and any(code == 136 for code, _ in sent):
            LATE.setdefault(kind, []).append(time.monotonic() - begin)
        return sent

    def frames(self):
        out, data = [], self.sent
        while len(data) >= 6:
            size, at = data[1] & 127, 2
            if size == 126:
                size, at = struct.unpack(">H", data[2:4])[0], 4
            assert data[1] & 128, "trame du client non masquée"
            mask, body = data[at:at + 4], data[at + 4:at + 4 + size]
            out.append([data[0], bytes(b ^ mask[k % 4] for k, b in enumerate(body)).hex()])
            data = data[at + 4 + size:]
        return out

    def close(self):
        self.server.close()


def good(accept, extra=b""):
    return [b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: " + accept + b"\r\n" + extra + b"\r\n"]


HANDSHAKES = {
    "bonne": good,
    "minuscules": lambda accept: [good(accept)[0].replace(b"Upgrade: websocket", b"upgrade: WebSocket").replace(b"Connection", b"connection")],
    "en morceaux": lambda accept: [part for byte in range(0, len(good(accept)[0]), 40) for part in (good(accept)[0][byte:byte + 40], None)],
    "collée": lambda accept: [good(accept)[0] + text(READY)],
    "mauvaise clé": lambda accept: good(b"AAAAAAAAAAAAAAAAAAAAAAAAAAA="),
    "clé en double": lambda accept: good(accept, b"Sec-WebSocket-Accept: " + accept + b"\r\n"),
    "extension imposée": lambda accept: good(accept, b"Sec-WebSocket-Extensions: permessage-deflate\r\n"),
    "protocole imposé": lambda accept: good(accept, b"Sec-WebSocket-Protocol: autre\r\n"),
    "sans Upgrade": lambda accept: [good(accept)[0].replace(b"Upgrade: websocket\r\n", b"")],
    "sans Connection": lambda accept: [good(accept)[0].replace(b"Connection: Upgrade\r\n", b"")],
    "HTTP/1.0": lambda accept: [good(accept)[0].replace(b"HTTP/1.1", b"HTTP/1.0")],
    "statut 200": lambda accept: [b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"],
    "statut 401": lambda accept: [b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n"],
    "statut 302": lambda accept: [b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/\r\nContent-Length: 0\r\n\r\n"],
    "n'importe quoi": lambda accept: [bytes(range(256)) * 4 + b"\r\n\r\n"],
    "saut nu": lambda accept: [good(accept)[0].replace(b"\r\n", b"\n")],
    "tronquée": lambda accept: [good(accept)[0][:-20]],
    "ligne trop longue": lambda accept: good(accept, b"X-Long: " + b"a" * 9000 + b"\r\n"),
    "trop d'en-têtes": lambda accept: good(accept, b"".join(b"X-%d: a\r\n" % k for k in range(200))),
    "en-tête invalide": lambda accept: good(accept, b"X Y: a\r\n"),
    "vide": lambda accept: [],
}

STATUS = '{"candidates": [["1.2.3.4", 5000]], "direct": true}'
FRAMES = {
    "paquet et statut": [text(READY), None, frame(2, PACKET), text(STATUS)],
    "prêt vrai": [text('{"ready": true}'), None, frame(2, PACKET)],
    "prêt 1.0": [text('{"ready": 1.0}'), None, frame(2, PACKET)],
    "prêt 2": [text('{"ready": 2}'), None, frame(2, PACKET)],
    "prêt en plus": [text('{"ready": 1, "x": 0}'), None, frame(2, PACKET)],
    "prêt binaire": [frame(2, READY.encode()), None, frame(2, PACKET)],
    "prêt illisible": [text("{"), None, frame(2, PACKET)],
    "paquet court": [text(READY), None, frame(2, PACKET[:-1]), frame(2, b"")],
    "statut trop long": [text(READY), None, text('{"candidates": [1, 2, 3, 4], "direct": true}')],
    "statut direct 1": [text(READY), None, text('{"candidates": [], "direct": 1}')],
    "statut liste": [text(READY), None, text("[]"), text("5"), text("null"), None, frame(2, PACKET)],
    "statut candidats faux": [text(READY), None, text('{"candidates": 5, "direct": true}'), None, frame(2, PACKET)],
    "statut illisible": [text(READY), None, text("{x"), None, frame(2, PACKET)],
    "NaN": [text(READY), None, text('{"candidates": [NaN], "direct": false}')],
    "texte de 512": [text(READY), None, text(" " * (512 - len(STATUS)) + STATUS)],
    "texte de 513": [text(READY), None, text(" " * (513 - len(STATUS)) + STATUS), None, frame(2, PACKET)],
    "UTF-8 faux": [text(READY), None, frame(1, b"\xff\xfe"), None, frame(2, PACKET)],
    "masquée": [text(READY), None, frame(2, PACKET, mask=True), None, frame(2, PACKET)],
    "bits réservés": [text(READY), None, frame(2, PACKET, bits=0x40), None, frame(2, PACKET)],
    "code inconnu": [text(READY), None, frame(3, b"x"), None, frame(2, PACKET)],
    "suite sans début": [text(READY), None, frame(0, b"x"), None, frame(2, PACKET)],
    "fragments": [text(READY), None, frame(2, PACKET[:20], fin=False), frame(9, b"p"), frame(0, PACKET[20:])],
    "début dans un fragment": [text(READY), None, frame(2, PACKET[:20], fin=False), frame(2, PACKET), None, frame(2, PACKET)],
    "fragments de 513": [text(READY), None, frame(1, b" " * 300, fin=False), frame(0, b" " * 213), None, frame(2, PACKET)],
    "ping": [text(READY), None, frame(9, b"abc"), None, frame(2, PACKET)],
    "ping fragmenté": [text(READY), None, frame(9, b"abc", fin=False), None, frame(2, PACKET)],
    "ping trop long": [text(READY), None, frame(9, b"a" * 126), None, frame(2, PACKET)],
    "pong spontané": [text(READY), None, frame(10, b"abc"), None, frame(2, PACKET)],
    "fermeture 1000": [text(READY), None, frame(8, b"\x03\xe8fin")],
    "fermeture 4000": [text(READY), None, frame(8, b"\x0f\xa0")],
    "fermeture vide": [text(READY), None, frame(8, b"")],
    "fermeture d'un octet": [text(READY), None, frame(8, b"\x03")],
    "fermeture 999": [text(READY), None, frame(8, b"\x03\xe7")],
    "fermeture UTF-8 faux": [text(READY), None, frame(8, b"\x03\xe8\xff")],
    "trame tronquée": [text(READY), None, frame(2, PACKET)[:30], b""],
    "coupure nette": [text(READY), None, b""],
    "taille énorme": [text(READY), None, b"\x82\x7f\x7f\xff\xff\xff\xff\xff\xff\xff"],
    "taille négative": [text(READY), None, b"\x82\x7f\xff\xff\xff\xff\xff\xff\xff\xff"],
}


def profile(place, url):
    place.parent.mkdir(parents=True, exist_ok=True)
    place.write_text(json.dumps({"relay": url, "nickname": "N", "token": "t" * 43, "share": False, "registered": True}))


def requested(data):
    return re.sub(rb"(?i)(sec-websocket-key: )\S+", rb"\1CLE", re.sub(rb"127\.0\.0\.1:\d+", b"HOTE", data)).decode("latin-1")


def flows(folder, drivers, tally):
    cases = [("poignée", label, shake, [None, text(READY) if label != "collée" else None, None, frame(2, PACKET)]) for label, shake in HANDSHAKES.items()]
    cases += [("trames", label, good, script) for label, script in FRAMES.items()]
    for family, label, shake, script in cases:
        def work(driver):
            flow = Flow(shake, script)
            profile(folder / driver.kind / "p.json", flow.url)
            driver("new", id=0, res=str(folder))
            driver("stream_new", id=0, session=LINK)
            ever, packets, states, last = False, set(), [], False
            slow = 0
            for turn in range(75):
                begin = time.monotonic()
                found = driver("stream", id=0, candidates=[["9.8.7.6", 4321]], direct=False)
                slow = max(slow, time.monotonic() - begin)
                last = found["ready"]
                ever |= last
                if found["packet"]:
                    packets.add(found["packet"])
                if found["status"] is not None:
                    states.append(found["status"])
                time.sleep(0.015)
            driver("stream_close", id=0)
            sent = flow.ending(driver.kind)
            flow.close()
            return {"prêt": ever, "encore": last, "paquets": sorted(packets), "statuts": json.dumps(states), "envoyé": sent,
                    "demande": [requested(data) for data in flow.requests], "bloqué": slow > 1}
        tally.check(family, label, both(drivers, work))


def viewers(folder, drivers, tally):
    image = b"RIFF" + struct.pack("<I", 30) + b"WEBPVP8L" + struct.pack("<I", 18) + b"\x2f\x3f\xc0\x0f\x00" + bytes(13)
    cases = {
        "image": [text('{"ready": 1}'), None, frame(2, image)],
        "image courte": [text('{"ready": 1}'), None, frame(2, b"")],
        "image fausse": [text('{"ready": 1}'), None, frame(2, b"x" * 100)],
        "liste": [text('{"ready": 1}'), None, text("[]"), None, frame(2, image)],
        "nombre": [text('{"ready": 1}'), None, text("5"), None, frame(2, image)],
        "objet vide": [text('{"ready": 1}'), None, text("{}"), None, frame(2, image)],
        "illisible": [text('{"ready": 1}'), None, text("{"), None, frame(2, image)],
        "équipe fausse": [text('{"ready": 1}'), None, text('{"team": 5}'), None, frame(2, image)],
        "équipe hostile": [text('{"ready": 1}'), None, text('{"team": [5, null, {"id": "x"}]}'), None, frame(2, image)],
        "messages faux": [text('{"ready": 1}'), None, text('{"messages": 5}'), None, frame(2, image)],
        "fin": [text('{"ready": 1}'), None, text('{"ended": true}'), None],
        "prêt faux": [text('{"ready": 0}'), None, frame(2, image)],
        "masquée": [text('{"ready": 1}'), None, frame(2, image, mask=True)],
        "fermeture": [text('{"ready": 1}'), None, frame(8, b"\x03\xe8")],
        "coupure": [text('{"ready": 1}'), None, frame(2, image)[:9], b""],
        "UTF-8 faux": [text('{"ready": 1}'), None, frame(1, b"\xff")],
    }
    for label, script in cases.items():
        def work(driver):
            flow = Flow(good, script)
            profile(folder / driver.kind / "p.json", flow.url)
            driver("new", id=0, res=str(folder))
            driver("view_new", id=0, link=LINK)
            seen, seq = [], -1
            for _ in range(12):
                kind, value = attempt(driver, "view_pull", seq=seq)
                if kind == "ok":
                    seq = value["seq"]
                    value = [bool(value["frame"]), value["ended"]]
                if [kind, value] not in seen:
                    seen.append([kind, value])
                if kind != "ok" or value[1]:
                    break
            state = attempt(driver, "view_state")
            driver("view_close", id=0)
            sent = flow.ending(driver.kind)
            flow.close()
            return {"vu": seen, "envoyé": sent, "état": state, "demande": [requested(data) for data in flow.requests]}
        tally.check("visionneuse", label, both(drivers, work), known=label in ("liste", "nombre"))


class Stun:
    def __init__(self, answer):
        self.answer, self.requests = answer, []
        self.socket = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.socket.bind(("127.0.0.1", 0))
        self.port = self.socket.getsockname()[1]
        threading.Thread(target=self.run, daemon=True).start()

    def run(self):
        while True:
            try:
                data, source = self.socket.recvfrom(2048)
                self.requests.append((data, source[1]))
                for reply in self.answer(data):
                    self.socket.sendto(reply, source)
            except ConnectionResetError:
                continue
            except OSError:
                return


def mapped(data, address="8.7.6.5", port=45678, cut=0, head=b"\x01\x01", txid=None, before=b"", kind=0x20, family=1):
    key = 0x2112A442
    body = before + struct.pack(">HHBBHI", kind, 8, 0, family, port ^ key >> 16, struct.unpack(">I", socket.inet_aton(address))[0] ^ key)
    return (head + struct.pack(">H", len(body)) + data[4:8] + (txid or data[8:20]) + body)[:None if not cut else -cut]


def stuns(folder, drivers, tally):
    cases = {
        "bonne": lambda data: [mapped(data)],
        "muette": lambda data: [],
        "autre transaction": lambda data: [mapped(data, txid=b"x" * 12)],
        "tronquée": lambda data: [mapped(data, cut=3)],
        "erreur": lambda data: [mapped(data, head=b"\x01\x11")],
        "autre attribut avant": lambda data: [mapped(data, before=struct.pack(">HH", 0x8022, 5) + b"abcde\0\0\0")],
        "attribut trop long": lambda data: [mapped(data, before=struct.pack(">HH", 0x8022, 999) + b"abcd")],
        "attribut ancien": lambda data: [mapped(data, kind=1)],
        "IPv6": lambda data: [mapped(data, family=2)],
        "port réservé": lambda data: [mapped(data, port=80)],
        "adresse nulle": lambda data: [mapped(data, address="0.0.0.0")],
        "multidiffusion": lambda data: [mapped(data, address="224.1.2.3")],
        "déchets": lambda data: [b"", b"x", bytes(300), mapped(data)],
    }
    for label, answer in cases.items():
        def work(driver):
            stun = Stun(answer)
            relay = Scripted(lambda head, body: {"ok": True, "candidates": [], "direct": False, "packet": None})
            profile(folder / driver.kind / "p.json", relay.url)
            driver("new", id=0, res=str(folder))
            driver("move_new", id=0, session=LINK, host=True, udp=True, stream=False, stun=f"127.0.0.1:{stun.port}")
            for number in range(50):
                driver("move", id=0, sequence=number + 1, pose=None)
                time.sleep(0.02)
            driver("move_close", id=0)
            stun.socket.close()
            relay.close()
            asked = stun.requests
            sent = [json.loads(request.split(b"\r\n\r\n", 1)[1]) for request in relay.take()]
            local = asked[0][1] if asked else None
            candidates = [[address, "LOCAL" if port == local else port] for address, port in sent[-1]["candidates"]]
            return {"candidats": candidates, "direct": sent[-1]["direct"], "clés": sorted(sent[-1]), "demande": asked[0][0][:8].hex(), "taille": len(asked[0][0]),
                    "paquet": len(sent[-1]["packet"])}
        tally.check("STUN local", label, both(drivers, work))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--positions", type=int, default=300)
    parser.add_argument("--equipes", type=int, default=3000)
    options = parser.parse_args()
    tally = Tally()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        folder = Path(folder)
        drivers = [Driver(kind, {"PKLAB_SOCIAL_CONFIG": str(folder / kind / "p.json"), "PKLAB_SOCIAL_RELAY": "http://127.0.0.1:9"}) for kind in ("python", "rust")]
        tally.check("adresse", "locale", both(drivers, lambda driver: driver("address", id=0)))
        poses(drivers, tally, options.positions)
        teams(drivers, tally, options.equipes)
        flows(folder, drivers, tally)
        viewers(folder, drivers, tally)
        stuns(folder, drivers, tally)
        for driver in drivers:
            driver.close()
    print(tally.count)
    for kind, waits in LATE.items():
        print(f"fermeture arrivée après la demande, {kind} : {len(waits)} fois, max {1000 * max(waits):.0f} ms")
    print("écarts voulus :", tally.known)
    print(f"ÉCARTS : {tally.gaps} sur {sum(tally.count.values())} comparaisons")
    return bool(tally.gaps)


if __name__ == "__main__":
    sys.exit(main())

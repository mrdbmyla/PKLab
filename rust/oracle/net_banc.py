import collections
import ctypes
import json
import os
import socket
import sqlite3
import subprocess
import sys
import threading
import time
from pathlib import Path

from relay_banc import APP, PKMN, free_port

TARGET = Path(os.environ.get("CARGO_TARGET_DIR", PKMN / "_3dstest" / "rust_target" / "net"))
DRIVER = Path(os.environ.get("PKLAB_NET_BIN", TARGET / "debug" / "examples" / "net_essai.exe"))
PILOT = Path(__file__).with_name("net_pilote.py")

import garde
from net_pilote import Broken, Refused


class Driver:
    def __init__(self, kind="rust", env=None):
        self.kind = kind
        assert os.environ.get("HTTPS_PROXY") == "http://127.0.0.1:9", "garde réseau absente"
        chosen = {**os.environ, **(env or {})}.get("PKLAB_SOCIAL_RELAY")
        if chosen is not None:
            garde.relay(chosen)
        command = [str(DRIVER)] if kind == "rust" else [sys.executable, "-B", str(PILOT)]
        self.process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.PIPE, encoding="utf-8", env={**os.environ, **(env or {})})
        self.errors = []
        threading.Thread(target=lambda: self.errors.extend(self.process.stderr), daemon=True).start()
        self.lock = threading.Lock()

    def raw(self, op, **call):
        with self.lock:
            self.process.stdin.write(json.dumps({"op": op, **call}) + "\n")
            self.process.stdin.flush()
            line = self.process.stdout.readline()
        if not line:
            time.sleep(0.2)
            raise AssertionError(f"pilote {self.kind} mort : " + "".join(self.errors)[-3000:])
        return json.loads(line)

    def __call__(self, op, **call):
        answer = self.raw(op, **call)
        if "ok" in answer:
            return answer["ok"]
        if "refused" in answer:
            raise Refused(answer["refused"])
        raise Broken(answer["error"])

    def close(self):
        self.process.stdin.close()
        try:
            self.process.wait(10)
        except subprocess.TimeoutExpired:
            self.process.kill()
            raise


def Rust():
    return Driver("rust")


class Scripted:
    def __init__(self, answer):
        self.answer = answer
        self.requests = []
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
            threading.Thread(target=self.serve, args=(peer,), daemon=True).start()

    def serve(self, peer):
        with peer:
            peer.settimeout(5)
            data = b""
            try:
                while b"\r\n\r\n" not in data:
                    part = peer.recv(65536)
                    if not part:
                        return
                    data += part
                head, body = data.split(b"\r\n\r\n", 1)
                size = next(int(line.split(b":")[1]) for line in head.split(b"\r\n") if line.lower().startswith(b"content-length:"))
                while len(body) < size:
                    body += peer.recv(65536)
                self.requests.append(head + b"\r\n\r\n" + body)
                answer = self.answer(head, json.loads(body))
                if callable(answer):
                    answer(peer)
                    return
                if isinstance(answer, dict):
                    text = json.dumps(answer).encode()
                    answer = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: %d\r\n\r\n" % len(text) + text
                peer.sendall(answer)
            except OSError:
                pass

    def take(self):
        found, self.requests = self.requests, []
        return found

    def close(self):
        self.server.close()


class Probe:
    def __init__(self, folder, front=None):
        self.file, self.front = Path(folder) / "sonde.bin", front
        self.locks = []
        self.samples = collections.deque(maxlen=400)
        self.idle = self.times()
        threading.Thread(target=self.run, daemon=True).start()

    @staticmethod
    def times():
        spent = [ctypes.c_ulonglong() for _ in range(3)]
        ctypes.windll.kernel32.GetSystemTimes(*(ctypes.byref(value) for value in spent))
        return spent[0].value, spent[1].value + spent[2].value

    def run(self):
        while True:
            begin = time.monotonic()
            time.sleep(0.05)
            late = time.monotonic() - begin - 0.05
            begin = time.monotonic()
            try:
                with open(self.file, "wb") as file:
                    file.write(b"x" * 4096)
                    file.flush()
                    os.fsync(file.fileno())
            except OSError:
                return
            sync = time.monotonic() - begin
            idle = self.times()
            free = (idle[0] - self.idle[0]) / max(1, idle[1] - self.idle[1])
            self.idle = idle
            self.samples.append((time.monotonic(), late, sync, 1 - free))
            self.lock()

    def lock(self):
        now = time.monotonic()
        waiting = [note for note in tuple(self.front.trace) if "réponse" not in note and "finie" not in note and now - note["reçue"] > 1] if self.front else []
        if waiting:
            db = sqlite3.connect(self.front.relay.db, timeout=0, isolation_level=None)
            try:
                db.execute("BEGIN IMMEDIATE")
                db.execute("ROLLBACK")
                self.locks.append((now, "libre"))
            except sqlite3.OperationalError as error:
                self.locks.append((now, str(error)))
            finally:
                db.close()

    def since(self, begin):
        found = [sample for sample in tuple(self.samples) if sample[0] >= begin] or [(0, 0, 0, 0)]
        return (f"retard d'ordonnancement max {max(s[1] for s in found):.2f} s, fsync max {max(s[2] for s in found):.2f} s, "
                f"processeur moyen {100 * sum(s[3] for s in found) / len(found):.0f} %, "
                f"base pendant l'attente : {dict(collections.Counter(state for at, state in self.locks if at >= begin))}")


class Front:
    def __init__(self, relay, tls=None):
        self.relay, self.tls = relay, tls
        self.delay = 0
        self.down = False
        self.flows = True
        self.served = {"http": 0, "flux": 0}
        self.links = set()
        self.trace = collections.deque(maxlen=60)
        self.server = socket.create_server(("127.0.0.1", 0), backlog=64)
        self.port = self.server.getsockname()[1]
        self.second = socket.create_server(("::1", self.port), family=socket.AF_INET6, backlog=64)
        self.url = f"{'https' if tls else 'http'}://localhost:{self.port}"
        for server in (self.server, self.second):
            threading.Thread(target=self.run, args=(server,), daemon=True).start()

    def run(self, server):
        while True:
            try:
                peer, _ = server.accept()
            except OSError:
                return
            threading.Thread(target=self.serve, args=(peer,), daemon=True).start()

    def serve(self, peer):
        back = None
        note = {"reçue": time.monotonic()}
        try:
            if self.down:
                return
            peer.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            if self.tls:
                peer.settimeout(5)
                peer = self.tls.wrap_socket(peer, server_side=True)
            head = b""
            while b"\r\n" not in head:
                part = peer.recv(65536)
                if not part:
                    return
                head += part
            flow = head.startswith(b"GET /v1/coop-stream")
            if flow and not self.flows:
                peer.sendall(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                return
            self.served["flux" if flow else "http"] += 1
            if not flow:
                self.trace.append(note)
            note["lue"] = time.monotonic()
            time.sleep(self.delay)
            back = socket.create_connection(("127.0.0.1", self.relay.stream_port if flow else self.relay.port), 5)
            back.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            note["reliée"] = time.monotonic()
            peer.settimeout(None)
            back.settimeout(None)
            self.links.add((peer, back))
            back.sendall(head)
            other = threading.Thread(target=self.pump, args=(peer, back), daemon=True)
            other.start()
            self.pump(back, peer, note)
            note["finie"] = time.monotonic()
            other.join()
        except OSError:
            pass
        finally:
            self.links.discard((peer, back))
            for link in (peer, back):
                if link is not None:
                    link.close()

    @staticmethod
    def pump(source, target, note=None):
        try:
            while data := source.recv(65536):
                if note is not None and "réponse" not in note:
                    note["réponse"], note["début"] = time.monotonic(), data[:60].decode("latin-1").split("\r\n")[0]
                if note is not None and b'"ok": false' in data:
                    note["refus"] = data[-60:].decode("latin-1")
                target.sendall(data)
        except (OSError, ValueError):
            pass
        for link in (source, target):
            try:
                link.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def told(self, begin):
        out = []
        for note in tuple(self.trace):
            if note.get("finie", time.monotonic()) >= begin:
                out.append({key: round(value - begin, 2) if isinstance(value, float) else value for key, value in note.items()})
        return out

    def cut(self):
        for pair in tuple(self.links):
            for link in pair:
                try:
                    link.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass

    def close(self):
        self.server.close()
        self.second.close()
        self.cut()


__all__ = ["APP", "Broken", "Driver", "Front", "PKMN", "Probe", "Refused", "Rust", "Scripted", "free_port"]

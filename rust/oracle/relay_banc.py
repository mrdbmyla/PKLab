import http.client
import json
import os
import socket
import subprocess
import sys
import time
from pathlib import Path

sys.path.append(str(Path(__file__).with_name("relay_site")))
import garde

assert garde.watch
PKMN = Path(__file__).resolve().parents[2]
APP = PKMN / "app"
ESSAI = PKMN / "_3dstest" / "relay_essai"
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", PKMN / "_3dstest" / "rust_target" / "relay"))
BINARY = Path(os.environ.get("PKLAB_RELAY_BIN", TARGET / "debug" / "pklab-relay.exe"))
FORBIDDEN = {8731, 8732, 8790, 8791}


def free_port():
    while True:
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        if port not in FORBIDDEN:
            return port


class Relay:
    def __init__(self, kind, db, clock=None, stream=True):
        self.kind, self.db, self.clock, self.stream = kind, str(db), clock, stream
        self.process = None
        self.start()

    def start(self):
        self.port, self.stream_port = free_port(), free_port()
        command = [str(BINARY)] if self.kind == "rust" else [sys.executable, "-B", str(APP / "social_relay.py")]
        command += ["--db", self.db, "--port", str(self.port)]
        if self.stream:
            command += ["--stream-port", str(self.stream_port)]
        env = dict(os.environ, PYTHONIOENCODING="utf-8", PYTHONPATH=str(Path(__file__).with_name("relay_site")))
        for name in ("PKLAB_RELAY_CLOCK", "PKLAB_RELAY_MONOTONE"):
            env.pop(name, None)
        if self.clock:
            env["PKLAB_RELAY_CLOCK"] = str(self.clock)
            if not self.stream:
                env["PKLAB_RELAY_MONOTONE"] = "1"
        self.log = ESSAI / f"journal_{self.kind}_{self.port}.log"
        with open(self.log, "ab") as log:
            self.process = subprocess.Popen(command, env=env, stdout=log, stderr=log, cwd=ESSAI,
                                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        ports = [self.port, self.stream_port] if self.stream else [self.port]
        limit = time.monotonic() + 20
        while ports:
            if self.process.poll() is not None:
                raise RuntimeError(self.log.read_text("utf-8", "replace"))
            try:
                socket.create_connection(("127.0.0.1", ports[0]), 0.5).close()
                ports.pop(0)
            except OSError:
                if time.monotonic() > limit:
                    self.stop()
                    raise
                time.sleep(0.02)

    def stop(self):
        if self.process:
            self.process.kill()
            self.process.wait()
            self.process = None
            if self.log.exists() and not self.log.stat().st_size:
                self.log.unlink()

    def restart(self):
        self.stop()
        self.start()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.stop()

    def raw(self, data, end=True, wait=15):
        with socket.create_connection(("127.0.0.1", self.port), wait) as link:
            out = b""
            try:
                link.sendall(data)
                if end:
                    link.shutdown(socket.SHUT_WR)
                while chunk := link.recv(65536):
                    out += chunk
            except ConnectionError:
                pass
            return out

    def post(self, body, headers):
        link = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        try:
            link.request("POST", "/v1/social", body, headers)
            answer = link.getresponse()
            return answer.status, answer.read(), answer.getheaders()
        except (http.client.RemoteDisconnected, ConnectionError):
            return None, b"", []
        finally:
            link.close()

    def call(self, token, action, data, address=None):
        headers = {"Content-Type": "application/json", "Authorization": f"Bearer {token}"}
        if address:
            headers["X-Forwarded-For"] = address
        status, body, _ = self.post(json.dumps({**data, "action": action}).encode(), headers)
        return status, json.loads(body) if body else None


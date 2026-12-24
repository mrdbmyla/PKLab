import json
import os
import re
import socket
import sys
import tempfile
import threading
import time
from pathlib import Path

from net_banc import Broken, Driver, Refused

import asyncio
import garde

OUT = "192.0.2.1"


def ask(kind, folder, env):
    profile = folder / "profile.json"
    profile.write_text(json.dumps({"relay": "https://relais.invalid", "nickname": "N", "token": "a" * 43, "share": False, "registered": True}))
    driver = Driver(kind, {"PKLAB_SOCIAL_CONFIG": str(profile), **env})
    try:
        driver("new", id=0, res=str(folder))
        driver("request", id=0, data={"action": "sync"})
        return "ok"
    except Refused as error:
        return str(error)
    finally:
        driver.close()


def blocked(label, work):
    begin = time.monotonic()
    try:
        work()
    except (garde.Outside, Refused, Broken) as error:
        took = time.monotonic() - begin
        assert took < 1, (label, took)
        print(f"{label} : bloqué en {took:.2f} s, {type(error).__name__}")
        return
    raise AssertionError(f"{label} : non bloqué")


def python_ways():
    def tcp():
        with socket.socket() as link:
            link.connect((OUT, 443))

    def udp():
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as link:
            link.sendto(b"x", (OUT, 3478))

    async def stream():
        await asyncio.open_connection(OUT, 443)

    async def datagram():
        await asyncio.get_running_loop().create_datagram_endpoint(asyncio.DatagramProtocol, remote_addr=(OUT, 3478))

    blocked("Python TCP", tcp)
    blocked("Python UDP", udp)
    blocked("Python nom", lambda: socket.getaddrinfo("relais.invalid", 443))
    blocked("Python asyncio TCP", lambda: asyncio.run(stream()))
    blocked("Python asyncio UDP", lambda: asyncio.run(datagram()))
    for value in ("", "https://192.0.2.1", "http://exemple.org"):
        for kind in ("python", "rust"):
            blocked(f"banc {kind}, relais {value!r}", lambda: Driver(kind, {"PKLAB_SOCIAL_RELAY": value}))


def client_ways(kind, folder):
    profile = folder / "profile.json"
    profile.write_text(json.dumps({"relay": f"https://{OUT}", "nickname": "N", "token": "a" * 43, "share": False, "registered": True}))
    driver = Driver(kind, {"PKLAB_SOCIAL_CONFIG": str(profile), **({"NO_PROXY": "*"} if kind == "rust" else {})})

    def battle():
        driver("view_new", id=0, link="c" * 32)
        while not driver("view_pull", id=0, seq=-1)["ended"]:
            pass
        raise Refused("terminé")
    try:
        driver("new", id=0, res=str(folder))
        if kind == "rust":
            blocked(f"{kind} HTTPS sans mandataire", lambda: driver("request", id=0, data={"action": "sync"}))
        blocked(f"{kind} flux combat sans mandataire", battle)
    finally:
        driver.close()


def main():
    python_ways()
    seen = []
    proxy = socket.create_server(("127.0.0.1", 0))
    port = proxy.getsockname()[1]

    def serve():
        while True:
            try:
                peer, _ = proxy.accept()
            except OSError:
                return
            with peer:
                seen.append(peer.recv(4096))
                peer.sendall(b"HTTP/1.1 403 Forbidden\r\n\r\n")

    threading.Thread(target=serve, daemon=True).start()
    with tempfile.TemporaryDirectory() as folder:
        for kind in ("python", "rust"):
            client_ways(kind, Path(folder))
            dead = ask(kind, Path(folder), {})
            count = len(seen)
            env = {"HTTPS_PROXY": f"http://moi:mot%20clé@127.0.0.1:{port}"}
            live = ask(kind, Path(folder), env) if kind == "rust" else None
            assert dead == "unavailable" and live in (None, "unavailable"), (dead, live)
            print(kind, "garde active, mandataire vu :", seen[count:])
    proxy.close()
    line = re.match(rb"CONNECT relais.invalid:443 HTTP/1.1\r\n", seen[0])
    assert len(seen) == 1 and line and b"Proxy-Authorization: Basic " in seen[0]
    return 0


if __name__ == "__main__":
    assert os.environ["HTTPS_PROXY"] == "http://127.0.0.1:9"
    sys.exit(main())

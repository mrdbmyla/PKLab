import asyncio
import base64
import json
import threading
import time
from urllib.parse import urlsplit, urlunsplit
from uuid import uuid4

from websockets.exceptions import WebSocketException
from websockets.sync.client import connect

from coop_spectate_store import _jpeg_size_ok
from coop_stream import STREAM_PATH, duplex


VIDEO_LIMIT = 64 * 1024
VIDEO_EDGE = 768
VIDEO_INTERVAL = 1 / 12


def battle_connection(endpoint, token, link, role):
    url = urlsplit(endpoint)
    if url.scheme != "https" and not (url.scheme == "http" and url.hostname in ("127.0.0.1", "localhost", "::1")):
        raise ValueError("Insecure battle relay")
    address = urlunsplit(("wss" if url.scheme == "https" else "ws", url.netloc, STREAM_PATH, "", ""))
    headers = {"Authorization": f"Bearer {token}", "X-PKLab-Coop": link, "X-PKLab-Battle": role}
    return connect(address, additional_headers=headers, compression=None, open_timeout=3,
                   close_timeout=0.35, max_size=VIDEO_LIMIT, max_queue=2, proxy=None)


class BattleViewer:
    def __init__(self, connect_video, link):
        self.ready = threading.Condition()
        self.deadline = time.monotonic() + 2.5
        self.closed = False
        self.failed = False
        self.sharing = False
        self.seq = -1
        self.frame = None
        self.ticket = uuid4().hex
        self.worker = threading.Thread(target=self._receive, args=(connect_video, link),
                                       name="pklab-battle-viewer", daemon=True)
        self.worker.start()

    def watch(self, ticket, seq):
        with self.ready:
            self.deadline = time.monotonic() + 2.5
            self.ready.wait_for(lambda: self.closed or self.failed or self.sharing is False and self.seq >= 0
                                or self.frame is not None and (ticket != self.ticket or seq != self.seq), 0.3)
            if self.failed:
                raise OSError("Battle stream disconnected")
            result = {"sharing": self.sharing, "ticket": self.ticket, "seq": self.seq}
            if self.sharing and self.frame is not None and (ticket != self.ticket or seq != self.seq):
                result["frame"] = base64.b64encode(self.frame).decode("ascii")
            return result

    def close(self):
        with self.ready:
            self.closed = True
            self.frame = None
            self.sharing = False
            self.ready.notify_all()

    def _receive(self, connect_video, link):
        try:
            with connect_video(link, "watch") as socket:
                while True:
                    with self.ready:
                        if self.closed or time.monotonic() >= self.deadline:
                            return
                    try:
                        message = socket.recv(timeout=0.35)
                    except TimeoutError:
                        continue
                    with self.ready:
                        if isinstance(message, bytes):
                            if self.sharing:
                                self.seq += 1
                                self.frame = message
                        else:
                            self.sharing = json.loads(message)["sharing"]
                            if not self.sharing:
                                self.frame = None
                        self.ready.notify_all()
        except (OSError, ValueError, KeyError, WebSocketException):
            with self.ready:
                self.failed = True
                self.frame = None
                self.ready.notify_all()
        finally:
            self.close()


class VideoPeer:
    def __init__(self, socket):
        self.socket = socket
        self.wake = asyncio.Event()
        self.active = None
        self.frame = None
        self.closed = False

    def notify(self, active):
        if self.active != active:
            self.active = active
            if not active:
                self.frame = None
            self.wake.set()

    def close(self):
        self.closed = True
        self.wake.set()

    async def write(self, key):
        last_active = None
        while True:
            await self.wake.wait()
            self.wake.clear()
            if self.closed:
                return
            active, frame = self.active, self.frame
            self.frame = None
            if active != last_active:
                await asyncio.wait_for(self.socket.send(json.dumps({key: active})), 0.9)
                last_active = active
            if frame is not None:
                await asyncio.wait_for(self.socket.send(frame), 0.9)


class BattleRelay:
    def __init__(self):
        self.publishers = {}
        self.viewers = {}

    async def handle(self, socket, store, admissions, token, link, role):
        if role not in ("publish", "watch") or admissions.locked():
            await socket.close(1008, "Invalid battle role")
            return
        try:
            async with admissions:
                me, peer = await asyncio.to_thread(store.coop_pair, token, link)
        except (ValueError, OSError):
            await socket.close(1008, "Session unavailable")
            return
        publisher = role == "publish"
        key = link, me if publisher else peer
        own, other = (self.publishers, self.viewers) if publisher else (self.viewers, self.publishers)
        if len(own) >= 128 and key not in own:
            await socket.close(1013, "Battle relay busy")
            return
        stream = VideoPeer(socket)
        if key in own:
            own[key].close()
        own[key] = stream
        if counterpart := other.get(key):
            counterpart.notify(True)
        stream.notify(key in other)

        async def receive():
            check_at = time.monotonic() + 2
            sent_at = 0.0
            while True:
                try:
                    message = await asyncio.wait_for(socket.recv(), 1)
                except asyncio.TimeoutError:
                    message = None
                now = time.monotonic()
                if now >= check_at:
                    if admissions.locked():
                        return
                    async with admissions:
                        if await asyncio.to_thread(store.coop_pair, token, link) != (me, peer):
                            return
                    check_at = now + 2
                if message is None:
                    continue
                if not publisher or not isinstance(message, bytes) or len(message) > VIDEO_LIMIT:
                    await socket.close(1008, "Invalid video frame")
                    return
                if now - sent_at < VIDEO_INTERVAL * 0.85:
                    continue
                if not _jpeg_size_ok(message, VIDEO_EDGE):
                    await socket.close(1008, "Invalid video frame")
                    return
                sent_at = now
                if viewer := other.get(key):
                    viewer.frame = message
                    viewer.wake.set()

        try:
            await duplex(receive(), stream.write("watching" if publisher else "sharing"))
        except (WebSocketException, OSError, ValueError, asyncio.TimeoutError):
            pass
        finally:
            if own.get(key) is stream:
                del own[key]
                if counterpart := other.get(key):
                    counterpart.notify(False)

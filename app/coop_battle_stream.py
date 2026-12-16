import asyncio
import json
import threading
import time
from urllib.parse import urlsplit, urlunsplit

from websockets.exceptions import WebSocketException
from websockets.sync.client import connect

from coop_spectate_store import _jpeg_size_ok
from coop_stream import STREAM_PATH, duplex
from social_relay import pokemon


VIDEO_LIMIT = 96 * 1024
VIDEO_SIZE = (1920, 1080)
VIDEO_INTERVAL = 1 / 60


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
        self.link = link
        self.ready = threading.Condition()
        self.deadline = time.monotonic() + 2.5
        self.closed = False
        self.failed = False
        self.sharing = False
        self.seq = -1
        self.team = []
        self.frame = None
        self.worker = threading.Thread(target=self._receive, args=(connect_video, link),
                                       name="pklab-battle-viewer", daemon=True)
        self.worker.start()

    def pull(self, seq):
        with self.ready:
            self.deadline = time.monotonic() + 2.5
            self.ready.wait_for(lambda: self.closed or self.failed or not self.sharing and self.seq >= 0
                                or self.frame is not None and self.seq != seq, 0.35)
            if self.failed:
                raise ConnectionError("Battle stream disconnected")
            ended = self.closed or not self.sharing and self.seq >= 0
            return self.seq, self.frame if self.seq != seq and not ended else None, ended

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
                            status = json.loads(message)
                            if "team" in status:
                                self.team = status["team"]
                            else:
                                self.sharing = status["sharing"]
                                if not self.sharing:
                                    self.frame = None
                                    self.team = []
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
        self.team = None
        self.pending_team = None
        self.frame = None
        self.closed = False

    def notify(self, active):
        if self.active != active:
            self.active = active
            if not active:
                self.frame = None
            self.wake.set()

    def offer_team(self, team):
        self.pending_team = team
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
            if self.pending_team is not None:
                team, self.pending_team = self.pending_team, None
                await asyncio.wait_for(self.socket.send(json.dumps({"team": team})), 0.9)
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
            if not publisher and counterpart.team is not None:
                stream.offer_team(counterpart.team)
        stream.notify(key in other)

        async def receive():
            check_at = time.monotonic() + 2
            credits = 6.0
            next_team = 0.0
            last_frame = time.monotonic()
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
                if publisher and isinstance(message, str) and len(message) <= 1024:
                    if now >= next_team:
                        team = json.loads(message)["team"]
                        if not isinstance(team, list) or len(team) > 6:
                            raise ValueError("Invalid team")
                        stream.team = [pokemon(mon) for mon in team]
                        next_team = now + 0.45
                        if viewer := other.get(key):
                            viewer.offer_team(stream.team)
                    continue
                if not publisher or not isinstance(message, bytes) or len(message) > VIDEO_LIMIT:
                    await socket.close(1008, "Invalid video frame")
                    return
                credits = min(6.0, credits + (now - last_frame) * 64)
                last_frame = now
                if credits < 1:
                    continue
                credits -= 1
                if not _jpeg_size_ok(message, max(VIDEO_SIZE), VIDEO_SIZE[1]):
                    await socket.close(1008, "Invalid video frame")
                    return
                if viewer := other.get(key):
                    viewer.frame = message
                    viewer.wake.set()

        try:
            await duplex(receive(), stream.write("watching" if publisher else "sharing"))
        except (WebSocketException, OSError, ValueError, KeyError, TypeError, asyncio.TimeoutError):
            pass
        finally:
            if own.get(key) is stream:
                del own[key]
                if counterpart := other.get(key):
                    counterpart.notify(False)

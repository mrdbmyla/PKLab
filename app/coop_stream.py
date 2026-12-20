import asyncio
import json
import ssl
import threading
import time
from urllib.parse import urlsplit, urlunsplit

from websockets.asyncio.client import connect
from websockets.asyncio.server import serve
from websockets.exceptions import WebSocketException


class StreamConnect(connect):
    def process_redirect(self, exc):
        return exc


STREAM_PATH = "/v1/coop-stream"
PACKET_BYTES = 53


async def duplex(read, write):
    tasks = (asyncio.create_task(read), asyncio.create_task(write))
    try:
        done, _ = await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
        for task in done:
            task.result()
    finally:
        for task in tasks:
            task.cancel()
        await asyncio.gather(*tasks, return_exceptions=True)


class StreamPeer:
    def __init__(self, socket):
        self.socket = socket
        self.loop = asyncio.get_running_loop()
        self.thread = threading.get_ident()
        self.event = asyncio.Event()
        self.frame = self.status = self.last_status = None
        self.invalid = False

    def _wake(self, callback, *args):
        if threading.get_ident() == self.thread:
            callback(*args)
        elif not self.loop.is_closed():
            try:
                self.loop.call_soon_threadsafe(callback, *args)
            except RuntimeError:
                pass

    def offer(self, frame, candidates, direct):
        self._wake(self._offer, frame, (tuple(candidates), direct))

    def _offer(self, frame, status):
        if frame is not None:
            self.frame = frame
        if status != self.last_status:
            self.last_status = self.status = status
        if self.frame is not None or self.status is not None:
            self.event.set()

    def disconnect(self):
        self._wake(self._disconnect)

    def _disconnect(self):
        self.invalid = True
        self.event.set()

    async def write(self):
        while True:
            await self.event.wait()
            self.event.clear()
            if self.invalid:
                await self.socket.close(code=1008, reason="Session ended")
                return
            status, frame = self.status, self.frame
            self.status = self.frame = None
            if status is not None:
                candidates, direct = status
                await asyncio.wait_for(self.socket.send(json.dumps({"candidates": candidates, "direct": direct})), 1.5)
            if frame is not None:
                await asyncio.wait_for(self.socket.send(frame), 1.5)


async def stream_connection(socket, store, admissions, battles):
    if socket.request.path != STREAM_PATH:
        await socket.close(code=1008, reason="Unknown path")
        return
    tokens = socket.request.headers.get_all("Authorization")
    sessions = socket.request.headers.get_all("X-PKLab-Coop")
    if len(tokens) != 1 or len(sessions) != 1 or not tokens[0].startswith("Bearer "):
        await socket.close(code=1008, reason="Session required")
        return
    roles = socket.request.headers.get_all("X-PKLab-Battle")
    if roles:
        if len(roles) == 1:
            await battles.handle(socket, store, admissions, tokens[0][7:], sessions[0], roles[0])
        else:
            await socket.close(code=1008, reason="Invalid battle role")
        return
    if admissions.locked():
        await socket.close(code=1013, reason="Relay busy")
        return
    stream = StreamPeer(socket)
    session = sessions[0]
    try:
        async with admissions:
            pair = await asyncio.to_thread(store.subscribe_coop, tokens[0][7:], session, stream)
    except (ValueError, OSError):
        await socket.close(code=1008, reason="Session unavailable")
        return
    me, peer = pair
    broker = store.coop_packets

    async def read():
        candidates, direct = [], False
        credits = 24.0
        previous = time.monotonic()
        async for message in socket:
            now = time.monotonic()
            credits = min(24.0, credits + (now - previous) * 28) - 1
            previous = now
            if credits < 0:
                await socket.close(code=1008, reason="Rate limit")
                return
            try:
                if isinstance(message, bytes):
                    if len(message) != PACKET_BYTES:
                        raise ValueError("Invalid frame")
                    frame = message
                else:
                    candidates, direct = broker.status(json.loads(message))
                    frame = None
                broker.publish(session, me, peer, frame, candidates, direct, source=stream)
            except (ValueError, TypeError):
                await socket.close(code=1008, reason="Invalid frame")
                return

    try:
        await asyncio.wait_for(socket.send('{"ready":true}'), 1.5)
        await duplex(read(), stream.write())
    except (WebSocketException, OSError, asyncio.TimeoutError):
        pass
    finally:
        broker.unsubscribe(session, me, stream)


def stream_server(store, port):
    from coop_battle_stream import BattleRelay, VIDEO_LIMIT

    admissions = asyncio.Semaphore(32)
    battles = BattleRelay()
    loop = asyncio.get_running_loop()
    store.block_listener = lambda me, other, blocked: loop.call_soon_threadsafe(battles.blocks_changed, me, other, blocked)
    return serve(lambda socket: stream_connection(socket, store, admissions, battles), "127.0.0.1", port,
                 compression=None, max_size=VIDEO_LIMIT, max_queue=4, write_limit=2048,
                 open_timeout=4, close_timeout=1, ping_interval=20, ping_timeout=10)


class CoopStream:
    def __init__(self, endpoint, credential, session):
        url = urlsplit(endpoint)
        if url.scheme == "http" and url.hostname not in ("127.0.0.1", "localhost", "::1"):
            raise ValueError("Insecure co-op relay")
        self.url = urlunsplit(("wss" if url.scheme == "https" else "ws", url.netloc, STREAM_PATH, "", ""))
        self.headers = {"Authorization": f"Bearer {credential}", "X-PKLab-Coop": session}
        self.lock = threading.Lock()
        self.closed = threading.Event()
        self.ready = False
        self.incoming = self.remote_status = None
        self.latest = None
        self.generation = 0
        self.loop = self.task = self.wake = None
        self.thread = threading.Thread(target=self._run, name="pklab-coop-stream", daemon=True)

    def start(self):
        self.thread.start()

    def _signal(self, callback):
        if self.loop is not None:
            try:
                self.loop.call_soon_threadsafe(callback)
            except RuntimeError:
                pass

    def close(self):
        self.closed.set()
        if self.task is not None:
            self._signal(self.task.cancel)

    def exchange(self, packet, candidates, direct):
        with self.lock:
            self.latest = packet, (tuple(candidates), direct)
            self.generation += 1
            incoming, status, ready = self.incoming, self.remote_status, self.ready
            self.incoming = self.remote_status = None
        if self.wake is not None:
            self._signal(self.wake.set)
        return ready, incoming, status

    async def _read(self, socket):
        async for message in socket:
            if isinstance(message, bytes):
                if len(message) == PACKET_BYTES:
                    with self.lock:
                        self.incoming = message
            else:
                status = json.loads(message)
                if (isinstance(status, dict) and isinstance(status.get("candidates"), list)
                        and len(status["candidates"]) <= 3 and type(status.get("direct")) is bool):
                    with self.lock:
                        self.remote_status = status

    async def _write(self, socket):
        previous, status = 0, None
        self.wake.set()
        while True:
            await self.wake.wait()
            self.wake.clear()
            with self.lock:
                generation, sample = self.generation, self.latest
            if sample is None or generation == previous:
                continue
            previous = generation
            packet, current = sample
            if current != status:
                candidates, direct = current
                await asyncio.wait_for(socket.send(json.dumps({"candidates": candidates, "direct": direct})), 1.5)
                status = current
            if packet is not None:
                await asyncio.wait_for(socket.send(packet), 1.5)

    async def _main(self):
        self.loop = asyncio.get_running_loop()
        self.task = asyncio.current_task()
        self.wake = asyncio.Event()
        delay = 0.4
        tls = ssl.create_default_context() if self.url.startswith("wss:") else None
        while not self.closed.is_set():
            try:
                options = {"ssl": tls} if tls is not None else {}
                async with StreamConnect(self.url, additional_headers=self.headers, compression=None, open_timeout=3,
                                   close_timeout=1, max_size=512, max_queue=4, write_limit=2048, **options) as socket:
                    if json.loads(await asyncio.wait_for(socket.recv(), 3)) == {"ready": True}:
                        delay = 0.4
                        with self.lock:
                            self.ready = True
                        await duplex(self._read(socket), self._write(socket))
            except (OSError, ValueError, WebSocketException, asyncio.TimeoutError):
                pass
            finally:
                with self.lock:
                    self.ready = False
            await asyncio.sleep(delay)
            delay = min(delay * 2, 4)

    def _run(self):
        try:
            asyncio.run(self._main())
        except asyncio.CancelledError:
            pass

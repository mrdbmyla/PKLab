import json
import secrets
from collections import deque
from pathlib import Path
import tomllib
import ctypes
from io import BytesIO
import struct
import threading
import time

from PIL import Image, features

from websockets.exceptions import WebSocketException

from bw2_coop_nameplate import upper_screen
from coop_battle_stream import BattleViewer, VIDEO_INTERVAL, VIDEO_LIMIT, VIDEO_SIZE
from social_relay import SocialError, text


def battle_crop(size, viewport, settings):
    offset_x, offset_y, width, height = viewport
    screen = upper_screen(width, height, {**settings, "ScreenSwap": False})
    if screen is None:
        return None
    x, y, screen_w, screen_h = screen
    gap = max(0, min(256, int(settings.get("ScreenGap", 0)))) * screen_w / 256
    if settings.get("ScreenSizing", 0) != 4:
        if settings.get("ScreenLayout", 0) == 2:
            screen_w = screen_w * 2 + gap
        else:
            screen_h = screen_h * 2 + gap
    left, top = round(offset_x + x), round(offset_y + y)
    right, bottom = round(offset_x + x + screen_w), round(offset_y + y + screen_h)
    if 0 <= left < right <= size[0] and 0 <= top < bottom <= size[1]:
        return left, top, right, bottom
    return None


class BattleWindowCapture:
    def __init__(self, emulator, window, pid):
        self.settings_path = Path(emulator).with_name("melonDS.toml")
        self.next_read = 0.0
        self.settings = None
        self.window, self.pid = window, pid

    def __call__(self):
        import win32gui
        import win32ui

        now = time.monotonic()
        if now >= self.next_read:
            self.next_read = now + 1
            try:
                with self.settings_path.open("rb") as file:
                    self.settings = tomllib.load(file).get("Instance0", {}).get("Window0", {})
            except (OSError, ValueError):
                self.settings = None
        try:
            return capture_battle_window(self.window(), self.pid, self.settings)
        except (win32gui.error, win32ui.error):
            return None


def capture_battle_window(hwnd, pid, settings=None):
    import win32gui
    import win32process
    import win32ui

    if (not hwnd or not win32gui.IsWindow(hwnd) or not win32gui.IsWindowVisible(hwnd)
            or win32gui.IsIconic(win32gui.GetAncestor(hwnd, 2))
            or win32process.GetWindowThreadProcessId(hwnd)[1] != pid):
        return None
    _, _, width, height = win32gui.GetClientRect(hwnd)
    if min(width, height) < 64 or width * height > 8_000_000:
        return None
    user32 = ctypes.WinDLL("user32")
    gdi32 = ctypes.WinDLL("gdi32")
    pointer, number = ctypes.c_void_p, ctypes.c_uint
    user32.PrintWindow.argtypes = pointer, pointer, number
    user32.PrintWindow.restype = ctypes.c_int
    gdi32.GetDIBits.argtypes = pointer, pointer, number, number, pointer, pointer, number
    gdi32.GetDIBits.restype = ctypes.c_int
    source = win32gui.GetDC(hwnd)
    if not source:
        return None
    target = selected = None
    try:
        display = win32ui.CreateDCFromHandle(source)
        target = display.CreateCompatibleDC()
        bitmap = win32ui.CreateBitmap()
        bitmap.CreateCompatibleBitmap(display, width, height)
        selected = target.SelectObject(bitmap)
        painted = user32.PrintWindow(hwnd, target.GetSafeHdc(), 3)
        target.SelectObject(selected)
        selected = None
        if not painted:
            return None
        header = ctypes.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, 0, 0, 0, 0, 0))
        data = ctypes.create_string_buffer(width * height * 4)
        if gdi32.GetDIBits(source, bitmap.GetHandle(), 0, height, data, header, 0) != height:
            return None
        image = Image.frombytes("RGB", (width, height), data.raw, "raw", "BGRX")
        if settings is not None:
            viewport = (0, 0, width, height)
            origin_x, origin_y = win32gui.ClientToScreen(hwnd, (0, 0))
            def screen_child(child, _):
                nonlocal viewport
                if win32gui.GetParent(child) != hwnd or not win32gui.IsWindowVisible(child):
                    return True
                _, _, w, h = win32gui.GetClientRect(child)
                if win32gui.GetClassName(child).startswith("Qt") and w >= width * 0.8 and h >= height * 0.8:
                    x, y = win32gui.ClientToScreen(child, (0, 0))
                    viewport = (x - origin_x, y - origin_y, w, h)
                return True
            win32gui.EnumChildWindows(hwnd, screen_child, None)
            if box := battle_crop(image.size, viewport, settings):
                image = image.crop(box)
        return image
    finally:
        if target is not None:
            if selected is not None:
                target.SelectObject(selected)
            target.DeleteDC()
        win32gui.ReleaseDC(hwnd, source)


HAS_WEBP = features.check("webp")
JPEG_SETTINGS = ((95, 0), (87, 0), (80, 2), (65, 2), (45, 2))


def battle_jpeg(image, lossless=False, hint=None):
    if image is None:
        return None
    image.thumbnail(VIDEO_SIZE, Image.Resampling.NEAREST)
    if all(high - low < 6 for low, high in image.getextrema()):
        return None
    for bounds in (VIDEO_SIZE, (1920, 1080), (1280, 720), (768, 512)):
        image.thumbnail(bounds, Image.Resampling.NEAREST)
        if lossless and HAS_WEBP:
            output = BytesIO()
            image.save(output, "WEBP", lossless=True, method=0, quality=75)
            if output.tell() <= VIDEO_LIMIT:
                return output.getvalue()
        start = hint.get("index", 0) if hint and bounds == VIDEO_SIZE else 0
        for index in range(start, len(JPEG_SETTINGS)):
            quality, subsampling = JPEG_SETTINGS[index]
            output = BytesIO()
            image.save(output, "JPEG", quality=quality, subsampling=subsampling)
            if output.tell() <= VIDEO_LIMIT:
                if hint is not None:
                    hint["index"] = index
                return output.getvalue()
    return None


class BattleSpectator:
    def __init__(self, process, session, direct, client, battle, capture, team=tuple, fighting=None):
        self.process, self.session, self.direct, self.client = process, session, direct, client
        self.battle, self.capture, self.team = battle, capture, team
        self.fighting = fighting or battle
        self.publishers = {}
        self.room_marker = None
        self.room_id = None
        self.viewer = None
        self.viewer_order = 0
        self.viewer_lock = threading.Lock()
        self.live_battles = ()
        self.live_players = ()
        self.pending_notices = {}
        self.closed = False
        self.frames = threading.Condition()
        self.room_messages = []
        self.room_channels = set()
        self.room_outbox = deque()
        self.room_results = {}
        self.capture_worker = None
        self.receivers = set()
        self.lossless_receivers = set()
        self.notices = deque(maxlen=8)
        self.latest = None
        self.sequence = 0
        self.next_sync = 0.0

    def sync(self, now, marker):
        if self.closed or now < self.next_sync:
            return
        self.next_sync = now + 0.5
        self.publishers = {link: worker for link, worker in self.publishers.items() if worker.is_alive()}
        if marker is None:
            return
        if self.capture_worker is None or not self.capture_worker.is_alive():
            self.capture_worker = threading.Thread(target=self._capture_frames, args=(marker,),
                                                   name="pklab-battle-capture", daemon=True)
            self.capture_worker.start()
        if marker is not self.room_marker:
            with self.frames:
                self.room_marker = marker
                self.room_id = secrets.token_hex(16)
                self.room_messages = []
                self.room_channels.clear()
                self.room_outbox.clear()
                self.frames.notify_all()
        for peer, (link, channel) in tuple(self.direct.links.items()):
            if link not in self.publishers and self._watched(channel):
                worker = threading.Thread(target=self._publish, args=(peer, link, marker, self.room_id),
                                          name="pklab-battle-share", daemon=True)
                self.publishers[link] = worker
                worker.start()

    @staticmethod
    def _watched(channel):
        watched = getattr(channel, "is_watched", None)
        return watched is None or watched()

    def watched_peer(self):
        viewer = self.viewer
        if viewer is None or viewer.closed:
            return None
        return next((peer for peer, (link, _) in tuple(self.direct.links.items()) if link == viewer.link), None)

    def close(self):
        self.closed = True
        with self.frames:
            self.frames.notify_all()
        with self.viewer_lock:
            if self.viewer is not None:
                self.viewer.close()
                self.viewer = None

    def room_chat_available(self):
        return bool(self.room_channels)

    def room_chat(self, body=None):
        if body is not None:
            body = text(body, 500)
        with self.frames:
            room_id = self.room_id
            if self.closed or not self.room_channels or self.battle() is not self.room_marker:
                raise SocialError("battle_group_unavailable")
            if body is not None:
                nonce = secrets.token_hex(8)
                self.room_results[nonce] = None
                self.room_outbox.append((nonce, body))
                self.frames.notify_all()
                self.frames.wait_for(lambda: self.closed or self.room_id != room_id or
                                     self.room_results[nonce] is not None, 2.5)
                result = self.room_results.pop(nonce)
                if result != "sent":
                    raise SocialError(result or "battle_group_unavailable")
            return {"messages": self.room_messages}

    def notify_watched_player(self, link, identifier):
        with self.viewer_lock:
            if self.viewer is not None and not self.viewer.closed and self.viewer.link == link:
                self.viewer.notify_chat(identifier)
            else:
                messages = self.pending_notices.setdefault(link, deque(maxlen=8))
                messages.append((time.monotonic(), identifier))

    def open_viewer(self, peer, order=None):
        row = self.direct.links.get(peer) if isinstance(peer, str) else None
        with self.viewer_lock:
            if self.closed or row is None:
                raise SocialError("spectate_unavailable")
            if type(order) is int:
                if order <= self.viewer_order:
                    raise SocialError("spectate_unavailable")
                self.viewer_order = order
            if self.viewer is not None:
                self.viewer.close()
            self.viewer = BattleViewer(self.client.coop_battle_connection, row[0])
            now = time.monotonic()
            for queued_at, identifier in self.pending_notices.pop(row[0], ()):
                if now - queued_at < 10:
                    self.viewer.notify_chat(identifier)
            return self.viewer

    def _active(self, peer, link, marker):
        row = self.direct.links.get(peer)
        return (not self.closed and row is not None and row[0] == link and self.battle() is marker
                and self._watched(row[1]))

    def _capture_frames(self, marker):
        deadline = 0.0
        hint = {}
        previous = None
        try:
            while not self.closed and self.battle() is marker:
                with self.frames:
                    if not self.receivers:
                        self.latest = None
                        previous = None
                        hint.clear()
                        self.frames.wait(0.2)
                        continue
                    lossless = self.receivers == self.lossless_receivers
                now = time.perf_counter()
                if deadline > now:
                    time.sleep(deadline - now)
                if self.closed or self.battle() is not marker:
                    return
                started = time.perf_counter()
                frame = battle_jpeg(self.capture(), lossless, hint)
                with self.frames:
                    if frame is not None and frame != previous and self.receivers:
                        self.sequence += 1
                        self.latest = marker, self.sequence, frame
                        self.frames.notify_all()
                        previous = frame
                deadline = started + VIDEO_INTERVAL
        finally:
            with self.frames:
                self.latest = None
                self.frames.notify_all()

    def _publish(self, peer, link, marker, room_id):
        watching, lossless, sequence = False, False, -1
        previous_team, next_team = None, 0.0
        try:
            with self.client.coop_battle_connection(link, "publish") as socket:
                socket.send(json.dumps({"team": self.team(), "room": room_id}))
                while self._active(peer, link, marker):
                    try:
                        status = json.loads(socket.recv(timeout=0 if watching else 0.2))
                        if message := status.get("message"):
                            self.notices.append({**message, "peer": peer})
                        elif "battle_chat" in status:
                            messages = status["battle_chat"]
                            with self.frames:
                                if status.get("room") == self.room_id == room_id:
                                    self.room_channels.add(link)
                                    if (messages[-1]["id"] if messages else 0) >= (
                                            self.room_messages[-1]["id"] if self.room_messages else 0):
                                        self.room_messages = messages
                        elif "battle_ack" in status:
                            with self.frames:
                                nonce = status["battle_ack"]
                                if room_id == self.room_id and nonce in self.room_results:
                                    self.room_results[nonce] = status["result"]
                                    self.frames.notify_all()
                        elif "watching" in status:
                            watching = status["watching"]
                            lossless = status.get("lossless") is True
                            with self.frames:
                                if watching:
                                    self.receivers.add(link)
                                    sequence = -1
                                else:
                                    self.receivers.discard(link)
                                if watching and lossless:
                                    self.lossless_receivers.add(link)
                                else:
                                    self.lossless_receivers.discard(link)
                                self.frames.notify_all()
                    except TimeoutError:
                        pass
                    with self.frames:
                        outgoing = []
                        if room_id == self.room_id and link in self.room_channels:
                            outgoing = [(nonce, body) for nonce, body in self.room_outbox if nonce in self.room_results]
                            self.room_outbox.clear()
                    for nonce, body in outgoing:
                        socket.send(json.dumps({"group": body, "room": room_id, "nonce": nonce}))
                    if not watching:
                        continue
                    now = time.monotonic()
                    if now >= next_team:
                        team = self.team()
                        if team != previous_team:
                            socket.send(json.dumps({"team": team}))
                            previous_team = team
                        next_team = now + 0.55
                    with self.frames:
                        self.frames.wait_for(lambda: self.closed or
                                             (bool(self.room_outbox) and link in self.room_channels) or
                                             self.latest is not None and self.latest[1] != sequence, 0.05)
                        latest = self.latest
                    if latest is not None and latest[0] is marker and latest[1] != sequence and self._active(peer, link, marker):
                        _, sequence, frame = latest
                        if lossless or frame[:4] != b"RIFF":
                            socket.send(frame)
        except (KeyError, OSError, ValueError, RuntimeError, WebSocketException):
            pass
        finally:
            with self.frames:
                self.receivers.discard(link)
                self.lossless_receivers.discard(link)
                if room_id == self.room_id:
                    self.room_channels.discard(link)
                self.frames.notify_all()

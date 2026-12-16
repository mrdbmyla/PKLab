import json
import ctypes
from io import BytesIO
import struct
import threading
import time

from PIL import Image

from websockets.exceptions import WebSocketException

from coop_battle_stream import BattleViewer, VIDEO_INTERVAL, VIDEO_LIMIT, VIDEO_SIZE
from social_relay import SocialError


def capture_battle_window(hwnd, pid):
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
        return Image.frombytes("RGB", (width, height), data.raw, "raw", "BGRX")
    finally:
        if target is not None:
            if selected is not None:
                target.SelectObject(selected)
            target.DeleteDC()
        win32gui.ReleaseDC(hwnd, source)


def battle_jpeg(image):
    if image is None:
        return None
    image.thumbnail(VIDEO_SIZE, Image.Resampling.NEAREST)
    if all(high - low < 6 for low, high in image.getextrema()):
        return None
    for bounds in (VIDEO_SIZE, (1280, 720), (768, 512)):
        image.thumbnail(bounds, Image.Resampling.NEAREST)
        for quality, subsampling in ((88, 0), (79, 2), (62, 2), (43, 2)):
            output = BytesIO()
            image.save(output, "JPEG", quality=quality, subsampling=subsampling)
            if output.tell() <= VIDEO_LIMIT:
                return output.getvalue()
    return None


class BattleSpectator:
    def __init__(self, process, session, direct, client, battle, capture, team=tuple):
        self.process, self.session, self.direct, self.client = process, session, direct, client
        self.battle, self.capture, self.team = battle, capture, team
        self.publishers = {}
        self.viewer = None
        self.viewer_lock = threading.Lock()
        self.closed = False
        self.frames = threading.Condition()
        self.capture_worker = None
        self.receivers = set()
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
        for peer, (link, _) in tuple(self.direct.links.items()):
            if link not in self.publishers:
                worker = threading.Thread(target=self._publish, args=(peer, link, marker),
                                          name="pklab-battle-share", daemon=True)
                self.publishers[link] = worker
                worker.start()

    def close(self):
        self.closed = True
        with self.frames:
            self.frames.notify_all()
        with self.viewer_lock:
            if self.viewer is not None:
                self.viewer.close()
                self.viewer = None

    def open_viewer(self, peer):
        row = self.direct.links.get(peer) if isinstance(peer, str) else None
        with self.viewer_lock:
            if self.closed or row is None:
                raise SocialError("spectate_unavailable")
            if self.viewer is not None:
                self.viewer.close()
            self.viewer = BattleViewer(self.client.coop_battle_connection, row[0])
            return self.viewer

    def _active(self, peer, link, marker):
        row = self.direct.links.get(peer)
        return not self.closed and row is not None and row[0] == link and self.battle() is marker

    def _capture_frames(self, marker):
        deadline = 0.0
        previous = None
        try:
            while not self.closed and self.battle() is marker:
                with self.frames:
                    if not self.receivers:
                        self.latest = None
                        previous, deadline = None, 0.0
                        self.frames.wait(0.2)
                        continue
                now = time.perf_counter()
                if deadline > now:
                    time.sleep(deadline - now)
                if self.closed or self.battle() is not marker:
                    return
                started = time.perf_counter()
                frame = battle_jpeg(self.capture())
                with self.frames:
                    if frame is not None and frame != previous and self.receivers:
                        self.sequence += 1
                        self.latest = marker, self.sequence, frame
                        self.frames.notify_all()
                        previous = frame
                deadline = max(deadline + VIDEO_INTERVAL, started + VIDEO_INTERVAL * 0.7)
        finally:
            with self.frames:
                self.latest = None
                self.frames.notify_all()

    def _publish(self, peer, link, marker):
        watching, sequence = False, -1
        previous_team, next_team = None, 0.0
        try:
            with self.client.coop_battle_connection(link, "publish") as socket:
                while self._active(peer, link, marker):
                    try:
                        watching = json.loads(socket.recv(timeout=0 if watching else 0.2))["watching"]
                        with self.frames:
                            if watching:
                                self.receivers.add(link)
                                sequence = -1
                            else:
                                self.receivers.discard(link)
                            self.frames.notify_all()
                    except TimeoutError:
                        pass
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
                                             self.latest is not None and self.latest[1] != sequence, 0.05)
                        latest = self.latest
                    if latest is not None and latest[0] is marker and latest[1] != sequence and self._active(peer, link, marker):
                        _, sequence, frame = latest
                        socket.send(frame)
        except (KeyError, OSError, ValueError, RuntimeError, WebSocketException):
            pass
        finally:
            with self.frames:
                self.receivers.discard(link)
                self.frames.notify_all()

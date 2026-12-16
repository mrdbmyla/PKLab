import json
import ctypes
from io import BytesIO
import struct
import threading
import time

from PIL import Image

from websockets.exceptions import WebSocketException

from coop_battle_stream import BattleViewer, VIDEO_EDGE, VIDEO_INTERVAL, VIDEO_LIMIT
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
    image.thumbnail((VIDEO_EDGE, VIDEO_EDGE), Image.Resampling.NEAREST)
    if all(high - low < 6 for low, high in image.getextrema()):
        return None
    for quality, subsampling in ((89, 0), (82, 0), (80, 2), (70, 2), (58, 2), (44, 2), (32, 2)):
        output = BytesIO()
        image.save(output, "JPEG", quality=quality, subsampling=subsampling)
        if output.tell() <= VIDEO_LIMIT:
            return output.getvalue()
    return None


class BattleSpectator:
    def __init__(self, process, session, direct, client, battle, capture):
        self.process, self.session, self.direct, self.client = process, session, direct, client
        self.battle, self.capture = battle, capture
        self.publishers = {}
        self.viewer = None
        self.viewer_lock = threading.Lock()
        self.closed = False
        self.frame_lock = threading.Lock()
        self.cached_frame = self.frame_marker = None
        self.next_frame = 0.0
        self.next_sync = 0.0

    def sync(self, now, marker):
        if self.closed or now < self.next_sync:
            return
        self.next_sync = now + 0.5
        self.publishers = {link: worker for link, worker in self.publishers.items() if worker.is_alive()}
        if marker is None:
            return
        for peer, (link, _) in tuple(self.direct.links.items()):
            if link not in self.publishers:
                worker = threading.Thread(target=self._publish, args=(peer, link, marker),
                                          name="pklab-battle-share", daemon=True)
                self.publishers[link] = worker
                worker.start()

    def close(self):
        self.closed = True
        self.unwatch()

    def unwatch(self, peer=None):
        row = self.direct.links.get(peer) if isinstance(peer, str) else None
        with self.viewer_lock:
            if self.viewer and (peer is None or row and self.viewer[0] == row[0]):
                self.viewer[1].close()
                self.viewer = None

    def watch(self, peer, ticket=None, seq=None):
        row = self.direct.links.get(peer) if isinstance(peer, str) else None
        with self.viewer_lock:
            if self.closed or row is None:
                raise SocialError("spectate_unavailable")
            link = row[0]
            if self.viewer and self.viewer[0] != link:
                self.viewer[1].close()
                self.viewer = None
            if self.viewer is None or (self.viewer[1].closed and not self.viewer[1].failed):
                self.viewer = link, BattleViewer(self.client.coop_battle_connection, link)
            viewer = self.viewer[1]
        try:
            return viewer.watch(ticket, seq)
        except OSError as error:
            raise SocialError("spectate_unavailable") from error

    def _active(self, peer, link, marker):
        row = self.direct.links.get(peer)
        return not self.closed and row is not None and row[0] == link and self.battle() is marker

    def _frame(self, marker):
        with self.frame_lock:
            now = time.monotonic()
            if self.frame_marker is not marker or now >= self.next_frame:
                self.cached_frame = battle_jpeg(self.capture()) if self.battle() is marker and not self.closed else None
                self.frame_marker = marker
                self.next_frame = now + VIDEO_INTERVAL * 0.72
            return self.cached_frame

    def _publish(self, peer, link, marker):
        watching, previous = False, None
        try:
            with self.client.coop_battle_connection(link, "publish") as socket:
                while self._active(peer, link, marker):
                    started = time.monotonic()
                    try:
                        watching = json.loads(socket.recv(timeout=0 if watching else 0.2))["watching"]
                        previous = None
                    except TimeoutError:
                        pass
                    if watching and self._active(peer, link, marker):
                        frame = self._frame(marker)
                        if frame is not None and frame != previous and self._active(peer, link, marker):
                            socket.send(frame)
                            previous = frame
                        time.sleep(max(0, VIDEO_INTERVAL - (time.monotonic() - started)))
        except (KeyError, OSError, ValueError, RuntimeError, WebSocketException):
            pass

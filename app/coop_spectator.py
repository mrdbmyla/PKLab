import base64
import ctypes
from io import BytesIO
import struct
import threading
import time
from uuid import uuid4

from PIL import Image

from coop_spectate_store import MAX_FRAME
from social_relay import SocialError


FRAME_INTERVAL = 0.21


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
    if image is None or all(high - low < 6 for low, high in image.getextrema()):
        return None
    image.thumbnail((384, 384), Image.Resampling.BOX)
    for quality in (67, 55, 43, 31):
        output = BytesIO()
        image.save(output, "JPEG", quality=quality)
        if output.tell() <= MAX_FRAME:
            return base64.b64encode(output.getvalue()).decode("ascii")
    return None


class BattleSpectator:
    def __init__(self, process, session, direct, client, battle, capture):
        self.process, self.session, self.direct, self.client = process, session, direct, client
        self.battle, self.capture = battle, capture
        self.publishers = {}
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

    def watch(self, peer, ticket=None, seq=None):
        row = self.direct.links.get(peer) if isinstance(peer, str) else None
        if self.closed or row is None:
            raise SocialError("spectate_unavailable")
        return self.client.coop_spectate(row[0], "watch", ticket=ticket, seq=seq)

    def _active(self, peer, link, marker):
        row = self.direct.links.get(peer)
        return not self.closed and row is not None and row[0] == link and self.battle() is marker

    def _frame(self, marker):
        with self.frame_lock:
            now = time.monotonic()
            if self.frame_marker is not marker or now >= self.next_frame:
                self.cached_frame = battle_jpeg(self.capture()) if self.battle() is marker and not self.closed else None
                self.frame_marker = marker
                self.next_frame = now + FRAME_INTERVAL
            return self.cached_frame

    def _publish(self, peer, link, marker):
        ticket = uuid4().hex
        seq, watching = 0, False
        try:
            while self._active(peer, link, marker):
                frame = self._frame(marker) if watching else None
                if not self._active(peer, link, marker):
                    break
                if frame is None:
                    result = self.client.coop_spectate(link, "offer", ticket=ticket)
                else:
                    result = self.client.coop_spectate(link, "frame", ticket=ticket, frame=frame, seq=seq)
                    seq += 1
                watching = result["watching"]
                time.sleep(FRAME_INTERVAL if watching else 0.65)
        except (SocialError, OSError, ValueError, RuntimeError):
            pass
        finally:
            try:
                self.client.coop_spectate(link, "stop", ticket=ticket)
            except (SocialError, OSError):
                pass

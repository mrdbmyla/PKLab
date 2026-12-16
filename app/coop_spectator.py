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
        self.lock = threading.Lock()
        self.share = self.publisher = None
        self.closed = False
        self.error = ""

    def peer_link(self, peer):
        row = self.direct.links.get(peer) if isinstance(peer, str) else None
        if row is None:
            raise SocialError("spectate_unavailable")
        return row[0]

    def status(self):
        marker = self.battle()
        with self.lock:
            share = self.share
            return {"battle": marker is not None, "peer": share[0] if share and share[3] == marker else None,
                    "error": self.error}

    def start(self, peer):
        link = self.peer_link(peer)
        marker = self.battle()
        if marker is None:
            raise SocialError("spectate_no_battle")
        with self.lock:
            if self.closed:
                raise SocialError("spectate_unavailable")
            if self.share:
                if self.share[0] == peer and self.share[3] == marker:
                    return self.status_unlocked()
                raise SocialError("spectate_already_sharing")
            if self.publisher is not None and self.publisher.is_alive():
                raise SocialError("spectate_busy")
            token = peer, link, uuid4().hex, marker
            self.share = token
            self.error = ""
            self.publisher = threading.Thread(target=self._publish, args=(token,), name="pklab-battle-share", daemon=True)
            self.publisher.start()
            return self.status_unlocked()

    def stop(self):
        with self.lock:
            self.share = None

    def close(self):
        with self.lock:
            self.closed = True
            self.share = None

    def watch(self, peer, ticket=None, seq=None):
        with self.lock:
            if self.closed:
                raise SocialError("spectate_unavailable")
        return self.client.coop_spectate(self.peer_link(peer), "watch", ticket=ticket, seq=seq)

    def status_unlocked(self):
        return {"battle": True, "peer": self.share[0], "error": self.error}

    def _active(self, token):
        if self.battle() != token[3]:
            return False
        with self.lock:
            return self.share is token

    def _publish(self, token):
        peer, link, ticket, _ = token
        seq, watching = 0, False
        try:
            while self._active(token):
                frame = battle_jpeg(self.capture()) if watching else None
                if not self._active(token):
                    break
                if frame is None:
                    result = self.client.coop_spectate(link, "offer", ticket=ticket)
                else:
                    result = self.client.coop_spectate(link, "frame", ticket=ticket, frame=frame, seq=seq)
                    seq += 1
                watching = result["watching"]
                time.sleep(FRAME_INTERVAL if watching else 0.65)
        except (SocialError, OSError, ValueError, RuntimeError) as error:
            with self.lock:
                if self.share is token:
                    self.error = str(error)
        finally:
            with self.lock:
                if self.share is token:
                    self.share = None
            try:
                self.client.coop_spectate(link, "stop", ticket=ticket)
            except (SocialError, OSError):
                pass

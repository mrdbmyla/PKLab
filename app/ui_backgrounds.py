import os
import struct
import sys

import numpy as np

import ctr_rom


def to_png(img):
    h, w = img.shape[:2]
    rows = b"".join(b"\0" + img[r].tobytes() for r in range(h))
    return ctr_rom.png(w, h, rows)


def screen_path(base_dir, rom_path):
    import hashlib
    h = hashlib.sha1(os.path.normcase(os.path.abspath(rom_path)).encode("utf-8")).hexdigest()[:16]
    return os.path.join(base_dir, "screens", h + ".png")


def capture_hwnd(hwnd, foreground_only=True):
    if sys.platform != "win32" or not hwnd:
        return None
    import ctypes
    from ctypes import wintypes
    user32, gdi32 = ctypes.WinDLL("user32"), ctypes.WinDLL("gdi32")
    VP = ctypes.c_void_p
    user32.GetDC.argtypes = [VP]
    user32.GetDC.restype = VP
    user32.ReleaseDC.argtypes = [VP, VP]
    user32.GetClientRect.argtypes = [VP, ctypes.POINTER(wintypes.RECT)]
    user32.ClientToScreen.argtypes = [VP, ctypes.POINTER(wintypes.POINT)]
    user32.GetAncestor.argtypes = [VP, wintypes.UINT]
    user32.GetAncestor.restype = VP
    user32.GetForegroundWindow.restype = VP
    user32.IsIconic.argtypes = [VP]
    gdi32.BitBlt.argtypes = [VP, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, VP, ctypes.c_int, ctypes.c_int, wintypes.DWORD]
    gdi32.CreateCompatibleDC.argtypes = [VP]
    gdi32.CreateCompatibleDC.restype = VP
    gdi32.CreateCompatibleBitmap.argtypes = [VP, ctypes.c_int, ctypes.c_int]
    gdi32.CreateCompatibleBitmap.restype = VP
    gdi32.SelectObject.argtypes = [VP, VP]
    gdi32.SelectObject.restype = VP
    gdi32.DeleteObject.argtypes = [VP]
    gdi32.DeleteDC.argtypes = [VP]
    gdi32.GetDIBits.argtypes = [VP, VP, wintypes.UINT, wintypes.UINT, VP, VP, wintypes.UINT]
    rc = wintypes.RECT()
    if not user32.GetClientRect(hwnd, ctypes.byref(rc)):
        return None
    w, h = rc.right - rc.left, rc.bottom - rc.top
    if w < 64 or h < 64:
        return None
    root = user32.GetAncestor(hwnd, 2)
    if user32.IsIconic(root) or (foreground_only and user32.GetForegroundWindow() != root):
        return None
    org = wintypes.POINT()
    user32.ClientToScreen(hwnd, ctypes.byref(org))
    user32.WindowFromPoint.argtypes = [wintypes.POINT]
    user32.WindowFromPoint.restype = VP
    user32.IsChild.argtypes = [VP, VP]
    for fx, fy in ((.5, .5), (.1, .1), (.9, .1), (.1, .9), (.9, .9)):
        top = user32.WindowFromPoint(wintypes.POINT(org.x + int(w * fx), org.y + int(h * fy)))
        if top != hwnd and not user32.IsChild(hwnd, top):
            return None
    hdc = user32.GetDC(None)
    if not hdc:
        return None
    mem = gdi32.CreateCompatibleDC(hdc)
    bmp = gdi32.CreateCompatibleBitmap(hdc, w, h)
    old = gdi32.SelectObject(mem, bmp)
    try:
        if not gdi32.BitBlt(mem, 0, 0, w, h, hdc, org.x, org.y, 0x00CC0020):
            return None
        hdr = struct.pack("<IiiHHIIiiII", 40, w, -h, 1, 32, 0, 0, 0, 0, 0, 0)
        bmi = ctypes.create_string_buffer(hdr + bytes(16))
        buf = ctypes.create_string_buffer(w * h * 4)
        if gdi32.GetDIBits(mem, bmp, 0, h, buf, bmi, 0) != h:
            return None
    finally:
        gdi32.SelectObject(mem, old)
        gdi32.DeleteObject(bmp)
        gdi32.DeleteDC(mem)
        user32.ReleaseDC(None, hdc)
    img = np.frombuffer(buf.raw, np.uint8).reshape(h, w, 4)[:, :, [2, 1, 0, 3]].copy()
    img[:, :, 3] = 255
    return img


def screen_png(img):
    h, w = img.shape[:2]
    if h > w * 1.2:
        img = img[: h // 2]
        h = img.shape[0]
    rgb = img[:, :, :3].astype(np.int16)
    if rgb.mean() < 10 or rgb.std() < 6:
        return None
    step = max(1, w // 960)
    return to_png(np.ascontiguousarray(img[::step, ::step]))

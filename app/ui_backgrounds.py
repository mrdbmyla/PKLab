import os
import struct
import sys

import numpy as np

import ctr_rom


def to_png(img):
    h, w = img.shape[:2]
    rows = b"".join(b"\0" + img[r].tobytes() for r in range(h))
    return ctr_rom.png(w, h, rows, alpha=img.shape[2] == 4)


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


def _span(mask):
    idx = np.flatnonzero(mask)
    return (int(idx[0]), int(idx[-1]) + 1) if idx.size else None


def crop_borders(img):
    h, w = img.shape[:2]
    rgb = img[:, :, :3].astype(np.int16)
    flat_r = rgb.std(axis=1).max(axis=1) < 4
    flat_c = rgb.std(axis=0).max(axis=1) < 4
    dark = rgb.max(axis=2) < 24
    if flat_r.all():
        return img
    bar = dark[~flat_r].mean(axis=0) > 0.9
    cols = _span(~(bar | flat_c))
    if not cols:
        return img
    x0, x1 = cols
    sides = np.zeros(w, bool)
    sides[:x0] = sides[x1:] = True
    sides &= bar & ~flat_c
    if not sides.any():
        return img
    rows = _span(dark[:, sides].mean(axis=1) > 0.9)
    if not rows:
        return img
    y0, y1 = rows
    inner = _span(dark[y0:y1, x0:x1].mean(axis=1) < 0.9)
    if inner:
        y0, y1 = y0 + inner[0], y0 + inner[1]
    if (x1 - x0) < w * 0.25 or (y1 - y0) < h * 0.25:
        return img
    return img[y0:y1, x0:x1]


def from_png(data):
    import zlib
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    pos, idat, hdr = 8, b"", None
    while pos + 8 <= len(data):
        n, tag = struct.unpack_from(">I4s", data, pos)
        body = data[pos + 8:pos + 8 + n]
        if tag == b"IHDR":
            hdr = struct.unpack(">IIBBBBB", body)
        elif tag == b"IDAT":
            idat += body
        pos += 12 + n
    if not hdr or hdr[2:] != (8, 6, 0, 0, 0):
        return None
    w, h = hdr[0], hdr[1]
    raw = np.frombuffer(zlib.decompress(idat), np.uint8)
    if raw.size != h * (w * 4 + 1):
        return None
    raw = raw.reshape(h, w * 4 + 1)
    if raw[:, 0].any():
        return None
    return raw[:, 1:].reshape(h, w, 4).copy()


def recrop_file(path, engine=None):
    try:
        with open(path, "rb") as f:
            img = from_png(f.read())
        if img is None:
            return
        out = _frame(img, engine)
        if out.shape == img.shape:
            return
        with open(path + ".tmp", "wb") as f:
            f.write(to_png(np.ascontiguousarray(out)))
        os.replace(path + ".tmp", path)
    except (OSError, ValueError):
        pass


TOP_RATIO = {"azahar": 0.6}


def _longest(mask):
    m = np.concatenate(([0], mask.astype(np.int8), [0]))
    edges = np.flatnonzero(np.diff(m))
    if edges.size < 2:
        return None
    starts, ends = edges[0::2], edges[1::2]
    i = int(np.argmax(ends - starts))
    return int(starts[i]), int(ends[i])


def top_screen(img, ratio):
    h, w = img.shape[:2]
    lit = img[:, :, :3].max(axis=2) > 16
    rows = _span(lit.mean(axis=1) > 0.01)
    if not rows:
        return None
    y0 = rows[0]
    band = lit[y0:y0 + max(4, (rows[1] - y0) // 8)]
    cols = _longest(band.mean(axis=0) > 0.05)
    if not cols:
        return None
    x0, x1 = cols
    th = int(round((x1 - x0) * ratio))
    if x1 - x0 < w * 0.2 or th < 16 or y0 + th > h + 2:
        return None
    return img[y0:min(h, y0 + th), x0:x1]


def _frame(img, engine=None):
    if engine in TOP_RATIO:
        top = top_screen(img, TOP_RATIO[engine])
        if top is not None:
            return top
    img = crop_borders(img)
    h, w = img.shape[:2]
    return img[: h // 2] if h > w * 1.2 else img


def screen_png(img, engine=None):
    img = _frame(img, engine)
    h, w = img.shape[:2]
    rgb = img[:, :, :3].astype(np.int16)
    if rgb.mean() < 10 or rgb.std() < 6:
        return None
    step = max(1, w // 960)
    return to_png(np.ascontiguousarray(img[::step, ::step]))

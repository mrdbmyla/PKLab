import ctypes
import os
import threading
import time
from ctypes import wintypes

import numpy
from PIL import Image


WIDTH = 258
LAYER = 258 * 194
DEPTH_SHIFT = 2 * LAYER
SPAN = 4 * 258
UPRIGHT = 0.75
MARGIN_ROWS = 3.0
RETRY = 15.0
RETRY_LIMIT = 120.0
RECHECK = 10.0


class _Region(ctypes.Structure):
    _fields_ = [("BaseAddress", ctypes.c_void_p), ("AllocationBase", ctypes.c_void_p), ("AllocationProtect", wintypes.DWORD),
                ("PartitionId", wintypes.WORD), ("RegionSize", ctypes.c_size_t), ("State", wintypes.DWORD),
                ("Protect", wintypes.DWORD), ("Type", wintypes.DWORD)]


class _BitmapHeader(ctypes.Structure):
    _fields_ = [("biSize", wintypes.DWORD), ("biWidth", wintypes.LONG), ("biHeight", wintypes.LONG),
                ("biPlanes", wintypes.WORD), ("biBitCount", wintypes.WORD), ("biCompression", wintypes.DWORD),
                ("biSizeImage", wintypes.DWORD), ("biXPelsPerMeter", wintypes.LONG), ("biYPelsPerMeter", wintypes.LONG),
                ("biClrUsed", wintypes.DWORD), ("biClrImportant", wintypes.DWORD)]


def _kernel():
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.VirtualQueryEx.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t]
    kernel.VirtualQueryEx.restype = ctypes.c_size_t
    kernel.ReadProcessMemory.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t,
                                         ctypes.POINTER(ctypes.c_size_t)]
    kernel.ReadProcessMemory.restype = wintypes.BOOL
    return kernel


def _regions(kernel, handle, smallest, largest):
    address, info = 0, _Region()
    while kernel.VirtualQueryEx(handle, ctypes.c_void_p(address), ctypes.byref(info), ctypes.sizeof(info)):
        base = info.BaseAddress or 0
        if (info.State == 0x1000 and info.Protect == 0x04 and info.Type == 0x20000
                and smallest <= info.RegionSize <= largest):
            yield base, info.RegionSize
        address = base + info.RegionSize
        if address >= 1 << 47:
            break


def _read(kernel, handle, address, size):
    buffer = ctypes.create_string_buffer(size)
    done = ctypes.c_size_t()
    if kernel.ReadProcessMemory(handle, ctypes.c_void_p(address), buffer, size, ctypes.byref(done)) and done.value == size:
        return buffer.raw
    return None


def _words(kernel, handle, address, count):
    data = _read(kernel, handle, address, 4 * count)
    return None if data is None else numpy.frombuffer(data, dtype=numpy.uint32)


def _graphics():
    user, gdi = ctypes.WinDLL("user32"), ctypes.WinDLL("gdi32")
    user.GetClientRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
    user.GetDC.restype = wintypes.HDC
    user.GetDC.argtypes = [wintypes.HWND]
    user.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
    user.PrintWindow.argtypes = [wintypes.HWND, wintypes.HDC, wintypes.UINT]
    user.PrintWindow.restype = wintypes.BOOL
    gdi.CreateCompatibleDC.restype = wintypes.HDC
    gdi.CreateCompatibleDC.argtypes = [wintypes.HDC]
    gdi.CreateDIBSection.restype = wintypes.HBITMAP
    gdi.CreateDIBSection.argtypes = [wintypes.HDC, ctypes.c_void_p, wintypes.UINT, ctypes.POINTER(ctypes.c_void_p),
                                     wintypes.HANDLE, wintypes.DWORD]
    gdi.SelectObject.restype = wintypes.HGDIOBJ
    gdi.SelectObject.argtypes = [wintypes.HDC, wintypes.HGDIOBJ]
    gdi.DeleteObject.argtypes = [wintypes.HGDIOBJ]
    gdi.DeleteDC.argtypes = [wintypes.HDC]
    return user, gdi


def grab_screen(hwnd, menu, matrix):
    if not hwnd or matrix is None or abs(matrix[1]) > 1e-6 or abs(matrix[2]) > 1e-6 or matrix[0] <= 0 or matrix[3] <= 0:
        return None
    user, gdi = _graphics()
    rect = wintypes.RECT()
    if not user.GetClientRect(hwnd, ctypes.byref(rect)):
        return None
    width, height = rect.right, rect.bottom
    if width < 64 or height < 64:
        return None
    screen = user.GetDC(None)
    memory = gdi.CreateCompatibleDC(screen)
    header = _BitmapHeader(ctypes.sizeof(_BitmapHeader), width, -height, 1, 32, 0, 0, 0, 0, 0, 0)
    bits = ctypes.c_void_p()
    bitmap = gdi.CreateDIBSection(screen, ctypes.byref(header), 0, ctypes.byref(bits), None, 0)
    try:
        if not bitmap or not bits:
            return None
        previous = gdi.SelectObject(memory, bitmap)
        done = user.PrintWindow(hwnd, memory, 3)
        gdi.SelectObject(memory, previous)
        if not done:
            return None
        pixels = numpy.ctypeslib.as_array(ctypes.cast(bits, ctypes.POINTER(ctypes.c_uint8)), (height, width, 4)).copy()
    finally:
        if bitmap:
            gdi.DeleteObject(bitmap)
        gdi.DeleteDC(memory)
        user.ReleaseDC(None, screen)
    left, top = matrix[4], matrix[5] + menu
    right, bottom = left + 256 * matrix[0], top + 192 * matrix[3]
    if left < 0 or top < 0 or right > width + 1 or bottom > height + 1:
        return None
    crop = Image.fromarray(pixels[..., 2::-1]).crop((round(left), round(top), round(right), round(bottom)))
    return numpy.asarray(crop.resize((256, 192), Image.BOX)).astype(numpy.int32)


def _layers(kernel, handle):
    found = []
    for base, size in _regions(kernel, handle, 4 * LAYER * 4, 1 << 30):
        data = _read(kernel, handle, base, size)
        if not data:
            continue
        words = numpy.frombuffer(data[:len(data) // 4 * 4], dtype=numpy.uint32)
        colour = ((words & 0xC0C0C0) == 0) & ((words >> 24) <= 0x1F)
        depth = (words >> 24) == 0
        step = WIDTH * 8
        marks = numpy.arange(0, len(words) - 4 * LAYER, step)
        if not len(marks):
            continue
        coarse = (words[marks] >> 24) == 0x1F
        skip = 0
        for index in numpy.nonzero(coarse)[0]:
            start = int(marks[index])
            if start < skip:
                continue
            sample = words[start:start + LAYER // 2:97]
            if not colour[start:start + LAYER // 2:97].all() or ((sample >> 24) == 0x1F).mean() < 0.3:
                continue
            skip = start + LAYER // 2
            after = start
            segment = colour[after:after + 3 * LAYER].astype(numpy.int32)
            total = numpy.concatenate(([0], numpy.cumsum(segment)))
            run = total[WIDTH:] - total[:-WIDTH]
            low = numpy.nonzero(run < WIDTH // 8)[0]
            if not len(low):
                continue
            rough = after
            boundary = rough + int(low[0])
            block = depth[boundary:boundary + 2 * LAYER:61]
            if block.mean() < 0.97 or colour[boundary:boundary + 2 * LAYER:61].mean() > 0.6:
                continue
            found.append(base + 4 * (boundary - DEPTH_SHIFT))
            break
    return found


def _samples():
    rng = numpy.random.RandomState(7)
    return rng.randint(6, 186, 2500), rng.randint(6, 250, 2500)


def _fits(kernel, handle, origin, offset, screen):
    words = _words(kernel, handle, origin + 4 * offset, 192 * WIDTH)
    if words is None:
        return False
    ys, xs = _samples()
    values = words[ys * WIDTH + xs].astype(numpy.int64)
    rgb = numpy.stack([(values & 63) * 4, ((values >> 8) & 63) * 4, ((values >> 16) & 63) * 4], -1)
    return float(numpy.abs(rgb - screen[ys, xs]).mean()) <= 24


def _align(kernel, handle, origin, screen):
    words = _words(kernel, handle, origin - 4 * SPAN, 194 * WIDTH + 2 * SPAN)
    if words is None:
        return None
    ys, xs = _samples()
    target = screen[ys, xs]
    best = []
    for shift in range(0, 2 * SPAN):
        values = words[shift + ys * WIDTH + xs].astype(numpy.int64)
        rgb = numpy.stack([(values & 63) * 4, ((values >> 8) & 63) * 4, ((values >> 16) & 63) * 4], -1)
        best.append((float(numpy.abs(rgb - target).mean()), shift - SPAN))
    best.sort()
    if best[0][0] > 24 or best[0][0] > 0.6 * best[len(best) // 2][0]:
        return None
    return best[0][1]


class MelonDepth:
    def __init__(self):
        self.kernel = None
        self.handle = None
        self.origins = []
        self.origin = None
        self.offset = None
        self.searching = False
        self.retry_at = 0.0
        self.check_at = 0.0
        self.delay = RETRY
        self.misses = 0
        self.recent = {}
        self.lock = threading.Lock()

    def _search(self, handle, grab):
        origin = offset = None
        try:
            screen = grab()
            if screen is not None and self.origin is not None and _fits(self.kernel, handle, self.origin, self.offset, screen):
                origin, offset = self.origin, self.offset
                self.misses = 0
            elif screen is not None and self.origin is not None and self.misses < 2:
                origin, offset = self.origin, self.offset
                self.misses += 1
            elif screen is not None:
                origins = self.origins if self.origins else _layers(self.kernel, handle)
                for candidate in origins:
                    offset = _align(self.kernel, handle, candidate, screen)
                    if offset is not None:
                        origin = candidate
                        break
                if origin is None and self.origins:
                    origins = _layers(self.kernel, handle)
                    for candidate in origins:
                        offset = _align(self.kernel, handle, candidate, screen)
                        if offset is not None:
                            origin = candidate
                            break
                self.origins = origins
                self.misses = 0
        except Exception:
            origin = offset = None
        now = time.monotonic()
        with self.lock:
            if self.handle == handle:
                self.origin, self.offset = origin, offset
            self.searching = False
            self.delay = RETRY if origin is not None else min(RETRY_LIMIT, self.delay * 2)
            self.retry_at = now + self.delay
            self.check_at = now + RECHECK

    def _ready(self, reader, grab):
        handle = getattr(getattr(reader, "pm", None), "process_handle", None)
        if not handle or os.name != "nt" or grab is None:
            return None
        with self.lock:
            if self.kernel is None:
                self.kernel = _kernel()
            if handle != self.handle:
                self.handle, self.origin, self.offset, self.origins, self.retry_at = handle, None, None, [], 0.0
            now = time.monotonic()
            due = now >= (self.check_at if self.origin is not None else self.retry_at)
            if due and not self.searching:
                self.searching = True
                threading.Thread(target=self._search, args=(handle, grab), daemon=True).start()
            if self.origin is None:
                return None
            return self.origin + 4 * (DEPTH_SHIFT + self.offset)

    def ground(self, reader, grab):
        start = self._ready(reader, grab)
        if start is None:
            return None
        words = _words(self.kernel, self.handle, start, 192 * WIDTH + 256)
        if words is None:
            with self.lock:
                self.origin = None
            return None
        rows = numpy.lib.stride_tricks.as_strided(words, (192, 256), (4 * WIDTH, 4)).astype(numpy.int64)
        if (rows >> 24 != 0).mean() > 0.05:
            with self.lock:
                self.origin = None
            return None
        medians = numpy.median(rows[::2, 32:224], axis=1)
        ys = numpy.arange(0, 192, 2, dtype=float)
        keep = numpy.ones(len(ys), bool)
        slope = intercept = None
        for _ in range(3):
            if keep.sum() < 12:
                return None
            slope, intercept = numpy.polyfit(ys[keep], medians[keep], 1)
            error = numpy.abs(medians - (slope * ys + intercept))
            limit = max(abs(slope) * 3.0, numpy.median(error[keep]) * 3.0)
            keep = error <= limit
        if slope is None or slope >= 0:
            return None
        return float(slope), float(intercept), rows

    def mask(self, image, draw_x, draw_y, size, foot_x, foot_y, ground, key=None):
        slope, intercept, rows = ground
        width, height = image.size
        xs = numpy.floor(draw_x + (numpy.arange(width) + 0.5) * size).astype(int)
        ys = numpy.floor(draw_y + (numpy.arange(height) + 0.5) * size).astype(int)
        inside_x = (xs >= 0) & (xs < 256)
        inside_y = (ys >= 0) & (ys < 192)
        scene = rows[numpy.clip(ys, 0, 191)][:, numpy.clip(xs, 0, 255)]
        feet = self._feet(rows, foot_x, foot_y, slope, intercept)
        rise = numpy.minimum(ys - foot_y, 0.0)
        fall = numpy.maximum(ys - foot_y, 0.0)
        partner = feet - slope * UPRIGHT * rise + slope * fall
        hidden = scene < (partner + slope * MARGIN_ROWS)[:, None]
        hidden &= inside_y[:, None] & inside_x[None, :]
        if key is not None:
            hidden = self._steady(key, hidden, numpy.asarray(image)[..., 3] > 0)
        if not hidden.any():
            return image
        pixels = numpy.array(image)
        pixels[hidden, 3] = 0
        masked = Image.fromarray(pixels)
        masked.info["key"] = (id(image), hash(numpy.packbits(hidden).tobytes()))
        return masked

    def _steady(self, key, hidden, solid):
        total = max(1, int(solid.sum()))
        share = int((hidden & solid).sum()) / total
        last, jumps = self.recent.get(key, (None, 0))
        if last is not None and last[0].shape == hidden.shape:
            jump = share - last[1]
            if abs(jump) > 0.4 and jumps < 2:
                self.recent[key] = (last, jumps + 1)
                return last[0]
        self.recent[key] = ((hidden, share), 0)
        return hidden

    @staticmethod
    def _feet(rows, foot_x, foot_y, slope, intercept):
        line = slope * foot_y + intercept
        y = int(round(foot_y))
        if not 0 <= y < 192:
            return line
        left, right = max(0, int(foot_x) - 12), min(256, int(foot_x) + 13)
        if right - left < 6:
            return line
        values = rows[y, left:right]
        near = values[numpy.abs(values - line) < abs(slope) * 12]
        return float(numpy.max(near)) if len(near) else line


def _match(kernel, handle, origin, shifts, screen):
    words = _words(kernel, handle, origin - 4 * SPAN, 194 * WIDTH + 2 * SPAN)
    if words is None:
        return 0.0, None
    ys, xs = _samples()
    target = screen[ys, xs]
    best = (0.0, None)
    for shift in shifts:
        values = words[SPAN + shift + ys * WIDTH + xs].astype(numpy.int64)
        rgb = numpy.stack([(values & 63) * 4, ((values >> 8) & 63) * 4, ((values >> 16) & 63) * 4], -1)
        lit = (rgb.max(-1) > 24) | (target[..., :3].max(-1) > 24)
        if lit.mean() < 0.2:
            continue
        share = float((numpy.abs(rgb - target).max(-1) <= 24)[lit].mean())
        if share > best[0]:
            best = (share, shift)
    return best


class FieldCheck:
    EVERY = 0.2
    SHARE = 0.35
    WEAK = 0.15
    RETRIES = 3
    WIDE = 0.6

    def __init__(self):
        self.kernel = None
        self.handle = None
        self.origins = []
        self.place = None
        self.shown = None
        self.cover = None
        self.last = None
        self.busy = False
        self.check_at = 0.0
        self.scan_at = 0.0
        self.score = 0.0
        self.lock = threading.Lock()

    def _search(self, handle, screen, origins):
        for origin in origins:
            share, shift = _match(self.kernel, handle, origin, range(-SPAN, SPAN), screen)
            self.score = max(self.score, share)
            if share >= self.SHARE:
                self.place = (origin, shift)
                return True
        return False

    def _run(self, handle, grab):
        for attempt in range(self.RETRIES):
            shown, cover = self._check(handle, grab)
            if shown is not False:
                break
            time.sleep(0.04)
        self._settle(handle, shown, cover)

    def _check(self, handle, grab):
        shown = None
        self.score = 0.0
        try:
            screen = grab()
            if screen is not None and float(screen[..., :3].max()) < 8:
                screen = None
                shown = False
                self.score = self.WEAK
            if screen is not None:
                shown = False
                if self.place is not None:
                    share, shift = _match(self.kernel, handle, self.place[0], (self.place[1],), screen)
                    self.score = max(self.score, share if shift is not None else self.WEAK)
                    shown = share >= self.SHARE
                if not shown:
                    shown = self._search(handle, screen, self.origins)
                if not shown and time.monotonic() >= self.scan_at:
                    self.scan_at = time.monotonic() + 5.0
                    origins = _layers(self.kernel, handle)
                    fresh = [origin for origin in origins if origin not in self.origins]
                    self.origins = origins
                    shown = self._search(handle, screen, fresh) or (False if origins else None)
            cover = self._cover(handle, screen) if shown else None
            if cover is not None and cover.mean() > self.WIDE:
                cover = None
        except Exception:
            shown = cover = None
        return shown, cover

    def _settle(self, handle, shown, cover):
        with self.lock:
            if self.handle == handle:
                if not shown:
                    self.shown, self.cover, self.last = shown, None, None
                elif cover is not None:
                    previous, self.last = self.last, cover
                    self.shown = True
                    self.cover = cover & previous if previous is not None else cover
                else:
                    self.shown = True
            self.busy = False

    def _cover(self, handle, screen):
        origin, shift = self.place
        words = _words(self.kernel, handle, origin + 4 * shift, 192 * WIDTH)
        if words is None or screen.shape[0] < 192 or screen.shape[1] < 256:
            return None
        rows = numpy.lib.stride_tricks.as_strided(words, (192, 256), (4 * WIDTH, 4)).astype(numpy.int64)
        rgb = numpy.stack([(rows & 63) * 4, ((rows >> 8) & 63) * 4, ((rows >> 16) & 63) * 4], -1)
        differs = numpy.abs(rgb - screen[:192, :256, :3]).max(-1) > 40
        block = differs.reshape(24, 8, 32, 8).mean((1, 3)) > 0.6
        return numpy.repeat(numpy.repeat(block, 8, 0), 8, 1)

    def hide_covered(self, image, draw_x, draw_y, size):
        cover = self.cover
        if cover is None or not cover.any():
            return image
        width, height = image.size
        xs = numpy.floor(draw_x + (numpy.arange(width) + 0.5) * size).astype(int)
        ys = numpy.floor(draw_y + (numpy.arange(height) + 0.5) * size).astype(int)
        hidden = cover[numpy.clip(ys, 0, 191)][:, numpy.clip(xs, 0, 255)]
        hidden &= ((ys >= 0) & (ys < 192))[:, None] & ((xs >= 0) & (xs < 256))[None, :]
        if not hidden.any():
            return image
        pixels = numpy.array(image)
        pixels[hidden, 3] = 0
        masked = Image.fromarray(pixels)
        masked.info["key"] = (image.info.get("key", id(image)), hash(numpy.packbits(hidden).tobytes()))
        return masked

    def visible(self, reader, grab):
        handle = getattr(getattr(reader, "pm", None), "process_handle", None)
        if not handle or os.name != "nt" or grab is None:
            return None
        with self.lock:
            if self.kernel is None:
                self.kernel = _kernel()
            if handle != self.handle:
                self.handle, self.origins, self.place, self.shown = handle, [], None, None
            now = time.monotonic()
            if now >= self.check_at and not self.busy:
                self.busy = True
                self.check_at = now + self.EVERY
                threading.Thread(target=self._run, args=(handle, grab), daemon=True).start()
            return self.shown

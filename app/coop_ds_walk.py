import ctypes
import hashlib
import os
import struct
from ctypes import wintypes

import numpy
from PIL import Image, ImageDraw

import melon_screens
from bw2_coop_nameplate import PartnerNameplate
from gen4_maps import _narc_files, _rom_file
from nitro3d import TexSet


FACINGS = ("down", "up", "left", "right")
_DP = (4, "data/mmodel/mmodel.narc", ((("hero", None), ("cyclehero", None)), (("heroine", None), ("cycleheroine", None))))
_HGSS = (4, "a/0/8/1", ((("hero", None), ("cyclehero", None)), (("heroine", None), ("cycleheroine", None))))
_BW = (5, "a/0/4/9", ((("t4x4hero", 6), ("t4x4cycle", 7)), (("t4x4hero", 9), ("t4x4cycle", 10))))
_B2W2 = (6, "a/0/4/8", ((("t4x4x24", 209), ("t4x4x16", 210)), (("t4x4x24", 218), ("t4x4x16", 219))))
LAYOUT = {
    "ADA": _DP,
    "APA": _DP,
    "CPU": (4, "data/mmodel/mmodel.narc", ((("pl_boy01c", None), ("pl_cyclehero", None)),
                                           (("pl_girl01c", None), ("pl_cycheroine", None)))),
    "IPK": _HGSS,
    "IPG": _HGSS,
    "IRA": _BW,
    "IRB": _BW,
    "IRE": _B2W2,
    "IRD": _B2W2,
}
RUN_SHIFT = {4: 16, 5: 12, 6: 12}
VARIANTS = 6
FACES = {1: "down", 2: "up", 3: "left", 4: "right"}
GAIT_SPEED = (1.0, 2.0, 4.0)
FRAMES = {
    4: {"up": (1, 2, 4), "down": (5, 6, 8), "left": (9, 10, 12), "right": (13, 14, 16)},
    5: {"up": (1, 2, 3), "down": (4, 5, 6), "left": (7, 8, 9), "right": (10, 11, 12)},
    6: {"up": (0, 1, 2), "down": (3, 4, 5), "left": (6, 7, 8), "right": (9, 10, 11)},
}
VIEW = {4: (128.2, 97.1, 16.64, 13.9, -0.0203, 17.2, 28.1), 5: (128.0, 96.0, 19.74, 14.95, -0.049, 16.0, 28.0)}
STEP = 0.2
LATENCY = 0.04
SNAP = 4.0
NDS_RAM = 0x02000000
NDS_RAM_SIZE = 0x400000
FINE_LIMIT = 16


def rom_layout(rom_path):
    with open(rom_path, "rb") as file:
        head = file.read(0x10)
    return LAYOUT.get(head[0xC:0xF].decode("latin-1"))


def _texture_set(files, name, entry=None):
    if entry is not None:
        files = files[entry:entry + 1] + files
    for data in files:
        if data[:4] != b"BTX0":
            continue
        try:
            textures = TexSet(data)
        except (ValueError, KeyError, IndexError, TypeError):
            continue
        if sum(1 for texture in textures.textures if texture.rsplit(".", 1)[0] == name) >= 16:
            return textures
    return None


def _variant_sheet(textures, name, layout, shift):
    if textures is None or not textures.palettes:
        return None
    palette = next(iter(textures.palettes))
    sheet = Image.new("RGBA", (96, 128), (0, 0, 0, 0))
    for row, facing in enumerate(FACINGS):
        for column, index in enumerate(FRAMES[layout][facing]):
            try:
                pixels = textures.decode(f"{name}.{index + shift}", palette)
            except (ValueError, KeyError, IndexError, TypeError):
                return None
            if pixels is None or pixels.shape[:2] != (32, 32):
                return None
            sheet.paste(Image.fromarray(pixels), (32 * column, 32 * row))
    return sheet


def ds_sheet(rom_path, folder):
    spec = rom_layout(rom_path)
    if spec is None:
        return None
    layout, narc, genders = spec
    gen = min(layout, 5)
    stat = os.stat(rom_path)
    key = hashlib.sha256(f"{os.path.abspath(rom_path)}|{stat.st_size}|{stat.st_mtime_ns}|3".encode()).hexdigest()[:16]
    path = os.path.join(folder, f"coop_ds_{key}.png")
    if os.path.isfile(path):
        return gen, path
    with open(rom_path, "rb") as file:
        rom = file.read()
    files = _narc_files(_rom_file(rom, narc))
    variants = []
    for (walk_name, walk_entry), (bike_name, bike_entry) in genders:
        walking = _texture_set(files, walk_name, walk_entry)
        cycling = _texture_set(files, bike_name, bike_entry)
        variants += [_variant_sheet(walking, walk_name, layout, 0),
                     _variant_sheet(walking, walk_name, layout, RUN_SHIFT[layout]),
                     _variant_sheet(cycling, bike_name, layout, 0)]
    if variants[0] is None:
        return None
    sheet = Image.new("RGBA", (96, 128 * VARIANTS), (0, 0, 0, 0))
    for index in range(VARIANTS):
        image = variants[index] or variants[index - index % 3] or variants[0]
        sheet.paste(image, (0, 128 * index))
    os.makedirs(folder, exist_ok=True)
    temporary = path + ".tmp"
    sheet.save(temporary, "PNG")
    os.replace(temporary, path)
    return gen, path


def _with_shadow(image):
    alpha = image.getchannel("A")
    box = alpha.getbbox()
    if box is None:
        return image
    feet = box[3]
    shadow = Image.new("RGBA", image.size, (0, 0, 0, 0))
    ImageDraw.Draw(shadow).ellipse((16 - 6, feet - 3.5, 16 + 6, feet + 0.5), fill=(16, 16, 24, 110))
    shadow.alpha_composite(image)
    return shadow


def load_frames(sheet_path):
    sheet = Image.open(sheet_path).convert("RGBA")
    rows = sheet.height // 128
    variants = []
    for variant in range(VARIANTS):
        top = 128 * (variant if variant < rows else 0)
        variants.append({facing: [_with_shadow(sheet.crop((32 * column, top + 32 * row, 32 * column + 32, top + 32 * row + 32)))
                                  for column in range(3)] for row, facing in enumerate(FACINGS)})
    return variants


def variant_of(partner):
    look, gait = partner.get("look"), partner.get("gait")
    gender = 1 if look == 2 else 0
    mode = gait if gait in (1, 2) else 0
    return gender * 3 + mode


class FineTracker:
    def __init__(self):
        self.reader = None
        self.addresses = []
        self.scan_at = 0.0
        self.history = []

    @staticmethod
    def _value(tile):
        return (tile * 16 + 8) * 4096

    def _scan(self, reader, x, y):
        ram = reader.pm.read_bytes(reader.host(NDS_RAM), NDS_RAM_SIZE)
        target = struct.pack("<I", self._value(x))
        depth = struct.pack("<I", self._value(y))
        found, start = [], 0
        while len(found) < FINE_LIMIT:
            index = ram.find(target, start)
            if index < 0 or index + 12 > len(ram):
                break
            start = index + 1
            if index % 4 == 0 and ram[index + 8:index + 12] == depth:
                found.append(NDS_RAM + index)
        return found

    def read(self, now, reader, x, y):
        if reader is not self.reader:
            self.reader, self.addresses, self.history = reader, [], []
        values = []
        for address in self.addresses:
            try:
                fx, _, fz = struct.unpack("<3i", reader.pm.read_bytes(reader.host(address), 12))
            except Exception:
                continue
            tx, tz = fx / 65536 - 0.5, fz / 65536 - 0.5
            if abs(tx - x) <= 1.01 and abs(tz - y) <= 1.01:
                values.append((tx, tz))
        if not values:
            self.history = []
            if now >= self.scan_at:
                self.scan_at = now + 1.0
                try:
                    self.addresses = self._scan(reader, x, y)
                except Exception:
                    self.addresses = []
            return None
        values.sort()
        middle = values[len(values) // 2]
        self.history.append((now, middle))
        while len(self.history) > 2 and self.history[1][0] <= now - LATENCY:
            self.history.pop(0)
        return self.history[0][1] if self.history[0][0] <= now - LATENCY else middle


class Camera:
    def __init__(self):
        self.state = None

    def follow(self, now, x, y, zone):
        state = self.state
        if state is None or state["zone"] != zone or abs(state["x"] - x) + abs(state["y"] - y) > 1:
            self.state = state = {"x": x, "y": y, "zone": zone, "fx": x, "fy": y, "start": now - 1.0,
                                  "duration": STEP, "last": now - 1.0}
        elif (x, y) != (state["x"], state["y"]):
            cx, cy = self.position(now)
            gap = now - state["last"]
            state["duration"] = gap if 0.06 <= gap <= STEP else STEP
            state.update(x=x, y=y, fx=cx, fy=cy, start=now, last=now)
        return self.position(now)

    def position(self, now):
        state = self.state
        progress = min(1.0, max(0.0, (now - state["start"] - LATENCY) / state["duration"]))
        return (state["fx"] + (state["x"] - state["fx"]) * progress,
                state["fy"] + (state["y"] - state["fy"]) * progress)


class Walker:
    def __init__(self, x, y):
        self.x, self.y = float(x), float(y)
        self.facing = "down"
        self.travel = 0.0

    def step(self, dt, target_x, target_y, gait=0):
        dx, dy = target_x - self.x, target_y - self.y
        distance = abs(dx) + abs(dy)
        pace = GAIT_SPEED[gait] if gait in (0, 1, 2) else 1.0
        if distance > SNAP * pace:
            self.x, self.y = float(target_x), float(target_y)
            return False
        if distance < 1e-3:
            self.x, self.y = float(target_x), float(target_y)
            return False
        speed = (2.0 if distance > 1.5 * pace else 1.0) * pace * dt / STEP
        if abs(dx) > 1e-3:
            move = min(speed, abs(dx))
            self.x += move if dx > 0 else -move
            self.facing = "right" if dx > 0 else "left"
        else:
            move = min(speed, abs(dy))
            self.y += move if dy > 0 else -move
            self.facing = "down" if dy > 0 else "up"
        self.travel += move
        return True

    def frame(self, moving):
        if not moving:
            return 0
        phase = int(self.travel * 2) % 4
        return 1 if phase == 0 else 2 if phase == 2 else 0


def place(gen, walker_x, walker_y, camera_x, camera_y):
    origin_x, origin_y, pitch_x, pitch_y, depth, offset_x, offset_y = VIEW[gen]
    dx, dy = walker_x - camera_x, walker_y - camera_y
    scale = 1.0 + depth * dy
    if scale < 0.3:
        return -64.0, -64.0
    return origin_x + pitch_x * dx / scale - offset_x, origin_y + pitch_y * dy / scale - offset_y


def place_scaled(gen, walker_x, walker_y, camera_x, camera_y):
    origin_x, origin_y, pitch_x, pitch_y, depth, offset_x, offset_y = VIEW[gen]
    dx, dy = walker_x - camera_x, walker_y - camera_y
    scale = 1.0 + depth * dy
    if scale < 0.3:
        return -64.0, -64.0, 1.0
    size = 1.0 / scale
    foot_x, foot_y = origin_x + pitch_x * dx / scale, origin_y + pitch_y * dy / scale
    return foot_x - offset_x * size, foot_y - offset_y * size, size


class DsWalk:
    def __init__(self, emulator, gen, sheet_path):
        self.emulator, self.gen = emulator, gen
        self.frames = load_frames(sheet_path)
        self.camera = Camera()
        self.fine = FineTracker()
        self.walkers = {}
        self.windows = {}
        self.heads = {}
        self.clock = None

    @classmethod
    def create(cls, emulator, rom_path, folder):
        found = ds_sheet(rom_path, folder)
        if found is None:
            return None
        gen, path = found
        return cls(emulator, gen, path)

    def _window(self, peer):
        window = self.windows.get(peer)
        if window is None:
            window = self.windows[peer] = SpriteWindow(self.emulator)
        return window

    def hide(self):
        self.heads = {}
        for window in self.windows.values():
            window.hide()

    def animate(self, now, owner, canvas, partners, local, visible, reader=None):
        dt = 0.0 if self.clock is None else min(0.1, max(0.0, now - self.clock))
        self.clock = now
        self.heads = {}
        if not visible or local is None:
            self.hide()
            return
        camera_x, camera_y = self.camera.follow(now, local[0], local[1], local[2] if len(local) > 2 else None)
        if reader is not None:
            fine = self.fine.read(now, reader, local[0], local[1])
            if fine is not None:
                camera_x, camera_y = fine
        shown = set()
        for partner in partners:
            peer = partner.get("peer")
            if (not partner.get("here") or partner.get("battle") or partner.get("x") is None
                    or partner.get("y") is None):
                continue
            walker = self.walkers.get(peer)
            if walker is None:
                walker = self.walkers[peer] = Walker(partner["x"], partner["y"])
            gait = partner.get("gait") if partner.get("gait") in (1, 2) else 0
            moving = walker.step(dt, partner["x"], partner["y"], gait)
            if not moving and partner.get("face") in FACES:
                walker.facing = FACES[partner["face"]]
            sx, sy, size = place_scaled(self.gen, walker.x, walker.y, camera_x, camera_y)
            image = self.frames[variant_of(partner)][walker.facing][walker.frame(moving)]
            window = self._window(peer)
            try:
                if window.show_sprite(owner, canvas, sx, sy, image, size):
                    shown.add(peer)
                    self.heads[peer] = ((sx + 16 * size) / 256, (sy + 7 * size) / 192)
            except window.win.error:
                window.close()
                self.windows.pop(peer, None)
        for peer, window in self.windows.items():
            if peer not in shown:
                window.hide()
        for peer in tuple(self.walkers):
            if not any(partner.get("peer") == peer and partner.get("here") for partner in partners):
                self.walkers.pop(peer, None)

    def close(self):
        for window in self.windows.values():
            window.close()
        self.windows = {}


class _Blend(ctypes.Structure):
    _fields_ = [("op", ctypes.c_ubyte), ("flags", ctypes.c_ubyte), ("alpha", ctypes.c_ubyte), ("format", ctypes.c_ubyte)]


class _BitmapHeader(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("width", wintypes.LONG), ("height", wintypes.LONG),
                ("planes", wintypes.WORD), ("bits", wintypes.WORD), ("compression", wintypes.DWORD),
                ("image_size", wintypes.DWORD), ("xppm", wintypes.LONG), ("yppm", wintypes.LONG),
                ("used", wintypes.DWORD), ("important", wintypes.DWORD)]


def _gdi():
    user, gdi = ctypes.windll.user32, ctypes.windll.gdi32
    user.GetDC.restype = wintypes.HDC
    user.GetDC.argtypes = [wintypes.HWND]
    user.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
    user.UpdateLayeredWindow.argtypes = [wintypes.HWND, wintypes.HDC, ctypes.POINTER(wintypes.POINT),
                                         ctypes.POINTER(wintypes.SIZE), wintypes.HDC, ctypes.POINTER(wintypes.POINT),
                                         wintypes.COLORREF, ctypes.POINTER(_Blend), wintypes.DWORD]
    user.UpdateLayeredWindow.restype = wintypes.BOOL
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


TURNS = {1: Image.Transpose.ROTATE_270, 2: Image.Transpose.ROTATE_180, 3: Image.Transpose.ROTATE_90}


class SpriteWindow(PartnerNameplate):
    def __init__(self, emulator):
        super().__init__(emulator)
        self.bitmap = None
        self.sprite_key = None
        self.layered = None

    def _paint(self, hwnd, *_):
        dc, paint = self.win.BeginPaint(hwnd)
        self.win.EndPaint(hwnd, paint)
        return 0

    def _hit_test(self, *_):
        return -1

    def _open(self):
        if self.hwnd and self.win.IsWindow(self.hwnd):
            return
        super()._open()
        flags = self.constants
        style = self.win.GetWindowLong(self.hwnd, flags.GWL_EXSTYLE)
        self.win.SetWindowLong(self.hwnd, flags.GWL_EXSTYLE, style & ~flags.WS_EX_LAYERED)
        self.win.SetWindowLong(self.hwnd, flags.GWL_EXSTYLE, style | flags.WS_EX_LAYERED | flags.WS_EX_TRANSPARENT)
        self.layered = None

    @staticmethod
    def _bitmap(image, box, size, turn):
        crop = image.crop(box)
        if turn in TURNS:
            crop = crop.transpose(TURNS[turn])
        crop = crop.resize(size, Image.NEAREST)
        pixels = numpy.asarray(crop, dtype=numpy.uint16)
        alpha = pixels[..., 3:4]
        colors = (pixels[..., 2::-1] * alpha + 127) // 255
        return numpy.concatenate([colors, alpha], axis=2).astype(numpy.uint8).tobytes()

    def _present(self, pixels, size, position):
        user, gdi = _gdi()
        screen = user.GetDC(None)
        memory = gdi.CreateCompatibleDC(screen)
        header = _BitmapHeader(ctypes.sizeof(_BitmapHeader), size[0], -size[1], 1, 32, 0, 0, 0, 0, 0, 0)
        bits = ctypes.c_void_p()
        bitmap = gdi.CreateDIBSection(screen, ctypes.byref(header), 0, ctypes.byref(bits), None, 0)
        try:
            if not bitmap or not bits:
                return False
            ctypes.memmove(bits, pixels, len(pixels))
            previous = gdi.SelectObject(memory, bitmap)
            blend = _Blend(0, 0, 255, 1)
            done = user.UpdateLayeredWindow(self.hwnd, screen, ctypes.byref(wintypes.POINT(*position)),
                                            ctypes.byref(wintypes.SIZE(*size)), memory,
                                            ctypes.byref(wintypes.POINT(0, 0)), 0, ctypes.byref(blend), 2)
            gdi.SelectObject(memory, previous)
            return bool(done)
        finally:
            if bitmap:
                gdi.DeleteObject(bitmap)
            gdi.DeleteDC(memory)
            user.ReleaseDC(None, screen)

    def show_sprite(self, owner, canvas, sx, sy, image, size=1.0):
        win, flags = self.win, self.constants
        if not (owner and canvas and win.IsWindowVisible(canvas) and win.IsWindowVisible(owner)
                and not win.IsIconic(owner)):
            self.hide()
            return False
        viewport, menu = self._game_viewport(canvas)
        _, _, width, height = win.GetClientRect(viewport)
        origin_x, origin_y = win.ClientToScreen(viewport, (0, 0))
        matrix = self._top_matrix(width, height - menu)
        if matrix is None:
            screen = self._top_screen(width, height - menu)
            if screen is None:
                self.hide()
                return False
            left, top, top_width, top_height = screen
            matrix = (top_width / 256, 0.0, 0.0, top_height / 192, left, top)
        span = 32 * size
        x0, y0, x1, y1 = max(0.0, sx), max(0.0, sy), min(256.0, sx + span), min(192.0, sy + span)
        unit = abs(matrix[0]) + abs(matrix[1])
        if x1 - x0 < 4 or y1 - y0 < 4 or unit < 0.3:
            self.hide()
            return False
        box = tuple(round(v) for v in ((x0 - sx) / size, (y0 - sy) / size, (x1 - sx) / size, (y1 - sy) / size))
        corners = [melon_screens.to_window(matrix, x, y) for x, y in ((x0, y0), (x1, y1))]
        left = min(c[0] for c in corners)
        top = min(c[1] for c in corners)
        right = max(c[0] for c in corners)
        bottom = max(c[1] for c in corners)
        pixel_size = (max(1, round(right - left)), max(1, round(bottom - top)))
        turn = melon_screens.rotation_of(matrix)
        key = (id(image), box, pixel_size, turn)
        changed = key != self.sprite_key
        if changed:
            self.bitmap = self._bitmap(image, box, pixel_size, turn)
            self.sprite_key = key
        self._open()
        position = (round(origin_x + left), round(origin_y + menu + top))
        bounds = (*position, *pixel_size)
        after, placed = self._stack(owner)
        if changed or bounds != self.bounds or not self.visible:
            if not self._present(self.bitmap, pixel_size, position):
                self.hide()
                return False
            self.bounds = bounds
        if not self.visible or not placed:
            win.SetWindowPos(self.hwnd, after, 0, 0, 0, 0,
                             flags.SWP_NOACTIVATE | flags.SWP_SHOWWINDOW | flags.SWP_NOMOVE | flags.SWP_NOSIZE)
        self.visible = True
        return True

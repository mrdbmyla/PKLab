import hashlib
import os
import struct

from PIL import Image, ImageWin

from bw2_coop_nameplate import TRANSPARENT_KEY, PartnerNameplate
from gen4_maps import _narc_files, _rom_file
from nitro3d import TexSet


FACINGS = ("down", "up", "left", "right")
LAYOUT = {
    "ADA": (4, "data/mmodel/mmodel.narc", "hero"),
    "APA": (4, "data/mmodel/mmodel.narc", "hero"),
    "CPU": (4, "data/mmodel/mmodel.narc", "pl_boy01c"),
    "IPK": (4, "a/0/8/1", "hero"),
    "IPG": (4, "a/0/8/1", "hero"),
    "IRA": (5, "a/0/4/9", "t4x4hero"),
    "IRB": (5, "a/0/4/9", "t4x4hero"),
    "IRE": (6, "a/0/4/8", "t4x4x24", 209),
    "IRD": (6, "a/0/4/8", "t4x4x24", 209),
}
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


def _texture_set(rom, narc, name, entry=None):
    files = _narc_files(_rom_file(rom, narc))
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


def ds_sheet(rom_path, folder):
    spec = rom_layout(rom_path)
    if spec is None:
        return None
    layout, narc, name = spec[:3]
    entry = spec[3] if len(spec) > 3 else None
    gen = min(layout, 5)
    stat = os.stat(rom_path)
    key = hashlib.sha256(f"{os.path.abspath(rom_path)}|{stat.st_size}|{stat.st_mtime_ns}|2".encode()).hexdigest()[:16]
    path = os.path.join(folder, f"coop_ds_{key}.png")
    if os.path.isfile(path):
        return gen, path
    with open(rom_path, "rb") as file:
        rom = file.read()
    textures = _texture_set(rom, narc, name, entry)
    if textures is None or not textures.palettes:
        return None
    palette = next(iter(textures.palettes))
    sheet = Image.new("RGBA", (96, 128), (0, 0, 0, 0))
    for row, facing in enumerate(FACINGS):
        for column, index in enumerate(FRAMES[layout][facing]):
            pixels = textures.decode(f"{name}.{index}", palette)
            if pixels is None or pixels.shape[:2] != (32, 32):
                return None
            sheet.paste(Image.fromarray(pixels), (32 * column, 32 * row))
    os.makedirs(folder, exist_ok=True)
    temporary = path + ".tmp"
    sheet.save(temporary, "PNG")
    os.replace(temporary, path)
    return gen, path


def load_frames(sheet_path):
    sheet = Image.open(sheet_path).convert("RGBA")
    return {facing: [sheet.crop((32 * column, 32 * row, 32 * column + 32, 32 * row + 32)) for column in range(3)]
            for row, facing in enumerate(FACINGS)}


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

    def step(self, dt, target_x, target_y):
        dx, dy = target_x - self.x, target_y - self.y
        distance = abs(dx) + abs(dy)
        if distance > SNAP:
            self.x, self.y = float(target_x), float(target_y)
            return False
        if distance < 1e-3:
            self.x, self.y = float(target_x), float(target_y)
            return False
        speed = (2.0 if distance > 1.5 else 1.0) * dt / STEP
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
            moving = walker.step(dt, partner["x"], partner["y"])
            sx, sy = place(self.gen, walker.x, walker.y, camera_x, camera_y)
            image = self.frames[walker.facing][walker.frame(moving)]
            window = self._window(peer)
            try:
                if window.show_sprite(owner, canvas, round(sx), round(sy), image):
                    shown.add(peer)
                    self.heads[peer] = ((sx + 16) / 256, (sy + 7) / 192)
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


class SpriteWindow(PartnerNameplate):
    def __init__(self, emulator):
        super().__init__(emulator)
        self.bitmap = None
        self.sprite_key = None

    def _paint(self, hwnd, *_):
        dc, paint = self.win.BeginPaint(hwnd)
        try:
            if self.bitmap is not None:
                ImageWin.Dib(self.bitmap).expose(dc)
        finally:
            self.win.EndPaint(hwnd, paint)
        return 0

    def _hit_test(self, *_):
        return -1

    @staticmethod
    def _bitmap(image, box, size):
        crop = image.crop(box).resize(size, Image.NEAREST)
        colors = crop.convert("RGB")
        colors.putdata([(254, 0, 255) if pixel == TRANSPARENT_KEY else pixel for pixel in colors.getdata()])
        bitmap = Image.new("RGB", size, TRANSPARENT_KEY)
        bitmap.paste(colors, (0, 0), crop.getchannel("A").point(lambda value: 255 if value >= 128 else 0))
        return bitmap

    def show_sprite(self, owner, canvas, sx, sy, image):
        win, flags = self.win, self.constants
        if not (owner and canvas and win.IsWindowVisible(canvas) and win.IsWindowVisible(owner)
                and not win.IsIconic(owner)):
            self.hide()
            return False
        viewport, menu = self._game_viewport(canvas)
        _, _, width, height = win.GetClientRect(viewport)
        origin_x, origin_y = win.ClientToScreen(viewport, (0, 0))
        screen = self._top_screen(width, height - menu)
        if screen is None:
            self.hide()
            return False
        left, top, top_width, _ = screen
        scale = top_width / 256
        x0, y0, x1, y1 = max(0, sx), max(0, sy), min(256, sx + 32), min(192, sy + 32)
        if x1 - x0 < 4 or y1 - y0 < 4 or scale < 0.3:
            self.hide()
            return False
        box = (x0 - sx, y0 - sy, x1 - sx, y1 - sy)
        size = (max(1, round((x1 - x0) * scale)), max(1, round((y1 - y0) * scale)))
        key = (id(image), box, size)
        changed = key != self.sprite_key
        if changed:
            self.bitmap = self._bitmap(image, box, size)
            self.sprite_key = key
        self._open()
        style = win.GetWindowLong(self.hwnd, flags.GWL_EXSTYLE)
        if not style & flags.WS_EX_TRANSPARENT:
            win.SetWindowLong(self.hwnd, flags.GWL_EXSTYLE, style | flags.WS_EX_TRANSPARENT)
        bounds = (round(origin_x + left + x0 * scale), round(origin_y + menu + top + y0 * scale), size[0], size[1])
        after, placed = self._stack(owner)
        if bounds != self.bounds or not self.visible or not placed:
            win.SetWindowPos(self.hwnd, after, *bounds, flags.SWP_NOACTIVATE | flags.SWP_SHOWWINDOW)
            self.bounds = bounds
        if changed or not self.visible:
            win.InvalidateRect(self.hwnd, None, False)
        self.visible = True
        return True

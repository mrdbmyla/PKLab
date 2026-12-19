import ctypes
import hashlib
import math
import os
import struct
from ctypes import wintypes

import numpy
from PIL import Image, ImageDraw

import melon_screens
import nitro3d
from bw2_coop_nameplate import PartnerNameplate
from coop_nametag import name_tag
from ds_water import WaterMap
from melon_depth import FieldCheck, MelonDepth, grab_screen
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
_DP_SURF = ("data/mmodel/fldeff.narc", (("swimhero", None), ("swimheroine", None)), 1)
SURF = {
    "ADA": _DP_SURF,
    "APA": _DP_SURF,
    "CPU": ("data/mmodel/fldeff.narc", (("pl_swimhiro", None), ("pl_swimhiroine", None)), 1),
    "IPK": ("a/1/0/3", (("swimhero", None), ("swimheroine", None)), 1),
    "IPG": ("a/1/0/3", (("swimhero", None), ("swimheroine", None)), 1),
    "IRA": ("a/0/7/5", (("t4x4swim", 8), ("t4x4swim", 11)), 1),
    "IRB": ("a/0/7/5", (("t4x4swim", 8), ("t4x4swim", 11)), 1),
    "IRE": ("a/0/7/4", (("t4x4x4", 211), ("t4x4x4", 220)), 0),
    "IRD": ("a/0/7/4", (("t4x4x4", 211), ("t4x4x4", 220)), 0),
}
SURF_YAW = {"up": 180, "down": 0, "left": 270, "right": 90}
SURF_PAD = 8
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
SNAP = 8.0
NDS_RAM = 0x02000000
NDS_RAM_SIZE = 0x400000
FINE_LIMIT = 16


def rom_layout(rom_path):
    with open(rom_path, "rb") as file:
        head = file.read(0x10)
    return LAYOUT.get(head[0xC:0xF].decode("latin-1"))


def _texture_set(files, name, entry=None, minimum=16):
    if entry is not None:
        files = files[entry:entry + 1] + files
    for data in files:
        if data[:4] != b"BTX0":
            continue
        try:
            textures = TexSet(data)
        except (ValueError, KeyError, IndexError, TypeError):
            continue
        if sum(1 for texture in textures.textures if texture.rsplit(".", 1)[0] == name) >= minimum:
            return textures
    return None


def _ride_model(files):
    for data in files:
        if data[:4] == b"BMD0" and b"sea_ride" in data:
            try:
                model = nitro3d.Model(data)
                if model.name == "sea_ride":
                    return model, TexSet(data)
            except (ValueError, KeyError, IndexError, TypeError, struct.error):
                continue
    return None


def _ride_image(model, textures, yaw, gen, origin):
    _, _, pitch_x, pitch_y, _, _, _ = VIEW[gen]
    elevation = math.asin(min(1.0, pitch_y / pitch_x))
    unit = pitch_x / 16.0
    size = 32 + 2 * SURF_PAD
    canvas = numpy.zeros((size, size, 3), float)
    depth = numpy.full((size, size), -1e9)
    cos_e, sin_e = math.cos(elevation), math.sin(elevation)
    cos_y, sin_y = math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
    for material_index, shape_index in model.draws:
        material = model.materials[material_index]
        colour = material["difAmb"]
        diffuse = [((colour >> shift) & 31) * 255 // 31 for shift in (0, 5, 10)]
        texture = None
        if material["tex"] and material["tex"] in textures.textures:
            texture = textures.decode(material["tex"], material["pltt"])
        triangles = []
        for triangle in nitro3d.run_display_list(model.shapes[shape_index]["dl"]):
            points = []
            for (x, y, z), st, vertex_colour in triangle:
                x, y, z = x * model.pos_scale, y * model.pos_scale, z * model.pos_scale
                turned_x = x * cos_y + z * sin_y
                turned_z = -x * sin_y + z * cos_y
                points.append(((turned_x, y * sin_e + turned_z * cos_e, -y * cos_e + turned_z * sin_e), st, vertex_colour))
            triangles.append(tuple(points))
        nitro3d.render_top(canvas, depth, triangles, texture, material["texParam"], diffuse,
                           lambda a, b: (origin[0] + a * unit, origin[1] + b * unit))
    rgba = numpy.zeros((size, size, 4), numpy.uint8)
    rgba[..., :3] = numpy.clip(canvas, 0, 255)
    rgba[..., 3] = (depth > -1e8) * 255
    return Image.fromarray(rgba)


def _surf_sheet(rom, code, gen):
    spec = SURF.get(code)
    layout = LAYOUT.get(code)
    if spec is None or layout is None:
        return None
    ride_narc, genders, base = spec
    found = _ride_model(_narc_files(_rom_file(rom, ride_narc)))
    if found is None:
        return None
    model, ride_textures = found
    _, _, _, _, _, offset_x, offset_y = VIEW[gen]
    origin = (SURF_PAD + 16, SURF_PAD + offset_y)
    rides = {facing: _ride_image(model, ride_textures, SURF_YAW[facing], gen, origin) for facing in FACINGS}
    files = _narc_files(_rom_file(rom, layout[1]))
    size = 32 + 2 * SURF_PAD
    sheet = Image.new("RGBA", (size * 4, size * 2), (0, 0, 0, 0))
    for row, (name, entry) in enumerate(genders):
        textures = _texture_set(files, name, entry, 4)
        if textures is None or not textures.palettes:
            return None
        palette = next(iter(textures.palettes))
        for column, facing in enumerate(FACINGS):
            try:
                pixels = textures.decode(f"{name}.{base + column}", palette)
            except (ValueError, KeyError, IndexError, TypeError):
                return None
            if pixels is None or pixels.shape[:2] != (32, 32):
                return None
            frame = rides[facing].copy()
            frame.alpha_composite(Image.fromarray(pixels), (SURF_PAD, SURF_PAD))
            sheet.paste(frame, (size * column, size * row))
    return sheet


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
    key = hashlib.sha256(f"{os.path.abspath(rom_path)}|{stat.st_size}|{stat.st_mtime_ns}|4".encode()).hexdigest()[:16]
    path = os.path.join(folder, f"coop_ds_{key}.png")
    if os.path.isfile(path):
        return gen, path
    with open(rom_path, "rb") as file:
        rom = file.read()
    try:
        surf = _surf_sheet(rom, rom[0xC:0xF].decode("latin-1"), gen)
    except Exception:
        surf = None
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
    extra = surf.height if surf is not None else 0
    sheet = Image.new("RGBA", (max(96, surf.width if surf is not None else 0), 128 * VARIANTS + extra), (0, 0, 0, 0))
    for index in range(VARIANTS):
        image = variants[index] or variants[index - index % 3] or variants[0]
        sheet.paste(image, (0, 128 * index))
    if surf is not None:
        sheet.paste(surf, (0, 128 * VARIANTS))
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


def load_surf(sheet_path):
    sheet = Image.open(sheet_path).convert("RGBA")
    size = 32 + 2 * SURF_PAD
    top = 128 * VARIANTS
    if sheet.height < top + 2 * size or sheet.width < 4 * size:
        return None
    surf = []
    for row in range(2):
        frames = {}
        for column, facing in enumerate(FACINGS):
            frame = sheet.crop((size * column, top + size * row, size * column + size, top + size * row + size))
            if frame.getbbox() is None:
                return None
            frames[facing] = frame
        surf.append(frames)
    return surf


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
        self.target = None
        self.target_at = None
        self.rate = None

    def _track(self, now, target_x, target_y, pace):
        if (target_x, target_y) == self.target:
            return
        if self.target is not None and self.target_at is not None and now > self.target_at:
            moved = abs(target_x - self.target[0]) + abs(target_y - self.target[1])
            if moved <= SNAP * pace:
                rate = min(moved / (now - self.target_at), 3.0 * pace / STEP)
                self.rate = rate if self.rate is None else self.rate * 0.6 + rate * 0.4
        self.target, self.target_at = (target_x, target_y), now

    def step(self, dt, target_x, target_y, gait=0, now=None):
        dx, dy = target_x - self.x, target_y - self.y
        distance = abs(dx) + abs(dy)
        pace = GAIT_SPEED[gait] if gait in (0, 1, 2) else 1.0
        if now is not None:
            self._track(now, target_x, target_y, pace)
        if distance > SNAP * pace:
            self.x, self.y = float(target_x), float(target_y)
            return False
        if distance < 1e-3:
            self.x, self.y = float(target_x), float(target_y)
            return False
        base = pace / STEP
        if now is not None and self.rate and now - self.target_at <= 0.6:
            tiles = min(3.0 * base, max(self.rate * 1.05, distance / 0.6))
        elif now is not None:
            tiles = min(3.0 * base, max(base, distance / 0.6))
        else:
            boost = 1.0 if distance <= 1.5 * pace else min(3.0, 2.0 + (distance - 1.5 * pace) / (1.5 * pace))
            tiles = boost * base
        speed = tiles * dt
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


class Tint:
    SHIFT = 3

    def __init__(self, frames):
        stack = []
        for variant in (frames[0], frames[3 if len(frames) > 3 else 0]):
            for images in variant.values():
                stack.append(numpy.asarray(images[0].convert("RGBA"), dtype=numpy.float32))
        stack = numpy.array(stack)
        self.templates = stack[..., :3]
        self.masks = ((stack[..., 3] == 255) & (stack[..., :3].sum(-1) >= 90)).astype(numpy.float32)
        self.gain = None
        self.error = None
        self.check_at = 0.0
        self.cache = {}

    def measure(self, now, screen, origin):
        if now < self.check_at or screen is None or not len(self.templates):
            return
        self.check_at = now + (1.5 if self.gain is None else 3.0)
        size = self.templates.shape[1]
        shift = self.SHIFT
        x, y = int(round(origin[0])), int(round(origin[1]))
        if x - shift < 0 or y - shift < 0 or x + size + shift > screen.shape[1] or y + size + shift > screen.shape[0]:
            return
        area = screen[y - shift:y + size + shift, x - shift:x + size + shift, :3].astype(numpy.float32)
        span = 2 * shift + 1
        patches = numpy.array([area[dy:dy + size, dx:dx + size] for dy in range(span) for dx in range(span)])
        mask = self.masks[:, None, :, :, None]
        templates = self.templates[:, None]
        cross = (mask * templates * patches[None]).sum((2, 3))
        power = (mask * templates * templates).sum((2, 3))
        gain = numpy.clip(cross / numpy.maximum(power, 1.0), 0.3, 1.2)
        fitted = gain[:, :, None, None, :] * templates
        error = (mask * (patches[None] - fitted) ** 2).sum((2, 3, 4)) / numpy.maximum(mask.sum((2, 3, 4)), 1.0)
        best = numpy.unravel_index(numpy.argmin(error), error.shape)
        self.error = float(numpy.sqrt(error[best]))
        if self.error > 40:
            return
        gain = numpy.round(gain[best] / 0.02) * 0.02
        if gain.min() < 0.45 or gain.max() > 1.1 or gain.max() > 1.8 * gain.min():
            return
        if self.gain is None or numpy.abs(gain - self.gain).max() >= 0.03:
            self.gain = gain
            self.cache = {}

    def apply(self, image):
        if self.gain is None or numpy.abs(self.gain - 1).max() < 0.03:
            return image
        found = self.cache.get(id(image))
        if found is None or found[0] is not image:
            pixels = numpy.asarray(image.convert("RGBA")).astype(float)
            pixels[..., :3] = numpy.clip(pixels[..., :3] * self.gain, 0, 255)
            found = self.cache[id(image)] = image, Image.fromarray(pixels.astype(numpy.uint8), "RGBA")
        return found[1]


class DsWalk:
    def __init__(self, emulator, gen, sheet_path, rom_path=None):
        self.emulator, self.gen = emulator, gen
        self.frames = load_frames(sheet_path)
        self.surf = load_surf(sheet_path)
        self.water = WaterMap(rom_path) if rom_path and self.surf else None
        self.depth = MelonDepth()
        self.field = FieldCheck()
        self.view = None
        self.camera = Camera()
        self.fine = FineTracker()
        self.tint = Tint(self.frames)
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
        return cls(emulator, gen, path, rom_path)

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
        if reader is not None and self.view is not None and any(partner.get("here") for partner in partners):
            view = self.view
            if self.field.visible(reader, lambda: grab_screen(*view)) is False:
                self.hide()
                return
        camera_x, camera_y = self.camera.follow(now, local[0], local[1], local[2] if len(local) > 2 else None)
        if reader is not None:
            fine = self.fine.read(now, reader, local[0], local[1])
            if fine is not None:
                camera_x, camera_y = fine
        shown = set()
        if self.view is not None and any(partner.get("here") for partner in partners) and now >= self.tint.check_at:
            sx, sy, size = place_scaled(self.gen, camera_x, camera_y, camera_x, camera_y)
            try:
                self.tint.measure(now, grab_screen(*self.view), (sx, sy))
            except Exception:
                self.tint.check_at = now + 5.0
        ground = None
        if reader is not None and any(partner.get("here") for partner in partners):
            view = self.view
            grab = (lambda: grab_screen(*view)) if view is not None else None
            try:
                ground = self.depth.ground(reader, grab)
            except Exception:
                ground = None
        for partner in partners:
            peer = partner.get("peer")
            if not partner.get("here") or partner.get("x") is None or partner.get("y") is None:
                continue
            walker = self.walkers.get(peer)
            if walker is None:
                walker = self.walkers[peer] = Walker(partner["x"], partner["y"])
            gait = partner.get("gait") if partner.get("gait") in (1, 2) else 0
            moving = walker.step(dt, partner["x"], partner["y"], gait, now)
            if not moving and partner.get("face") in FACES:
                walker.facing = FACES[partner["face"]]
            sx, sy, size = place_scaled(self.gen, walker.x, walker.y, camera_x, camera_y)
            zone = local[2] if len(local) > 2 else None
            surfing = self.water is not None and self.water.is_water(zone, partner["x"], partner["y"])
            if surfing:
                image = self.surf[1 if partner.get("look") == 2 else 0][walker.facing]
                draw_x, draw_y = sx - SURF_PAD * size, sy - SURF_PAD * size
            else:
                image = self.frames[variant_of(partner)][walker.facing][walker.frame(moving)]
                draw_x, draw_y = sx, sy
            image = self.tint.apply(image)
            if ground is not None:
                foot_x, foot_y = sx + VIEW[self.gen][5] * size, sy + VIEW[self.gen][6] * size
                image = self.depth.mask(image, draw_x, draw_y, size, foot_x, foot_y, ground, (peer, walker.facing, surfing))
            image = self.field.hide_covered(image, draw_x, draw_y, size)
            window = self._window(peer)
            try:
                if window.show_sprite(owner, canvas, draw_x, draw_y, image, size):
                    self.view = window.view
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

    def set_action(self, peer, action):
        window = self.windows.get(peer)
        if window is not None:
            window.clickable(action)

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
        self.view = None

    def _paint(self, hwnd, *_):
        dc, paint = self.win.BeginPaint(hwnd)
        self.win.EndPaint(hwnd, paint)
        return 0

    def _hit_test(self, *_):
        return 1 if self.on_talk is not None else -1

    def clickable(self, action):
        self.on_talk = action
        if not self.hwnd or not self.win.IsWindow(self.hwnd):
            return
        flags = self.constants
        style = self.win.GetWindowLong(self.hwnd, flags.GWL_EXSTYLE)
        if bool(style & flags.WS_EX_TRANSPARENT) == bool(action):
            self.win.SetWindowLong(self.hwnd, flags.GWL_EXSTYLE, style ^ flags.WS_EX_TRANSPARENT)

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
        self.view = (viewport, menu, matrix)
        if matrix is None:
            screen = self._top_screen(width, height - menu)
            if screen is None:
                self.hide()
                return False
            left, top, top_width, top_height = screen
            matrix = (top_width / 256, 0.0, 0.0, top_height / 192, left, top)
        x0, y0 = max(0.0, sx), max(0.0, sy)
        x1, y1 = min(256.0, sx + image.width * size), min(192.0, sy + image.height * size)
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
        key = (image.info.get("key", id(image)), box, pixel_size, turn)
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


class NameTag(SpriteWindow):
    GAP = 8

    def __init__(self, emulator):
        super().__init__(emulator)
        self.tag_key = None
        self.tag = None

    def show_tag(self, owner, canvas, head, name, color, action=None):
        if head is None or not name:
            self.hide()
            return False
        key = (name, color)
        if key != self.tag_key:
            self.tag = name_tag(name, color)
            self.tag.info["key"] = ("tag", name, color)
            self.tag_key = key
        image = self.tag
        sx = min(max(0.0, head[0] * 256 - image.width / 2), 256.0 - image.width)
        sy = max(0.0, head[1] * 192 - image.height - self.GAP)
        shown = self.show_sprite(owner, canvas, sx, sy, image, 1.0)
        self.clickable(action if shown else None)
        return shown

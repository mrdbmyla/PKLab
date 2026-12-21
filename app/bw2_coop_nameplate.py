import ctypes
import functools
import math
from pathlib import Path
import struct
import time
import tomllib

import melon_screens


CAP_COLORS = (
    None,
    (242, 98, 102),
    (105, 169, 252),
    (67, 210, 170),
    (247, 185, 87),
    (196, 146, 247),
)
BADGE_ACCENT = (247, 185, 87)
DS_EDGE = (41, 49, 49)
DS_TRIM = (106, 139, 189)
DS_PAPER = (251, 251, 251)
DS_INK = (89, 81, 81)
DS_NAME = (56, 104, 200)
TRANSPARENT_KEY = (255, 0, 255)
TRADE_ICON_SIZE = (25, 21)
TRADE_ICON_MOTION = ((0, 0), (-1, 1), (-2, 1), (-1, 0), (0, 0), (1, -1), (1, -2), (0, -1))
PLAIN_FONT = ("data", "fonts", "Jersey10-Regular.ttf")
PLAIN_SIZE = 18
PLAIN_STROKE = 2
PLAIN_OUTLINE = (28, 32, 46)
PLAIN_ALPHA = 248


@functools.lru_cache(maxsize=4)
def plain_name_font(path=None):
    try:
        from PIL import ImageFont
        if path is None:
            from paths import res
            path = res(*PLAIN_FONT)
        return ImageFont.truetype(str(path), PLAIN_SIZE)
    except Exception:
        return None


def _missing_glyph(font):
    return bytes(font.getmask("\uffff"))


@functools.lru_cache(maxsize=128)
def plain_name_covers(font, label):
    blank = _missing_glyph(font)
    return all(ch.isspace() or bytes(font.getmask(ch)) != blank for ch in label)


def render_plain_name(label, color, font, max_width=None):
    from PIL import Image, ImageDraw, ImageFilter
    stroke = PLAIN_STROKE
    pad = 3 * stroke + 2
    line = font.getbbox("\u00c0\u00c9\u00c5gjpqy", stroke_width=stroke)
    text = label
    while True:
        box = font.getbbox(text, stroke_width=stroke)
        width = box[2] - box[0] + 2 * pad
        if max_width is None or width <= max_width or len(text) <= 1:
            break
        text = text.rstrip("\u2026")[:-1].rstrip() + "\u2026"
    size = width, line[3] - line[1] + 2 * pad
    origin = pad - box[0], pad - line[1]
    shadow = Image.new("RGBA", size)
    ImageDraw.Draw(shadow).text((origin[0], origin[1] + stroke), text, font=font, fill=(0, 0, 0, 150),
                                stroke_width=stroke, stroke_fill=(0, 0, 0, 150))
    shadow = shadow.filter(ImageFilter.GaussianBlur(max(.6, stroke * .8)))
    layer = Image.new("RGBA", size)
    ImageDraw.Draw(layer).text(origin, text, font=font, fill=(*color, 255),
                               stroke_width=stroke, stroke_fill=(*PLAIN_OUTLINE, 255))
    return Image.alpha_composite(shadow, layer)


def premultiplied_bgra(image):
    import numpy
    pixels = numpy.asarray(image.convert("RGBA"), dtype=numpy.uint16)
    alpha = pixels[..., 3:4]
    colors = (pixels[..., 2::-1] * alpha + 127) // 255
    return numpy.concatenate([colors, alpha], axis=2).astype(numpy.uint8).tobytes()


def trade_icon_frame(now):
    return int(now * 10) % len(TRADE_ICON_MOTION)


def trade_icon_tiles(frame):
    gold_y, mint_y = TRADE_ICON_MOTION[frame]
    ink = (38, 50, 69)
    cream = (249, 240, 217)
    mint = (156, 221, 211)
    tiles = [
        ((8, 4, 15, 7), ink), ((9, 5, 14, 6), cream),
        ((13, 3, 14, 8), cream), ((14, 4, 15, 7), cream), ((15, 5, 16, 6), cream),
        ((9, 14, 17, 17), ink), ((11, 15, 16, 16), mint),
        ((9, 15, 10, 16), mint), ((10, 14, 11, 17), mint), ((11, 13, 12, 18), mint),
    ]
    for x, y, lid, body in ((2, 8 + gold_y, (238, 189, 121), (185, 132, 99)),
                            (15, 6 + mint_y, (169, 216, 209), (103, 155, 156))):
        tiles.extend((
            ((x, y, x + 8, y + 8), ink),
            ((x + 1, y + 1, x + 7, y + 4), lid),
            ((x + 1, y + 4, x + 7, y + 7), body),
            ((x + 3, y + 2, x + 4, y + 6), cream),
        ))
    return tiles


BATTLE_ICON_SIZE = 13


def battle_icon_frame(now):
    return int(now * 12) % 12


def battle_icon_tiles(frame):
    angle = frame * math.tau / 12
    sine, cosine = math.sin(angle), math.cos(angle)
    for y in range(BATTLE_ICON_SIZE):
        for x in range(BATTLE_ICON_SIZE):
            dx, dy = x - 6, y - 6
            radius = dx * dx + dy * dy
            if radius > 36:
                continue
            axis = dy * cosine - dx * sine
            if radius >= 27 or 2 < radius <= 7 or abs(axis) < 0.75 and radius > 7:
                color = (32, 32, 49)
            elif radius <= 2:
                color = (255, 255, 250)
            elif axis < 0:
                color = (236, 70, 80)
            else:
                color = (245, 242, 235)
            yield (x, y, x + 1, y + 1), color


def valid_cap(value):
    return type(value) is int and 0 <= value < len(CAP_COLORS)


def _dot(first, second):
    return sum(a * b for a, b in zip(first, second))


def _cross(a, b):
    return a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]


def _unit(vector):
    length = math.sqrt(_dot(vector, vector))
    if length <= 0:
        raise ValueError("Invalid BW2 camera direction")
    return tuple(value / length for value in vector)


def project_partner(read, field, actor, *, battle=False):
    eye_camera = struct.unpack("<I", read(field + 0x10, 4))[0]
    camera = struct.unpack("<I", read(eye_camera + 0xC, 4))[0]
    mode, sine, cosine, aspect, _, near, far, _, *look = struct.unpack("<17i", read(camera, 68))
    if mode != 0 or not (0 < sine < 4096 and 0 < cosine <= 4096 and 2048 <= aspect <= 8192 and 0 < near < far):
        return None
    eye, up, target = look[:3], look[3:6], look[6:9]
    x, y, z = struct.unpack("<3i", read(actor + 0x44, 12))
    forward = _unit(tuple(t - e for t, e in zip(target, eye)))
    right = _unit(_cross(forward, up))
    vertical = _cross(right, forward)
    elevation = 0 if battle else 28 * 4096
    relative = (x - eye[0], y + elevation - eye[1], z - eye[2])
    depth = _dot(relative, forward)
    if not near < depth < far:
        return None
    scale = cosine / (sine * depth)
    projected_x = (1 + _dot(relative, right) * scale * 4096 / aspect) / 2
    sprite_top = 26 * 4096 if battle else 0
    projected_y = (1 - (_dot(relative, vertical) + sprite_top) * scale) / 2
    if 0 < projected_x < 1 and 0 < projected_y < 1:
        return projected_x, projected_y
    return None


def _screens(width, height, settings):
    if settings.get("ScreenRotation", 0) or settings.get("ScreenLayout", 0) not in (0, 1, 2):
        return None
    found = melon_screens.screen_matrices(width, height, settings)
    if found is None:
        return None
    return melon_screens.matrix_rect(found[0]), melon_screens.matrix_rect(found[1])


def upper_matrix(width, height, settings):
    found = melon_screens.screen_matrices(width, height, settings)
    return found[0] if found else None


def upper_screen(width, height, settings):
    screens = _screens(width, height, settings)
    return screens[0] if screens else None


def lower_screen(width, height, settings):
    screens = _screens(width, height, settings)
    return screens[1] if screens else None


class PartnerNameplate:
    invitation_frame = None
    battle_frame = None
    plain_name = False
    name_font = None
    name_color = (246, 245, 240)
    smooth = False
    smooth_failed = False
    name_image = None

    def __init__(self, emulator, message_handlers=None):
        import win32api
        import win32con
        import win32gui

        self.api = win32api
        self.win = win32gui
        self.constants = win32con
        self.settings_path = Path(emulator).with_name("melonDS.toml")
        self.settings = {}
        self.settings_time = 0.0
        self.settings_stamp = None
        self.viewport = None
        self.canvas = None
        self.viewport_time = 0.0
        self.on_talk = None
        self.hwnd = None
        self.bounds = None
        self.battle_body = None
        self.visible = False
        self.label = ""
        self.appearance = None
        self.font = None
        self.instance = win32api.GetModuleHandle(None)
        wnd = win32gui.WNDCLASS()
        wnd.hInstance = self.instance
        wnd.lpszClassName = f"PKLabCoopNameplate{id(self)}"
        wnd.lpfnWndProc = {win32con.WM_PAINT: self._paint, win32con.WM_NCHITTEST: self._hit_test,
                          win32con.WM_LBUTTONUP: self._talk, **(message_handlers or {})}
        self.class_name = win32gui.RegisterClass(wnd)

    def _hit_test(self, hwnd, message, wparam, position):
        if self.on_talk is None or self.appearance is None or self.bounds is None:
            return -1
        y = struct.unpack("<h", struct.pack("<H", (position >> 16) & 0xFFFF))[0]
        return 1 if y - self.bounds[1] < self.appearance[3] else -1

    def _talk(self, *_):
        if self.on_talk is not None:
            self.on_talk()
        return 0

    def _fill(self, dc, rect, color, radius=0):
        brush = self.win.CreateSolidBrush(self.api.RGB(*color))
        try:
            if not radius:
                self.win.FillRect(dc, rect, brush)
                return
            region = self.win.CreateRoundRectRgn(*rect, radius, radius)
            try:
                self.win.FillRgn(dc, region, brush)
            finally:
                self.win.DeleteObject(region)
        finally:
            self.win.DeleteObject(brush)

    def _font(self):
        if self.font is None:
            desc = self.win.LOGFONT()
            desc.lfFaceName = "Tahoma"
            desc.lfHeight = -13
            desc.lfWeight = 700
            desc.lfQuality = self.constants.NONANTIALIASED_QUALITY
            self.font = self.win.CreateFontIndirect(desc)
        return self.font

    def _name_font(self):
        if self.name_font is None:
            desc = self.win.LOGFONT()
            desc.lfFaceName = "Trebuchet MS"
            desc.lfHeight = -15
            desc.lfWeight = 400
            desc.lfQuality = self.constants.NONANTIALIASED_QUALITY
            self.name_font = self.win.CreateFontIndirect(desc)
        return self.name_font

    def _paint_plain_name(self, dc, top, width, bottom):
        win, flags = self.win, self.constants
        font = win.SelectObject(dc, self._name_font())
        text_flags = (flags.DT_CENTER | flags.DT_VCENTER | flags.DT_SINGLELINE |
                      flags.DT_NOPREFIX | flags.DT_END_ELLIPSIS)
        try:
            win.SetBkMode(dc, flags.TRANSPARENT)
            win.SetTextColor(dc, self.api.RGB(0, 0, 0))
            for dx, dy in ((-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)):
                win.DrawText(dc, self.label, -1, (3 + dx, top + dy, width - 3 + dx, bottom + dy), text_flags)
            win.SetTextColor(dc, self.api.RGB(*self.name_color))
            win.DrawText(dc, self.label, -1, (3, top, width - 3, bottom), text_flags)
        finally:
            win.SelectObject(dc, font)

    def _render_plate(self, width, height):
        from PIL import Image, ImageDraw
        image = Image.new("RGBA", (width, height))
        draw = ImageDraw.Draw(image)

        def fill(box, color):
            if box[2] > box[0] and box[3] > box[1]:
                draw.rectangle((box[0], box[1], box[2] - 1, box[3] - 1), fill=(*color, 255))

        cap, facing, unit, badge_height, gap = self.appearance
        accent = CAP_COLORS[cap] or BADGE_ACCENT
        battle = self.battle_frame is not None
        if battle:
            left = (width - BATTLE_ICON_SIZE * unit) // 2
            for (x1, y1, x2, y2), color in battle_icon_tiles(self.battle_frame):
                fill((left + x1 * unit, y1 * unit, left + x2 * unit, y2 * unit), color)
        elif self.invitation_frame is not None:
            for box, color in trade_icon_tiles(self.invitation_frame):
                fill(tuple(value * unit for value in box), color)
        if self.label:
            name_y = BATTLE_ICON_SIZE * unit + 2 if battle else 0
            name = self.name_image
            if name.width > width:
                name = render_plain_name(self.label, self.name_color, plain_name_font(), width)
            image.alpha_composite(name, ((width - name.width) // 2, name_y))
        if cap:
            x, y = width // 2, badge_height + gap
            fill((x - 3 * unit, y, x + 3 * unit, y + 3 * unit), (27, 24, 35))
            fill((x - 2 * unit, y, x + 2 * unit, y + 2 * unit), accent)
            bill = -unit if facing == 2 else unit if facing == 3 else 0
            fill((x - 3 * unit + bill, y + 2 * unit, x + 3 * unit + bill, y + 3 * unit),
                 tuple(value * 3 // 4 for value in accent))
        return image

    def _present(self, image, bounds):
        from coop_ds_walk import _Blend, _BitmapHeader, _gdi
        from ctypes import wintypes
        pixels = premultiplied_bgra(image)
        user, gdi = _gdi()
        screen = user.GetDC(None)
        if not screen:
            return False
        memory = bitmap = previous = None
        try:
            memory = gdi.CreateCompatibleDC(screen)
            if not memory:
                return False
            header = _BitmapHeader(ctypes.sizeof(_BitmapHeader), image.width, -image.height, 1, 32, 0, 0, 0, 0, 0, 0)
            bits = ctypes.c_void_p()
            bitmap = gdi.CreateDIBSection(screen, ctypes.byref(header), 0, ctypes.byref(bits), None, 0)
            if not bitmap or not bits:
                return False
            ctypes.memmove(bits, pixels, len(pixels))
            previous = gdi.SelectObject(memory, bitmap)
            if not previous:
                return False
            blend = _Blend(0, 0, PLAIN_ALPHA, 1)
            done = user.UpdateLayeredWindow(self.hwnd, screen, ctypes.byref(wintypes.POINT(*bounds[:2])),
                                            ctypes.byref(wintypes.SIZE(*bounds[2:])), memory,
                                            ctypes.byref(wintypes.POINT(0, 0)), 0, ctypes.byref(blend), 2)
            return bool(done)
        finally:
            if previous and not gdi.SelectObject(memory, previous):
                gdi.DeleteDC(memory)
                memory = None
            if bitmap:
                gdi.DeleteObject(bitmap)
            if memory:
                gdi.DeleteDC(memory)
            user.ReleaseDC(None, screen)

    def _paint(self, hwnd, *_):
        win = self.win
        flags = self.constants
        dc, paint = win.BeginPaint(hwnd)
        try:
            if self.smooth:
                return 0
            _, _, width, height = win.GetClientRect(hwnd)
            self._fill(dc, (0, 0, width, height), TRANSPARENT_KEY)
            if self.appearance is None:
                return 0
            cap, facing, unit, badge_height, gap = self.appearance
            accent = CAP_COLORS[cap] or BADGE_ACCENT
            battle = self.battle_frame is not None
            if battle:
                left = (width - BATTLE_ICON_SIZE * unit) // 2
                for (x1, y1, x2, y2), color in battle_icon_tiles(self.battle_frame):
                    self._fill(dc, (left + x1 * unit, y1 * unit, left + x2 * unit, y2 * unit), color)
            elif self.invitation_frame is not None:
                for box, color in trade_icon_tiles(self.invitation_frame):
                    self._fill(dc, tuple(value * unit for value in box), color)
            name_y = BATTLE_ICON_SIZE * unit + 2 if battle else 0
            if self.label and self.plain_name:
                self._paint_plain_name(dc, name_y, width, badge_height)
            elif self.label and badge_height:
                self._fill(dc, (0, name_y, width, badge_height - 2), DS_EDGE, 7)
                self._fill(dc, (1, name_y + 1, width - 1, badge_height - 3), DS_TRIM, 6)
                self._fill(dc, (2, name_y + 2, width - 2, badge_height - 4), DS_PAPER, 5)
                if not battle:
                    self._fill(dc, (8, name_y + 8, 12, name_y + 12), accent)
                font = win.SelectObject(dc, self._font())
                try:
                    win.SetBkMode(dc, flags.TRANSPARENT)
                    win.SetTextColor(dc, self.api.RGB(*DS_NAME))
                    win.DrawText(dc, self.label, -1, (8 if battle else 17, name_y, width - 8, badge_height - 2),
                                 (flags.DT_CENTER if battle else flags.DT_LEFT) | flags.DT_VCENTER | flags.DT_SINGLELINE |
                                 flags.DT_NOPREFIX | flags.DT_END_ELLIPSIS)
                finally:
                    win.SelectObject(dc, font)
            if cap:
                x, y = width // 2, badge_height + gap
                self._fill(dc, (x - 3 * unit, y, x + 3 * unit, y + 3 * unit), (27, 24, 35))
                self._fill(dc, (x - 2 * unit, y, x + 2 * unit, y + 2 * unit), accent)
                bill = -unit if facing == 2 else unit if facing == 3 else 0
                self._fill(dc, (x - 3 * unit + bill, y + 2 * unit, x + 3 * unit + bill, y + 3 * unit),
                           tuple(value * 3 // 4 for value in accent))
        finally:
            win.EndPaint(hwnd, paint)
        return 0

    def _read_settings(self):
        now = time.monotonic()
        if now < self.settings_time:
            return self.settings
        self.settings_time = now + 0.5
        try:
            stamp = self.settings_path.stat().st_mtime_ns
            if stamp != self.settings_stamp:
                with self.settings_path.open("rb") as file:
                    self.settings = tomllib.load(file).get("Instance0", {}).get("Window0", {})
                self.settings_stamp = stamp
        except (OSError, ValueError):
            pass
        return self.settings

    def _top_screen(self, width, height):
        return upper_screen(width, height, self._read_settings())

    def _top_matrix(self, width, height):
        return upper_matrix(width, height, self._read_settings())

    def _open(self):
        win = self.win
        flags = self.constants
        if self.hwnd and win.IsWindow(self.hwnd):
            return
        self.hide()
        styles = flags.WS_EX_LAYERED | flags.WS_EX_TRANSPARENT | flags.WS_EX_TOOLWINDOW | 0x08000000
        self.hwnd = win.CreateWindowEx(styles, self.class_name, "", flags.WS_POPUP, 0, 0, 1, 1,
                                       0, 0, self.instance, None)
        if not self.smooth:
            win.SetLayeredWindowAttributes(self.hwnd, self.api.RGB(*TRANSPARENT_KEY), PLAIN_ALPHA,
                                           flags.LWA_ALPHA | flags.LWA_COLORKEY)

    def _game_viewport(self, canvas):
        win = self.win
        now = time.monotonic()
        if canvas != self.canvas or now >= self.viewport_time:
            self.canvas = canvas
            self.viewport_time = now + 0.5
            self.viewport = None
            _, _, width, height = win.GetClientRect(canvas)

            def collect(hwnd, _):
                if win.IsWindowVisible(hwnd) and win.GetParent(hwnd) == canvas:
                    _, _, child_w, child_h = win.GetClientRect(hwnd)
                    if win.GetClassName(hwnd).startswith("Qt") and child_w >= width * 0.8 and child_h >= height * 0.8:
                        self.viewport = hwnd
                return True

            win.EnumChildWindows(canvas, collect, None)
        if self.viewport and win.IsWindowVisible(self.viewport):
            return self.viewport, 0
        return canvas, 0 if win.GetMenu(canvas) else 22

    def _stack(self, owner):
        win = self.win
        flags = self.constants
        root = win.GetAncestor(owner, 2)
        previous = win.GetWindow(root, flags.GW_HWNDPREV)
        placed = False
        while previous and win.GetClassName(previous).startswith("PKLabCoopNameplate"):
            placed |= previous == self.hwnd
            previous = win.GetWindow(previous, flags.GW_HWNDPREV)
        if previous and win.GetWindowLong(previous, flags.GWL_EXSTYLE) & flags.WS_EX_TOPMOST:
            previous = 0
        return previous or flags.HWND_TOP, placed

    def show(self, owner, canvas, projected, nickname, cap=0, facing=0, on_talk=None, *,
             invitation_frame=None, clamp_to_screen=False, battle_frame=None, plain_name=False, name_color=None):
        win = self.win
        flags = self.constants
        cap = cap if valid_cap(cap) else 0
        if not (owner and canvas and projected and (nickname or cap or invitation_frame is not None or battle_frame is not None)
                and win.IsWindowVisible(canvas)
                and win.IsWindowVisible(owner) and not win.IsIconic(owner)):
            self.hide()
            return
        viewport, menu = self._game_viewport(canvas)
        _, _, width, height = win.GetClientRect(viewport)
        origin_x, origin_y = win.ClientToScreen(viewport, (0, 0))
        screen = self._top_screen(width, height - menu)
        matrix = self._top_matrix(width, height - menu)
        turned = matrix is not None and melon_screens.rotation_of(matrix) != 0
        if screen is None and turned:
            screen = melon_screens.matrix_rect(matrix)
        if screen is None:
            self.hide()
            return
        left, top, top_width, top_height = screen
        if turned:
            top_width, top_height = 256 * math.hypot(matrix[0], matrix[1]), 192 * math.hypot(matrix[0], matrix[1])
        if min(top_width, top_height) < 70:
            self.hide()
            return
        battle = battle_frame is not None
        label = "" if invitation_frame is not None and not battle else (nickname or "")[:24]
        font = plain_name_font() if plain_name and not self.smooth_failed else None
        smooth = font is not None and plain_name_covers(font, label)
        if smooth != self.smooth and self.hwnd:
            self.hide()
            if win.IsWindow(self.hwnd):
                win.DestroyWindow(self.hwnd)
            self.hwnd = None
            self.bounds = None
        self.smooth = smooth
        self._open()
        style = win.GetWindowLong(self.hwnd, flags.GWL_EXSTYLE)
        transparent = bool(style & flags.WS_EX_TRANSPARENT)
        if transparent == bool(on_talk):
            win.SetWindowLong(self.hwnd, flags.GWL_EXSTYLE, style ^ flags.WS_EX_TRANSPARENT)
        self.on_talk = on_talk
        icon_size = ((BATTLE_ICON_SIZE, BATTLE_ICON_SIZE) if battle_frame is not None
                     else TRADE_ICON_SIZE if invitation_frame is not None else None)
        unit = max(1, round(top_width / 256))
        icon_height = icon_size[1] * unit if icon_size else 0
        color = PartnerNameplate.name_color
        if isinstance(name_color, str) and len(name_color) == 7 and name_color.startswith("#"):
            try:
                rgb = tuple(bytes.fromhex(name_color[1:]))
                if len(rgb) == 3:
                    color = (254, 0, 255) if rgb == TRANSPARENT_KEY else rgb
            except ValueError:
                pass
        if smooth and label and (self.name_image is None or (label, color) != (self.label, self.name_color)
                                 or not self.visible):
            self.name_image = render_plain_name(label, color, font)
        plain_height = self.name_image.height if smooth and label else 19
        name_height = (plain_height if plain_name else 22) + (2 if battle else 0)
        badge_height = icon_height + (name_height if label else 0)
        gap = max(1, round(2 * top_width / 256)) if battle_frame is not None else 11 * unit if badge_height else 0
        appearance = cap, facing if cap else 0, unit, badge_height, gap
        style_changed = self.plain_name != plain_name
        changed = style_changed or self.name_color != color or (label, appearance, invitation_frame, battle_frame) != (
            self.label, self.appearance, self.invitation_frame, self.battle_frame)
        self.invitation_frame = invitation_frame
        self.battle_frame = battle_frame
        self.plain_name = plain_name
        self.name_color = color
        if smooth and label:
            self.label_width = self.name_image.width
        elif label and (self.bounds is None or label != self.label or style_changed):
            dc = win.GetDC(self.hwnd)
            font = win.SelectObject(dc, self._name_font() if plain_name else self._font())
            try:
                text_width, _ = win.GetTextExtentPoint32(dc, label)
                self.label_width = text_width + (8 if plain_name else 26)
            finally:
                win.SelectObject(dc, font)
                win.ReleaseDC(self.hwnd, dc)
        self.label, self.appearance = label, appearance
        icon_width = icon_size[0] * unit if icon_size else 0
        width = max(icon_width, min(self.label_width, round(top_width)) if label else 0)
        height = badge_height + (gap + 3 * unit if cap else 0)
        px, py = projected
        if battle:
            width = max(icon_width, min(width, math.floor(2 * min(px, 1 - px) * top_width)))
        x, y = px * top_width - width / 2, py * top_height - badge_height - gap
        if turned:
            wx, wy = melon_screens.to_window(matrix, px * 256, py * 192)
            x, y = wx - left - width / 2, wy - top - badge_height - gap
            if not (0 <= px <= 1 and 0 <= py <= 1):
                self.hide()
                return
        elif (icon_size and battle_frame is None) or clamp_to_screen:
            x = max(0, min(x, top_width - width))
            y = max(0, min(y, top_height - height))
        elif x < 0 or x + width > top_width or y < 0:
            self.hide()
            return
        bounds = (round(origin_x + left + x), round(origin_y + menu + top + y), width, height)
        self.battle_body = (origin_x + left + px * top_width, origin_y + menu + top + py * top_height,
                            top_width / 256, origin_y + menu + top + top_height) if battle_frame is not None else None
        after, placed = self._stack(owner)
        if smooth and (changed or not self.visible or bounds[2:] != (self.bounds or (0, 0, 0, 0))[2:]):
            try:
                presented = self._present(self._render_plate(*bounds[2:]), bounds)
            except Exception:
                presented = False
            if not presented:
                self.smooth_failed = True
                self.hide()
                return
        if bounds != self.bounds or not self.visible or not placed:
            win.SetWindowPos(self.hwnd, after, *bounds, flags.SWP_NOACTIVATE | flags.SWP_SHOWWINDOW)
            self.bounds = bounds
        if not smooth and (changed or not self.visible):
            win.InvalidateRect(self.hwnd, None, False)
        self.visible = True
        win.PumpWaitingMessages()

    def hide(self):
        if self.hwnd and self.visible and self.win.IsWindow(self.hwnd):
            self.win.ShowWindow(self.hwnd, self.constants.SW_HIDE)
        self.visible = False
        self.on_talk = None
        self.battle_body = None

    def close(self):
        if self.class_name is None:
            return
        self.hide()
        if self.hwnd and self.win.IsWindow(self.hwnd):
            self.win.DestroyWindow(self.hwnd)
        self.hwnd = None
        self.bounds = None
        self.win.UnregisterClass(self.class_name, self.instance)
        self.class_name = None
        if self.font is not None:
            self.win.DeleteObject(self.font)
            self.font = None
        if self.name_font is not None:
            self.win.DeleteObject(self.name_font)
            self.name_font = None



BATTLE_GROUP = "battle_group"
BATTLE_GROUP_LABEL = "Tchat du combat"


class BattleChatToast(PartnerNameplate):
    duration = 4
    row_height = 62
    gap = 5
    group_height = 32
    group_button = False
    draw_group = False

    def __init__(self, emulator):
        super().__init__(emulator)
        self.messages = {}

    def show_pending(self, now, owner, canvas, notices, reply=None, *, group=False):
        self.group_button = bool(group and reply and notices is not None)
        if notices is None:
            self.messages.clear()
        else:
            for peer, (deadline, _) in tuple(self.messages.items()):
                if now >= deadline:
                    del self.messages[peer]
            while True:
                try:
                    message = notices.popleft()
                except IndexError:
                    break
                peer = message["peer"]
                self.messages.pop(peer, None)
                self.messages[peer] = now + self.duration, message
        if self.messages or self.group_button:
            latest = [message for _, message in reversed(self.messages.values())]
            self.show_message(owner, canvas, latest[:3], reply)
        else:
            self.hide()

    def _ds_box(self, dc, rect):
        x0, y0, x1, y1 = rect
        self._fill(dc, rect, DS_EDGE, 8)
        self._fill(dc, (x0 + 1, y0 + 1, x1 - 1, y1 - 1), DS_TRIM, 7)
        self._fill(dc, (x0 + 3, y0 + 3, x1 - 3, y1 - 3), (222, 213, 222), 5)
        self._fill(dc, (x0 + 4, y0 + 4, x1 - 4, y1 - 4), DS_PAPER, 4)

    def _row_at(self, y):
        if self.group_button:
            if self.on_talk is not None and 0 <= y < self.group_height:
                return BATTLE_GROUP
            y -= self.group_height + self.gap
        index, offset = divmod(y, self.row_height + self.gap)
        if self.on_talk is not None and 0 <= index < len(self.label) and offset < self.row_height:
            return self.label[index][0]
        return None

    def _hit_test(self, hwnd, message, wparam, position):
        if self.bounds is None:
            return -1
        y = struct.unpack("<h", struct.pack("<H", (position >> 16) & 0xFFFF))[0]
        return 1 if self._row_at(y - self.bounds[1]) is not None else -1

    def _talk(self, hwnd, message, wparam, position):
        y = struct.unpack("<h", struct.pack("<H", (position >> 16) & 0xFFFF))[0]
        if (peer := self._row_at(y)) is not None:
            self.on_talk(peer)
        return 0

    def show_message(self, owner, canvas, messages, reply):
        win, flags = self.win, self.constants
        if not (owner and canvas and win.IsWindowVisible(canvas) and not win.IsIconic(owner)):
            self.hide()
            return
        viewport, menu = self._game_viewport(canvas)
        origin_x, origin_y = win.ClientToScreen(viewport, (0, 0))
        _, _, width, height = win.GetClientRect(viewport)
        if width < 132 or height < 110:
            self.hide()
            return
        self._open()
        style = win.GetWindowLong(self.hwnd, flags.GWL_EXSTYLE)
        if bool(style & flags.WS_EX_TRANSPARENT) == bool(reply):
            win.SetWindowLong(self.hwnd, flags.GWL_EXSTYLE, style ^ flags.WS_EX_TRANSPARENT)
        self.on_talk = reply
        toast_width = min(380, width - 24)
        header = self.group_height + self.gap if self.group_button else 0
        count = max(0, (height - menu - 24 - header + self.gap) // (self.row_height + self.gap))
        content = tuple((msg["peer"], msg["nickname"], " ".join(msg["body"].split())) for msg in messages[:count])
        toast_height = header + len(content) * (self.row_height + self.gap) - self.gap
        if toast_height <= 0:
            self.hide()
            return
        bounds = (origin_x + width - toast_width - 12, origin_y + menu + 12, toast_width, toast_height)
        after, placed = self._stack(owner)
        if self.bounds != bounds or not self.visible or not placed:
            win.SetWindowPos(self.hwnd, after, *bounds, flags.SWP_NOACTIVATE | flags.SWP_SHOWWINDOW)
            self.bounds = bounds
        if content != self.label or self.draw_group != self.group_button or not self.visible:
            self.label = content
            self.draw_group = self.group_button
            win.InvalidateRect(self.hwnd, None, False)
        self.visible = True
        win.PumpWaitingMessages()

    def _paint(self, hwnd, *_):
        win, flags = self.win, self.constants
        dc, paint = win.BeginPaint(hwnd)
        try:
            _, _, width, height = win.GetClientRect(hwnd)
            self._fill(dc, (0, 0, width, height), TRANSPARENT_KEY)
            font = win.SelectObject(dc, self._font())
            try:
                win.SetBkMode(dc, flags.TRANSPARENT)
                text_flags = flags.DT_SINGLELINE | flags.DT_END_ELLIPSIS | flags.DT_NOPREFIX
                header = 0
                if self.draw_group:
                    self._ds_box(dc, (0, 0, width, self.group_height))
                    win.SetTextColor(dc, self.api.RGB(*DS_NAME))
                    win.DrawText(dc, BATTLE_GROUP_LABEL, -1, (12, 7, width - 12, 25), text_flags)
                    header = self.group_height + self.gap
                for index, (_, name, body) in enumerate(self.label):
                    top = header + index * (self.row_height + self.gap)
                    bottom = top + self.row_height
                    self._ds_box(dc, (0, top, width, bottom))
                    win.SetTextColor(dc, self.api.RGB(*DS_NAME))
                    win.DrawText(dc, name, -1, (12, top + 7, width - 32, top + 25), text_flags)
                    if self.on_talk is not None:
                        win.DrawText(dc, "↩", -1, (width - 27, top + 7, width - 9, top + 25), text_flags)
                    win.SetTextColor(dc, self.api.RGB(*DS_INK))
                    win.DrawText(dc, body, -1, (12, top + 27, width - 12, bottom - 5),
                                 flags.DT_WORDBREAK | flags.DT_END_ELLIPSIS | flags.DT_NOPREFIX)
            finally:
                win.SelectObject(dc, font)
        finally:
            win.EndPaint(hwnd, paint)
        return 0

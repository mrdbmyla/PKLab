import math
from pathlib import Path
import struct
import time
import tomllib


def _dot(first, second):
    return sum(a * b for a, b in zip(first, second))


def _cross(a, b):
    return a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]


def _unit(vector):
    length = math.sqrt(_dot(vector, vector))
    if length <= 0:
        raise ValueError("Invalid BW2 camera direction")
    return tuple(value / length for value in vector)


def project_partner(read, field, actor):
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
    relative = (x - eye[0], y + 28 * 4096 - eye[1], z - eye[2])
    depth = _dot(relative, forward)
    if not near < depth < far:
        return None
    scale = cosine / (sine * depth)
    projected_x = (1 + _dot(relative, right) * scale * 4096 / aspect) / 2
    projected_y = (1 - _dot(relative, vertical) * scale) / 2
    if 0 < projected_x < 1 and 0 < projected_y < 1:
        return projected_x, projected_y
    return None


def upper_screen(width, height, settings):
    layout = settings.get("ScreenLayout", 0)
    sizing = settings.get("ScreenSizing", 0)
    if (layout not in (0, 1, 2) or sizing not in (0, 4) or settings.get("ScreenRotation", 0)
            or settings.get("ScreenAspectTop", 0) or settings.get("ScreenAspectBot", 0)):
        return None
    gap = max(0, min(256, int(settings.get("ScreenGap", 0))))
    single = sizing == 4
    swapped = bool(settings.get("ScreenSwap", False))
    if single and swapped:
        return None
    horizontal = layout == 2
    canvas_w = 256 if single or not horizontal else 512 + gap
    canvas_h = 192 if single or horizontal else 384 + gap
    scale = min(width / canvas_w, height / canvas_h)
    if settings.get("IntegerScaling", False) and scale >= 1:
        scale = math.floor(scale)
    left = (width - canvas_w * scale) / 2
    top = (height - canvas_h * scale) / 2
    if swapped:
        if horizontal:
            left += (256 + gap) * scale
        else:
            top += (192 + gap) * scale
    return left, top, 256 * scale, 192 * scale


class PartnerNameplate:
    def __init__(self, emulator):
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
        self.hwnd = None
        self.owner = None
        self.bounds = None
        self.visible = False
        self.label = ""
        self.instance = win32api.GetModuleHandle(None)
        wnd = win32gui.WNDCLASS()
        wnd.hInstance = self.instance
        wnd.lpszClassName = f"PKLabCoopNameplate{id(self)}"
        wnd.lpfnWndProc = {win32con.WM_PAINT: self._paint, win32con.WM_NCHITTEST: lambda *_: -1}
        self.class_name = win32gui.RegisterClass(wnd)

    def _paint(self, hwnd, *_):
        win = self.win
        flags = self.constants
        dc, paint = win.BeginPaint(hwnd)
        brush = win.CreateSolidBrush(self.api.RGB(26, 34, 48))
        try:
            rect = win.GetClientRect(hwnd)
            win.FillRect(dc, rect, brush)
            win.SetBkMode(dc, flags.TRANSPARENT)
            win.SetTextColor(dc, self.api.RGB(255, 255, 255))
            win.DrawText(dc, self.label, -1, rect,
                         flags.DT_CENTER | flags.DT_VCENTER | flags.DT_SINGLELINE | flags.DT_NOPREFIX)
        finally:
            win.DeleteObject(brush)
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

    def _open(self, owner):
        win = self.win
        flags = self.constants
        if self.hwnd and owner == self.owner and win.IsWindow(self.hwnd):
            return
        self.hide()
        if self.hwnd and win.IsWindow(self.hwnd):
            win.DestroyWindow(self.hwnd)
        styles = flags.WS_EX_LAYERED | flags.WS_EX_TRANSPARENT | flags.WS_EX_TOOLWINDOW | 0x08000000
        self.hwnd = win.CreateWindowEx(styles, self.class_name, "", flags.WS_POPUP, 0, 0, 1, 1,
                                       owner, 0, self.instance, None)
        win.SetLayeredWindowAttributes(self.hwnd, 0, 235, flags.LWA_ALPHA)
        self.owner = owner

    def show(self, owner, canvas, projected, nickname):
        win = self.win
        flags = self.constants
        foreground = win.GetForegroundWindow()
        if not (owner and canvas and projected and nickname and foreground and win.IsWindowVisible(canvas)
                and win.GetAncestor(foreground, 2) == owner):
            self.hide()
            return
        _, _, width, height = win.GetClientRect(canvas)
        origin_x, origin_y = win.ClientToScreen(canvas, (0, 0))
        menu = 0 if win.GetMenu(canvas) else 22
        screen = upper_screen(width, height - menu, self._read_settings())
        if screen is None:
            self.hide()
            return
        left, top, top_width, top_height = screen
        if min(top_width, top_height) < 70:
            self.hide()
            return
        self._open(owner)
        label = nickname[:24]
        changed = label != self.label
        self.label = label
        if changed or self.bounds is None:
            dc = win.GetDC(self.hwnd)
            try:
                text_width, text_height = win.GetTextExtentPoint32(dc, label)
            finally:
                win.ReleaseDC(self.hwnd, dc)
            self.label_size = text_width + 16, text_height + 6
        width, height = self.label_size
        px, py = projected
        if px * top_width < width / 2 or (1 - px) * top_width < width / 2 or py * top_height < height:
            self.hide()
            return
        bounds = (round(origin_x + left + px * top_width - width / 2),
                  round(origin_y + menu + top + py * top_height - height), width, height)
        if bounds != self.bounds or not self.visible:
            win.SetWindowPos(self.hwnd, flags.HWND_TOP, *bounds, flags.SWP_NOACTIVATE | flags.SWP_SHOWWINDOW)
            self.bounds = bounds
        if changed or not self.visible:
            win.InvalidateRect(self.hwnd, None, False)
        self.visible = True
        win.PumpWaitingMessages()

    def hide(self):
        if self.hwnd and self.visible and self.win.IsWindow(self.hwnd):
            self.win.ShowWindow(self.hwnd, self.constants.SW_HIDE)
        self.visible = False

    def close(self):
        if self.class_name is None:
            return
        self.hide()
        if self.hwnd and self.win.IsWindow(self.hwnd):
            self.win.DestroyWindow(self.hwnd)
        self.win.UnregisterClass(self.class_name, self.instance)
        self.class_name = None

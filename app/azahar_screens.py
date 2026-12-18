import configparser
import os
import time
from pathlib import Path

TOP = (400, 240)
BOTTOM = (320, 240)
DEFAULT, SINGLE, LARGE, SIDE, SEPARATE, HYBRID, CUSTOM = range(7)


def config_path(emulator):
    portable = Path(emulator).parent / "user" / "config" / "qt-config.ini"
    if portable.exists():
        return portable
    return Path(os.environ.get("APPDATA") or "") / "Azahar" / "config" / "qt-config.ini"


def read_settings(path):
    parser = configparser.ConfigParser(strict=False, interpolation=None)
    try:
        parser.read(path, encoding="utf-8")
    except (OSError, UnicodeError, configparser.Error):
        return {}
    if not parser.has_section("Layout"):
        return {}
    return {key: value.strip() for key, value in parser["Layout"].items() if "\\" not in key}


def _flag(settings, key):
    return settings.get(key, "false").lower() == "true"


def _number(settings, key, default):
    try:
        return float(settings.get(key, default))
    except ValueError:
        return float(default)


def _fit(left, top, width, height, aspect):
    if width <= 0 or height <= 0:
        return None
    if height / width > aspect:
        shown_w, shown_h = width, width * aspect
    else:
        shown_w, shown_h = height / aspect, height
    return left, top, shown_w, shown_h


def top_rect(width, height, settings):
    if width < 16 or height < 16 or _flag(settings, "upright_screen"):
        return None
    swapped = _flag(settings, "swap_screen")
    if _flag(settings, "custom_layout"):
        option = CUSTOM
    else:
        option = int(_number(settings, "layout_option", 0))
    top_aspect = TOP[1] / TOP[0]
    if option == CUSTOM:
        left = _number(settings, "custom_top_x", 0)
        top = _number(settings, "custom_top_y", 0)
        return left, top, _number(settings, "custom_top_width", 800), _number(settings, "custom_top_height", 480)
    if option in (SINGLE, SEPARATE):
        if swapped and option == SINGLE:
            return None
        fit = _fit(0, 0, width, height, top_aspect)
        return (width - fit[2]) / 2, (height - fit[3]) / 2, fit[2], fit[3]
    if option == DEFAULT:
        half = height / 2
        fit = _fit(0, 0, width, half, top_aspect)
        shown_w, shown_h = fit[2], fit[3]
        left = (width - shown_w) / 2
        if height / width < 2 * top_aspect:
            top = half if swapped else 0.0
        else:
            top = half if swapped else half - shown_h
        return left, top, shown_w, shown_h
    if option == SIDE:
        total_w = TOP[0] + BOTTOM[0]
        fit = _fit(0, 0, width, height, TOP[1] / total_w)
        scale = fit[2] / total_w
        left0 = (width - fit[2]) / 2
        top0 = (height - fit[3]) / 2
        left = left0 + (BOTTOM[0] * scale if swapped else 0)
        return left, top0, TOP[0] * scale, TOP[1] * scale
    if option in (LARGE, HYBRID):
        if swapped:
            return None
        factor = max(1.0, _number(settings, "large_screen_proportion", 4))
        total_w = TOP[0] + BOTTOM[0] / factor
        fit = _fit(0, 0, width, height, TOP[1] / total_w)
        scale = fit[2] / total_w
        left0 = (width - fit[2]) / 2
        top0 = (height - fit[3]) / 2
        return left0, top0, TOP[0] * scale, TOP[1] * scale
    return None


class Layout:
    def __init__(self, emulator):
        self.path = config_path(emulator)
        self.settings = {}
        self.stamp = None
        self.checked = 0.0

    def current(self):
        now = time.monotonic()
        if now >= self.checked:
            self.checked = now + 0.5
            try:
                stamp = self.path.stat().st_mtime_ns
            except OSError:
                stamp = None
            if stamp != self.stamp:
                self.stamp = stamp
                self.settings = read_settings(self.path) if stamp is not None else {}
        return self.settings

    def top(self, width, height):
        return top_rect(width, height, self.current())


def find_viewport(win, canvas):
    best = None
    _, _, width, height = win.GetClientRect(canvas)

    def collect(hwnd, _):
        nonlocal best
        if not win.IsWindowVisible(hwnd) or not win.GetClassName(hwnd).startswith("Qt"):
            return True
        _, _, child_w, child_h = win.GetClientRect(hwnd)
        if child_w >= width * 0.8 and child_h >= height * 0.6:
            area = child_w * child_h
            if best is None or area > best[0]:
                best = (area, hwnd)
        return True

    try:
        win.EnumChildWindows(canvas, collect, None)
    except Exception:
        return canvas
    return best[1] if best else canvas

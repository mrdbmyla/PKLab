import ctypes
import math
import re
from ctypes import wintypes

import azahar_screens


QT_KEYS = {0x01000004: 0x0D, 0x01000005: 0x0D, 0x01000012: 0x25, 0x01000013: 0x26, 0x01000014: 0x27,
           0x01000015: 0x28, 0x01000020: 0x10, 0x01000021: 0x11, 0x01000023: 0x12}
FACES = {1: (0, 1), 2: (0, -1), 3: (-1, 0), 4: (1, 0)}


class Edge:
    def __init__(self):
        self.down = False

    def press(self, down):
        rising = bool(down) and not self.down
        self.down = bool(down)
        return rising


def facing_partner(local, face, partners, reach, close=0.0):
    if local is None or local[0] is None or local[1] is None:
        return None
    fx, fy = face or (0, 0)
    best = None
    for partner in partners:
        if not partner.get("here") or partner.get("battle") or partner.get("x") is None or partner.get("y") is None:
            continue
        dx, dy = partner["x"] - local[0], partner["y"] - local[1]
        distance = math.hypot(dx, dy)
        if distance > reach:
            continue
        if distance > max(close, reach * 0.25) and (dx * fx + dy * fy) / distance < 0.7:
            continue
        if best is None or distance < best[0]:
            best = distance, partner["peer"]
    return best[1] if best else None


class _GuiThreadInfo(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("flags", wintypes.DWORD), ("active", wintypes.HWND),
                ("focus", wintypes.HWND), ("capture", wintypes.HWND), ("menu", wintypes.HWND),
                ("move", wintypes.HWND), ("caret", wintypes.HWND), ("rect", wintypes.RECT)]


def focus_pid():
    user = ctypes.windll.user32
    user.GetForegroundWindow.restype = wintypes.HWND
    foreground = user.GetForegroundWindow()
    if not foreground:
        return None
    thread = user.GetWindowThreadProcessId(foreground, None)
    info = _GuiThreadInfo(ctypes.sizeof(_GuiThreadInfo))
    target = foreground
    if user.GetGUIThreadInfo(thread, ctypes.byref(info)) and info.focus:
        target = info.focus
    pid = wintypes.DWORD()
    user.GetWindowThreadProcessId(target, ctypes.byref(pid))
    return pid.value


def azahar_a_key(emulator):
    try:
        text = azahar_screens.config_path(emulator).read_text(encoding="utf-8", errors="replace")
    except OSError:
        return None
    found = re.search(r"^profile=(\d+)\s*$", text, re.M)
    index = int(found.group(1)) + 1 if found else 1
    binding = re.search(rf'^profiles\\{index}\\button_a="?([^"\r\n]*)', text, re.M)
    if binding is None or "engine:keyboard" not in binding.group(1):
        return None
    code = re.search(r"code:(\d+)", binding.group(1))
    if code is None:
        return None
    value = int(code.group(1))
    if 0x20 <= value <= 0x5A:
        return value
    return QT_KEYS.get(value)


def key_down(vk):
    return bool(vk) and bool(ctypes.windll.user32.GetAsyncKeyState(vk) & 0x8000)


def yaw_vector(yaw):
    return math.sin(yaw), math.cos(yaw)

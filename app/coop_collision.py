import json
import os
import struct
import threading


DIRS = ((4, 1, 0), (5, -1, 0), (6, 0, -1), (7, 0, 1))
BUTTONS = 12
RELEASED = 0xFFF

_settings_lock = threading.Lock()
_settings = {}


def _path(base):
    return os.path.join(base, "coop_collision.json")


def enabled(base):
    path = _path(base)
    try:
        stamp = os.stat(path).st_mtime_ns
    except OSError:
        return True
    with _settings_lock:
        cached = _settings.get(path)
        if cached is not None and cached[0] == stamp:
            return cached[1]
    try:
        with open(path, encoding="utf-8") as file:
            value = json.load(file).get("enabled") is not False
    except (OSError, ValueError, AttributeError):
        value = True
    with _settings_lock:
        _settings[path] = stamp, value
    return value


def set_enabled(base, value):
    path = _path(base)
    temporary = path + ".tmp"
    with open(temporary, "w", encoding="utf-8") as file:
        json.dump({"enabled": bool(value)}, file)
    os.replace(temporary, path)
    with _settings_lock:
        _settings.pop(path, None)
    return bool(value)


def occupied(partners):
    return {(int(p["x"]), int(p["y"])) for p in partners
            if p.get("here") and not p.get("battle") and p.get("x") is not None and p.get("y") is not None}


def blocked(local, partners):
    if local is None or local[0] is None or local[1] is None:
        return frozenset()
    x, y = int(local[0]), int(local[1])
    taken = occupied(partners)
    return frozenset(bit for bit, dx, dy in DIRS if (x + dx, y + dy) in taken)


class MelonKeys:
    def __init__(self, pm, address, length):
        self.pm = pm
        self.address = address
        self.mask = address + length + 48
        self.saved = {}
        self.paused = False
        self.lock = threading.Lock()
        masks = struct.unpack("<II24xI", pm.read_bytes(self.mask, 36))
        if any(value > RELEASED for value in masks):
            raise ValueError("melonDS key state not found")

    def held(self):
        try:
            value = struct.unpack("<I", self.pm.read_bytes(self.mask + 32, 4))[0]
        except Exception:
            return None
        return value if value <= RELEASED else None

    def _slots(self, bit):
        return self.address + bit * 4, self.address + (BUTTONS + bit) * 4

    def _release_bit(self, bit):
        for offset in (0, 4, 32):
            value = struct.unpack("<I", self.pm.read_bytes(self.mask + offset, 4))[0]
            if value <= RELEASED and not value & (1 << bit):
                self.pm.write_bytes(self.mask + offset, struct.pack("<I", value | (1 << bit)), 4)

    def _unblock(self, bit):
        saved = self.saved.pop(bit)
        for slot, value in zip(self._slots(bit), saved):
            if self.pm.read_bytes(slot, 4) == b"\xff\xff\xff\xff":
                self.pm.write_bytes(slot, value, 4)

    def apply(self, bits):
        with self.lock:
            if self.paused:
                return
            for bit in tuple(self.saved):
                if bit not in bits:
                    self._unblock(bit)
            for bit in bits:
                if bit in self.saved:
                    continue
                slots = self._slots(bit)
                values = tuple(self.pm.read_bytes(slot, 4) for slot in slots)
                if all(value == b"\xff\xff\xff\xff" for value in values):
                    continue
                self.saved[bit] = values
                for slot in slots:
                    self.pm.write_bytes(slot, b"\xff\xff\xff\xff", 4)
                self._release_bit(bit)

    def release(self, pause=False):
        with self.lock:
            for bit in tuple(self.saved):
                try:
                    self._unblock(bit)
                except Exception:
                    self.saved.pop(bit, None)
            if pause:
                self.paused = True

    def resume(self):
        with self.lock:
            self.paused = False

    def close(self):
        self.release(pause=True)
        try:
            self.pm.close_process()
        except Exception:
            pass

import struct
import threading

from gen4_maps import _narc_files, _rom_file


GEN4_WATER = frozenset((0x10, 0x13, 0x15))
GEN5_WATER = frozenset((2, 22, 86))
_PT = ("fielddata/mapmatrix/map_matrix.narc", "fielddata/land_data/land_data.narc", False)
_DP = ("fielddata/mapmatrix/map_matrix.narc", "fielddata/land_data/land_data_release.narc", False)
_HGSS = ("a/0/4/1", "a/0/6/5", True)
GEN4 = {"ADA": _DP, "APA": _DP, "CPU": _PT, "IPK": _HGSS, "IPG": _HGSS}
GEN5 = {"IRA", "IRB", "IRE", "IRD"}


def _gen4_matrix(data):
    w, h, has_headers, has_heights, name_length = data[:5]
    pointer = 5 + name_length
    headers = None
    if has_headers:
        headers = struct.unpack_from(f"<{w * h}H", data, pointer)
        pointer += 2 * w * h
    if has_heights:
        pointer += w * h
    lands = struct.unpack_from(f"<{w * h}H", data, pointer)
    return w, h, headers, lands


def _gen4_land(block, hgss):
    base = 0x10
    if hgss and struct.unpack_from("<H", block, 0x10)[0] == 0x1234:
        base = 0x14 + struct.unpack_from("<H", block, 0x12)[0]
    return [value & 0xFF for value in struct.unpack_from("<1024H", block, base)]


def _gen5_layers(block):
    if len(block) < 8:
        return []
    count = struct.unpack_from("<H", block, 2)[0]
    if not 1 <= count <= 8 or len(block) < 4 + 4 * (count + 1):
        return []
    offsets = struct.unpack_from(f"<{count + 1}I", block, 4)
    layers = []
    for start in offsets[1:count]:
        if start + 4 + 8192 <= len(block) and struct.unpack_from("<HH", block, start) == (32, 32):
            values = struct.unpack_from("<4096H", block, start + 4)
            layers.append(values[3::4])
    return layers


class WaterMap:
    def __init__(self, rom_path):
        self.rom_path = rom_path
        self.code = None
        self.state = None
        self.lock = threading.Lock()
        self.cells = {}

    def _load(self):
        try:
            with open(self.rom_path, "rb") as file:
                rom = file.read()
            code = rom[0xC:0xF].decode("latin-1")
            if code in GEN4:
                matrix_path, land_path, hgss = GEN4[code]
                matrix = _gen4_matrix(_narc_files(_rom_file(rom, matrix_path))[0])
                state = {"gen": 4, "matrix": matrix, "lands": _narc_files(_rom_file(rom, land_path)), "hgss": hgss,
                         "outdoor": frozenset(matrix[2] or ())}
            elif code in GEN5:
                zones = _narc_files(_rom_file(rom, "a/0/1/2"))[0]
                state = {"gen": 5, "zones": zones, "matrices": _narc_files(_rom_file(rom, "a/0/0/9")),
                         "blocks": _narc_files(_rom_file(rom, "a/0/0/8"))}
            else:
                state = {}
        except Exception:
            state = {}
        with self.lock:
            self.state = state

    def _ready(self):
        with self.lock:
            if self.state is None:
                self.state = False
                threading.Thread(target=self._load, daemon=True).start()
            return self.state or None

    def _cell(self, state, zone, cx, cy):
        key = (zone, cx, cy)
        if key in self.cells:
            return self.cells[key]
        values = None
        if state["gen"] == 4:
            w, h, headers, lands = state["matrix"]
            if 0 <= cx < w and 0 <= cy < h and (headers is None or zone in state["outdoor"]):
                land = lands[cy * w + cx]
                if land < len(state["lands"]):
                    behaviours = _gen4_land(state["lands"][land], state["hgss"])
                    values = [value in GEN4_WATER for value in behaviours]
        else:
            zones = state["zones"]
            if 48 * zone + 48 <= len(zones):
                index = struct.unpack_from("<H", zones, 48 * zone + 4)[0]
                if index < len(state["matrices"]):
                    data = state["matrices"][index]
                    _, w, h = struct.unpack_from("<IHH", data, 0)
                    if 0 <= cx < w and 0 <= cy < h:
                        block = struct.unpack_from("<I", data, 8 + 4 * (cy * w + cx))[0]
                        if block < len(state["blocks"]):
                            layers = _gen5_layers(state["blocks"][block])
                            if layers:
                                values = [all(layer[i] in GEN5_WATER for layer in layers) for i in range(1024)]
        if len(self.cells) > 256:
            self.cells.clear()
        self.cells[key] = values
        return values

    def is_water(self, zone, x, y):
        state = self._ready()
        if not state or zone is None or x is None or y is None:
            return False
        try:
            values = self._cell(state, int(zone), int(x) // 32, int(y) // 32)
        except (struct.error, IndexError, ValueError):
            return False
        return bool(values and values[(int(y) % 32) * 32 + int(x) % 32])

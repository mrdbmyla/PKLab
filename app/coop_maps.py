import os
import struct
import threading

_lock = threading.Lock()
_tables = {}
_pending = set()

GEN2_GROUPS = 26


def _rom_key(path):
    try:
        stat = os.stat(path)
    except OSError:
        return None
    return os.path.realpath(path), stat.st_size, stat.st_mtime_ns


def _background(key, build):
    with _lock:
        if key in _tables:
            return _tables[key]
        if key in _pending:
            return None
        _pending.add(key)

    def run():
        try:
            value = build()
        except Exception:
            value = False
        with _lock:
            _tables[key] = value
            _pending.discard(key)

    threading.Thread(target=run, daemon=True).start()
    return None


def _gba_ptr(rom, offset):
    if offset is None or offset < 0 or offset + 4 > len(rom):
        return None
    value = struct.unpack_from("<I", rom, offset)[0]
    return value - 0x08000000 if 0x08000000 <= value < 0x08000000 + len(rom) else None


def _gen3_header(rom, header):
    if header is None or header + 0x1C > len(rom):
        return None
    layout, events, scripts = _gba_ptr(rom, header), _gba_ptr(rom, header + 4), _gba_ptr(rom, header + 8)
    raw = struct.unpack_from("<I", rom, header + 12)[0]
    connections = _gba_ptr(rom, header + 12)
    if layout is None or events is None or scripts is None or layout + 8 > len(rom) or (raw and connections is None):
        return None
    width, height = struct.unpack_from("<ii", rom, layout)
    if not (1 <= width <= 255 and 1 <= height <= 255):
        return None
    return width, height, connections


def _gen3_groups(rom):
    best = None
    view = memoryview(rom)
    for offset in range(3, len(rom) - 40, 4):
        if view[offset] != 8:
            continue
        start = offset - 3
        first = _gba_ptr(rom, start)
        if first is None or _gen3_header(rom, _gba_ptr(rom, first)) is None:
            continue
        count = 0
        while count < 64:
            group = _gba_ptr(rom, start + 4 * count)
            if group is None or _gen3_header(rom, _gba_ptr(rom, group)) is None:
                break
            count += 1
        if count >= 20 and (best is None or count > best[1]):
            best = start, count
    if best is None:
        return None
    start, count = best
    groups = [_gba_ptr(rom, start + 4 * g) for g in range(count)]
    maps = {}
    for g, base in enumerate(groups):
        limit = groups[g + 1] if g + 1 < count and groups[g + 1] > base else base + 4 * 160
        n = 0
        while base + 4 * n < limit and n < 160:
            info = _gen3_header(rom, _gba_ptr(rom, base + 4 * n))
            if info is None:
                break
            maps[(g, n)] = info
            n += 1
    links = {}
    for key, (width, height, connections) in maps.items():
        out = {}
        if connections is not None and connections + 8 <= len(rom):
            total = struct.unpack_from("<i", rom, connections)[0]
            items = _gba_ptr(rom, connections + 4)
            if items is not None and 0 < total <= 8:
                for k in range(total):
                    entry = items + 12 * k
                    if entry + 12 > len(rom):
                        break
                    direction = rom[entry]
                    shift = struct.unpack_from("<i", rom, entry + 4)[0]
                    other = (rom[entry + 8], rom[entry + 9])
                    if other not in maps or other == key:
                        continue
                    ow, oh = maps[other][0], maps[other][1]
                    if direction == 1:
                        out[other] = (shift, height)
                    elif direction == 2:
                        out[other] = (shift, -oh)
                    elif direction == 3:
                        out[other] = (-ow, shift)
                    elif direction == 4:
                        out[other] = (width, shift)
        links[key] = out
    return links


def _gen2_groups(rom):
    for offset in range(0, len(rom) - 2 * GEN2_GROUPS):
        if (rom[offset] | rom[offset + 1] << 8) != (offset % 0x4000) + 0x4000 + 2 * GEN2_GROUPS:
            continue
        bank = offset // 0x4000
        pointers = [rom[offset + 2 * k] | rom[offset + 2 * k + 1] << 8 for k in range(GEN2_GROUPS)]
        if not all(0x4000 <= p < 0x8000 for p in pointers):
            continue
        if any(b - a <= 0 or (b - a) % 9 for a, b in zip(pointers, pointers[1:])):
            continue
        return bank, pointers
    return None


def _gen2_links(rom):
    found = _gen2_groups(rom)
    if found is None:
        return None
    bank, pointers = found
    attributes = {}
    for g in range(GEN2_GROUPS):
        start = bank * 0x4000 + pointers[g] - 0x4000
        count = (pointers[g + 1] - pointers[g]) // 9 if g + 1 < GEN2_GROUPS else 0
        if not count:
            while (start + 9 * (count + 1) <= len(rom) and 1 <= rom[start + 9 * count] < 0x80
                   and 0x4000 <= (rom[start + 9 * count + 3] | rom[start + 9 * count + 4] << 8) < 0x8000 and count < 40):
                count += 1
        for n in range(count):
            header = start + 9 * n
            where = rom[header] * 0x4000 + (rom[header + 3] | rom[header + 4] << 8) - 0x4000
            if 0 <= where and where + 12 <= len(rom):
                attributes[(g + 1, n + 1)] = where
    links = {}
    for key, where in attributes.items():
        height, width, flags = rom[where + 1], rom[where + 2], rom[where + 11]
        out = {}
        entry = where + 12
        for bit, side in ((3, "n"), (2, "s"), (1, "w"), (0, "e")):
            if not flags & (1 << bit):
                continue
            if entry + 12 > len(rom):
                break
            other = (rom[entry], rom[entry + 1])
            ya = struct.unpack_from("<b", rom, entry + 8)[0]
            xa = struct.unpack_from("<b", rom, entry + 9)[0]
            entry += 12
            if other not in attributes or other == key:
                continue
            if side == "n":
                out[other] = (-xa, -(rom[entry - 4] & 0xFF) - 1)
            elif side == "s":
                out[other] = (-xa, 2 * height)
            elif side == "w":
                out[other] = (-xa - 1, -ya)
            else:
                out[other] = (2 * width, -ya)
        links[key] = out
    return links


def map_links(gen, rom_path, map_key):
    if gen not in (2, 3) or not rom_path or map_key is None:
        return {}
    key = _rom_key(rom_path)
    if key is None:
        return {}
    key = (gen,) + key

    def build():
        with open(rom_path, "rb") as file:
            rom = file.read()
        return _gen3_groups(rom) if gen == 3 else _gen2_links(rom)

    table = _background(key, build)
    if not table:
        return {}
    return table.get(tuple(map_key), {})


def _ds_cell_zone(game_key, x, y):
    try:
        if game_key.startswith("POKEMON B") or game_key.startswith("POKEMON W"):
            import gen5_maps
            rom = gen5_maps._load_rom(game_key, ())
            if rom is None:
                return None
            w, h, _, zones = gen5_maps._matrix(rom, 0)
        else:
            import gen4_maps
            rom = gen4_maps._load_rom(game_key, ())
            if rom is None:
                return None
            w, h, zones, _ = gen4_maps._parse_matrix(rom["matrix"][0])
    except Exception:
        return None
    cx, cy = x // 32, y // 32
    if zones is None or not (0 <= cx < w and 0 <= cy < h):
        return None
    return zones[cy * w + cx]


def ds_frame(game_key, zone, x, y):
    key = ("ds-zone", game_key, zone)
    with _lock:
        cached = _tables.get(key)
    if cached is None:
        cached = _background(key, lambda: _ds_cell_zone(game_key, x, y) == zone)
    if cached:
        return ("matrix", 0)
    return ("zone", zone)

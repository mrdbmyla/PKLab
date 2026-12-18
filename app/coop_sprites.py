import hashlib
import os
import struct

from PIL import Image


ROM_BASE = 0x08000000


def _ptr(rom, offset):
    value = struct.unpack_from("<I", rom, offset)[0]
    if ROM_BASE <= value < ROM_BASE + len(rom):
        return value - ROM_BASE
    return None


def _graphics(rom, offset):
    if offset is None or offset + 36 > len(rom):
        return None
    tile_tag, palette_tag, _, size, width, height = struct.unpack_from("<HHHHhh", rom, offset)
    if tile_tag != 0xFFFF or not 0x1100 <= palette_tag < 0x1200:
        return None
    images = _ptr(rom, offset + 28)
    if images is None:
        return None
    return {"palette": palette_tag, "size": size, "width": width, "height": height, "images": images}


def _table(rom):
    best = None
    for start in range(0, len(rom) - 4 * 60, 4):
        if rom[start + 3] != 0x08:
            continue
        first = _graphics(rom, _ptr(rom, start))
        if first is None or (first["palette"], first["width"], first["height"]) != (0x1100, 16, 32):
            continue
        previous = _ptr(rom, start - 4) if start >= 4 else None
        if previous is not None and _graphics(rom, previous) is not None:
            continue
        count = 0
        while count < 300 and _graphics(rom, _ptr(rom, start + 4 * count)) is not None:
            count += 1
        if count >= 60 and (best is None or count > best[1]):
            best = start, count
    return best[0] if best else None


def _palette(rom, tag):
    for start in range(0, len(rom) - 16, 4):
        if struct.unpack_from("<HH", rom, start + 4) != (tag, 0):
            continue
        data = _ptr(rom, start)
        if data is None or data + 32 > len(rom):
            continue
        following = struct.unpack_from("<H", rom, start + 12)[0] if start + 14 <= len(rom) else 0
        if not 0x1100 <= following <= 0x11FF or _ptr(rom, start + 8) is None:
            continue
        colors = struct.unpack_from("<16H", rom, data)
        if any(color & 0x8000 for color in colors):
            continue
        return [((c & 31) * 255 // 31, (c >> 5 & 31) * 255 // 31, (c >> 10 & 31) * 255 // 31) for c in colors]
    return None


def _frame(rom, data, colors):
    image = Image.new("RGBA", (16, 32), (0, 0, 0, 0))
    pixels = image.load()
    for tile in range(8):
        base = data + 32 * tile
        tx, ty = (tile % 2) * 8, (tile // 2) * 8
        for row in range(8):
            for col in range(8):
                value = rom[base + row * 4 + col // 2]
                index = value & 15 if col % 2 == 0 else value >> 4
                if index:
                    pixels[tx + col, ty + row] = (*colors[index], 255)
    return image


def gen3_player_sheet(rom_path):
    with open(rom_path, "rb") as file:
        rom = file.read()
    table = _table(rom)
    if table is None:
        raise ValueError("table des sprites introuvable")
    info = _graphics(rom, _ptr(rom, table))
    colors = _palette(rom, info["palette"])
    if colors is None:
        raise ValueError("palette du joueur introuvable")
    frames = []
    for index in range(9):
        data = _ptr(rom, info["images"] + 8 * index)
        size = struct.unpack_from("<H", rom, info["images"] + 8 * index + 4)[0]
        if data is None or size != 0x100:
            raise ValueError("image du joueur illisible")
        frames.append(_frame(rom, data, colors))
    sheet = Image.new("RGBA", (16 * 9, 32), (0, 0, 0, 0))
    for index, frame in enumerate(frames):
        sheet.paste(frame, (16 * index, 0))
    return sheet


def gen3_sheet_path(rom_path, cache_dir):
    stat = os.stat(rom_path)
    key = hashlib.sha256(f"{os.path.realpath(rom_path)}:{stat.st_size}:{stat.st_mtime_ns}".encode()).hexdigest()[:16]
    path = os.path.join(cache_dir, f"coop_ow_{key}.png")
    if not os.path.isfile(path):
        os.makedirs(cache_dir, exist_ok=True)
        sheet = gen3_player_sheet(rom_path)
        temporary = path + ".tmp"
        sheet.save(temporary, "PNG")
        os.replace(temporary, path)
    return path


def _frame_any(rom, data, colors, width, height):
    image = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    pixels = image.load()
    across = width // 8
    for tile in range(across * (height // 8)):
        base = data + 32 * tile
        tx, ty = (tile % across) * 8, (tile // across) * 8
        for row in range(8):
            for col in range(8):
                value = rom[base + row * 4 + col // 2]
                index = value & 15 if col % 2 == 0 else value >> 4
                if index:
                    pixels[tx + col, ty + row] = (*colors[index], 255)
    return image


def gen3_look_sheet_image(rom, table, graphics):
    info = _graphics(rom, _ptr(rom, table + 4 * graphics))
    if info is None or info["width"] not in (16, 32) or info["height"] not in (16, 32):
        raise ValueError("sprite introuvable")
    colors = _palette(rom, info["palette"])
    if colors is None:
        raise ValueError("palette introuvable")
    width, height = info["width"], info["height"]
    frames = []
    for index in range(18):
        data = _ptr(rom, info["images"] + 8 * index)
        size = struct.unpack_from("<H", rom, info["images"] + 8 * index + 4)[0]
        if data is None or size != width * height // 2:
            break
        frames.append(_frame_any(rom, data, colors, width, height))
    if len(frames) < 9:
        raise ValueError("images du sprite illisibles")
    if len(frames) < 18:
        frames = frames[:9]
    sheet = Image.new("RGBA", (width * len(frames), height), (0, 0, 0, 0))
    for index, frame in enumerate(frames):
        sheet.paste(frame, (width * index, 0))
    return sheet, width


_TABLES = {}


def gen3_look_sheet(rom_path, look, cache_dir):
    stat = os.stat(rom_path)
    key = hashlib.sha256(f"{os.path.realpath(rom_path)}:{stat.st_size}:{stat.st_mtime_ns}".encode()).hexdigest()[:16]
    graphics = int(look) - 1
    for width in (16, 32):
        path = os.path.join(cache_dir, f"coop_ow_{key}_{graphics}_{width}.png")
        if os.path.isfile(path):
            return path, width
    missing = os.path.join(cache_dir, f"coop_ow_{key}_{graphics}.none")
    if os.path.isfile(missing):
        return None, 16
    with open(rom_path, "rb") as file:
        rom = file.read()
    table = _TABLES.get(key)
    if table is None:
        table = _TABLES[key] = _table(rom)
    os.makedirs(cache_dir, exist_ok=True)
    try:
        if table is None or not 0 <= graphics < 256:
            raise ValueError("table des sprites introuvable")
        sheet, width = gen3_look_sheet_image(rom, table, graphics)
    except (ValueError, struct.error, IndexError, TypeError):
        open(missing, "w").close()
        return None, 16
    path = os.path.join(cache_dir, f"coop_ow_{key}_{graphics}_{width}.png")
    temporary = path + ".tmp"
    sheet.save(temporary, "PNG")
    os.replace(temporary, path)
    return path, width


def gen2_sprite_table(rom_path):
    with open(rom_path, "rb") as file:
        rom = file.read()
    best = None
    for offset in range(0, len(rom) - 600):
        count = 0
        while count < 120:
            entry = offset + 6 * count
            pointer = rom[entry] | rom[entry + 1] << 8
            if not (0x4000 <= pointer < 0x8000 and rom[entry + 2] in (0x40, 0x80, 0xC0) and 1 <= rom[entry + 3] < 0x80
                    and 1 <= rom[entry + 4] <= 4 and rom[entry + 5] <= 8):
                break
            count += 1
        if count >= 60 and (best is None or count > best[1]):
            best = offset, count
    return best[0] if best else None

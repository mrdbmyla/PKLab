import struct


COLORS = {
    "red": (29, 6, 6), "orange": (30, 13, 3), "gold": (29, 22, 3),
    "green": (6, 22, 8), "teal": (2, 22, 20), "blue": (5, 13, 29),
    "purple": (18, 8, 28), "pink": (30, 10, 21), "white": (28, 29, 30),
    "slate": (10, 12, 16),
}


def shade(color, factor=1):
    return sum(round(channel * factor) << (5*i) for i, channel in enumerate(COLORS[color]))


def _gbc(rom, crystal, color):
    rows = [struct.pack("<8H", bg, 0x2a7f, 0x4ff, 0, bg, 0x2a7f, 0x7d2a, 0)
            for bg in (0x43fc, 0x6ffb, 0x61cf, 0x821)]
    start = rom.find(rows[0])
    if (start < 0 or start + 256 > len(rom) or rom.find(rows[0], start + 1) >= 0
            or any(rom[start+64*i:start+64*i+16] != row for i, row in enumerate(rows))):
        raise ValueError("OBJ")
    return {start + 64*r + i: shade(color) for r in range(4) for i in ((4, 12) if crystal else (4,))}


def _gba_palette(rom, tag, pair):
    key = struct.pack("<HH", tag, 0)
    found = set()
    pos = rom.find(key, 4)
    while 4 <= pos <= len(rom) - 10:
        if not pos % 4:
            ptr = int.from_bytes(rom[pos-4:pos], "little") - 0x8000000
            following, next_tag = struct.unpack_from("<IH", rom, pos+4)
            if (0 <= ptr <= len(rom)-32 and 0x8000000 <= following < 0x8000000 + len(rom)
                    and 0x1100 <= next_tag < 0x1200):
                palette = struct.unpack_from("<16H", rom, ptr)
                if max(palette) < 32768 and all(palette.count(c) == 1 for c in pair):
                    found.add(tuple(ptr + 2*palette.index(c) for c in pair))
        pos = rom.find(key, pos+1)
    if len(found) != 1:
        raise ValueError("OBJ palette")
    return found.pop()


def handheld(rom, game, color):
    if game in ("GOLD", "SILVER", "CRYSTAL"):
        return _gbc(rom, game == "CRYSTAL", color)
    if game in ("FIRERED", "LEAFGREEN"):
        pairs = [(0x25bf, 0x1cf8)] * 2
    elif game in ("RUBY", "SAPPHIRE", "EMERALD"):
        pairs = [(0x7fff, 0x779b), (0x234d, 0x12a8) if game == "EMERALD" else (0x2d9f, 0x2118)]
    else:
        raise ValueError("game")
    changes = {}
    for tag, pair in zip((0x1100, 0x1110), pairs):
        light, dark = _gba_palette(rom, tag, pair)
        changes[light] = shade(color)
        changes[dark] = shade(color, .66)
    return changes

import json
import mmap
import os
from pathlib import Path
import re
import struct
import tempfile
import tomllib
import zlib

import rom_finder
import melonds_states
from nitro3d import TexSet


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


_BEANIE = (0x7fbd, 0x6f39)
_DS = {
    "ADA": ((0x25be, 0x1cf8), _BEANIE),
    "CPU": ((0x3dbb, 0x24f7), _BEANIE),
    "IPK": ((0x12df, 0x11d7), _BEANIE),
    "IRA": ((0x35bd, 0x3573), (0x4d7d, 0x4158)),
    "IRD": ((0x21dd, 0x1537), (0x7fff, 0x6f16)),
}
_SIBLING = {"APA": "ADA", "IPG": "IPK", "IRB": "IRA", "IRE": "IRD"}


def texture(tex, name, pair, color, minimum):
    data = tex.data
    if data[:4] != b"BTX0":
        raise ValueError("BTX0")
    if (tex.palettes != {name: 0} or tex.pltt_data + 32 != len(data)
            or len(tex.textures) < minimum or tex.pltt_data < tex.tex_data
            or any(key.rsplit(".", 1)[0] != name or (t["w"], t["h"], t["fmt"]) != (32, 32, 3)
                   or tex.tex_data + t["ofs"] + 512 > tex.pltt_data for key, t in tex.textures.items())):
        raise ValueError("TEX0")
    palette = struct.unpack_from("<16H", data, tex.pltt_data)
    if max(palette) >= 32768 or any(palette[1:].count(c) != 1 for c in pair):
        raise ValueError("palette")
    return {tex.pltt_data + 2*palette.index(c, 1): shade(color, factor)
            for c, factor in zip(pair, (1, .66))}


def nds(rom, color):
    from coop_ds_walk import LAYOUT, SURF
    from randomizer import file_span, narc_spans

    code = rom[12:15].decode("ascii")
    family = _SIBLING.get(code, code)
    _, path, players = LAYOUT[code]
    start, end = file_span(rom, path)
    if not 0x160 <= start < end <= len(rom):
        raise ValueError("FAT")
    spans = narc_spans(rom, path)
    changes = {}
    for gender, player in enumerate(players):
        for mode, (name, entry) in enumerate((*player, SURF[code][1][gender])):
            pair = _DS[family][gender]
            if family == "IRA" and not gender and mode == 1:
                pair = (0x35bd, 0x3554)
            for a, b in (spans if entry is None else [spans[entry]]):
                if not start <= a < b <= end or b-a > 65536 or rom[a:a+4] != b"BTX0":
                    continue
                data = rom[a:b]
                if name.encode() + b"\0" not in data:
                    continue
                tex = TexSet(data)
                if name not in tex.palettes:
                    continue
                edits = texture(tex, name, pair, color, (24, 16, 4)[mode])
                changes.update({a + pos: value for pos, value in edits.items()})
                break
            else:
                raise ValueError(name)
    if len(changes) != 12:
        raise ValueError("NARC")
    return changes


def _number(value):
    encoded = bytearray()
    while value >= 128:
        encoded.append(value & 127)
        value = (value >> 7) - 1
    encoded.append(value | 128)
    return encoded


def _bps(rom, changes):
    positions = sorted(changes)
    if any(b < a+2 for a, b in zip(positions, positions[1:])):
        raise ValueError("Overlapping BPS changes")
    source = zlib.crc32(rom)
    result = bytearray(b"BPS1") + _number(len(rom))*2 + b"\x80"
    cursor = 0
    for pos in positions:
        if pos > cursor:
            result += _number((pos-cursor-1) << 2)
        struct.pack_into("<H", rom, pos, changes[pos])
        result += b"\x85" + rom[pos:pos+2]
        cursor = pos+2
    if cursor < len(rom):
        result += _number((len(rom)-cursor-1) << 2)
    result += struct.pack("<II", source, zlib.crc32(rom))
    return result + struct.pack("<I", zlib.crc32(result))


class CapFolder:
    def __init__(self, directory, rom):
        self.name = str(directory)
        self.rom = Path(rom).absolute()
        self.marker = Path(self.name + ".json")

    def remember(self):
        tmp = Path(self.name, "partial.tmp")
        with tmp.open("x", encoding="utf-8") as file:
            json.dump({"rom": str(self.rom)}, file)
            file.flush()
            os.fsync(file.fileno())
        os.replace(tmp, self.marker)

    def __enter__(self):
        return self.name

    def __exit__(self, *exc):
        self.cleanup()

    def cleanup(self):
        directory = Path(self.name)
        if not directory.exists():
            return
        if directory.resolve() != directory.parent.resolve() / directory.name:
            raise OSError("Unsafe cap directory")
        sav = self.rom.with_suffix(".sav")
        saves = [p for p in directory.iterdir() if p.suffix.lower() == ".sav"]
        for src in sorted(saves, key=lambda p: p.stat().st_mtime_ns, reverse=True):
            if src.is_symlink() or not src.is_file() or sav.is_symlink():
                raise OSError("Unsafe save path")
            stat = src.stat()
            matches = re.fullmatch(re.escape(sav.stem) + r"(?:\.ml[0-9]+)?\.sav", src.name, re.I)
            if (matches and sav.is_file() and stat.st_size and stat.st_size == sav.stat().st_size
                    and stat.st_mtime_ns > sav.stat().st_mtime_ns):
                melonds_states.adopt_save(src, sav)
            else:
                target = sav.parent / (src.name + ".casquette-recuperee")
                melonds_states.copy_save(src, melonds_states.available_save(target))
            src.unlink()
        for name in (self.rom.name, "partial.tmp", "cap.bps"):
            (directory / name).unlink(missing_ok=True)
        directory.rmdir()
        self.marker.unlink(missing_ok=True)


def clean_recent(config):
    path = Path(config)
    try:
        raw = path.read_bytes().decode("utf-8")
        data = tomllib.loads(raw)
    except (OSError, ValueError):
        return False
    recent = data.get("RecentROM")
    if not isinstance(recent, list):
        return False
    kept = [item for item in recent if not (isinstance(item, str) and "$pklab-cap-" in item)]
    if len(kept) == len(recent) or not all(isinstance(item, str) for item in kept):
        return False
    lines = raw.splitlines(keepends=True)
    start = next((i for i, line in enumerate(lines) if re.match(r"\s*RecentROM\s*=", line)), None)
    if start is None or any(line.lstrip().startswith("[") for line in lines[:start]):
        return False
    for end in range(start + 1, len(lines) + 1):
        try:
            if tomllib.loads("".join(lines[start:end])).get("RecentROM") == recent:
                break
        except ValueError:
            continue
    else:
        return False
    newline = "\r\n" if lines[start].endswith("\r\n") else "\n"
    array = "RecentROM = [" + ", ".join(json.dumps(item, ensure_ascii=False) for item in kept) + "]" + newline
    text = "".join(lines[:start]) + array + "".join(lines[end:])
    if tomllib.loads(text) != {**data, "RecentROM": kept}:
        return False
    tmp = path.with_name(path.name + ".tmp")
    with tmp.open("wb") as file:
        file.write(text.encode("utf-8"))
        file.flush()
        os.fsync(file.fileno())
    os.replace(tmp, path)
    return True


def recover_orphans(base):
    for directory in Path(base).glob("$pklab-cap-????????"):
        try:
            if not directory.is_dir() or directory.resolve() != directory.parent.resolve() / directory.name:
                continue
            marker = Path(str(directory) + ".json")
            if not marker.exists():
                entries = list(directory.iterdir())
                if len(entries) <= 1 and all(p.name in ("cap.bps", "partial.tmp") or
                                             p.suffix.lower() in (".nds", ".srl", ".dsi") for p in entries):
                    for entry in entries:
                        entry.unlink()
                    directory.rmdir()
                continue
            if marker.is_symlink() or marker.stat().st_size > 65536:
                continue
            rom = Path(json.loads(marker.read_text(encoding="utf-8"))["rom"])
            if not rom.is_absolute() or rom.parent.resolve() == directory.resolve() or not rom.parent.is_dir():
                continue
            if not ((directory / rom.name).is_file() or (directory / "cap.bps").is_file()):
                continue
            CapFolder(directory, rom).cleanup()
        except (OSError, ValueError, TypeError, KeyError, RuntimeError):
            continue


def prepare(path, base, engine, color):
    path = Path(path)
    hit = rom_finder.identify(path)
    if not hit or hit[0] != engine or engine not in ("mgba", "melonds") or color not in COLORS:
        raise ValueError("ROM")
    if path.stat().st_size > (32 << 20 if engine == "mgba" else 512 << 20):
        raise ValueError("size")
    if engine == "mgba" and any(path.with_suffix(ext).exists() for ext in (".ips", ".ups", ".bps")):
        raise ValueError("patch")
    folder = CapFolder(tempfile.mkdtemp(prefix="$pklab-cap-", dir=base), path)
    try:
        with path.open("rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_COPY) as rom:
            if engine == "mgba":
                content = _bps(rom, handheld(rom, hit[1], color))
                name = "cap.bps"
            else:
                for pos, value in nds(rom, color).items():
                    struct.pack_into("<H", rom, pos, value)
                content = rom
                name = path.name
            tmp = Path(folder.name, "partial.tmp")
            with tmp.open("xb") as out:
                if out.write(content) != len(content):
                    raise OSError("short write")
                out.flush()
                os.fsync(out.fileno())
            os.replace(tmp, Path(folder.name, name))
            folder.remember()
        return folder
    except Exception:
        folder.cleanup()
        raise

import hashlib
import mmap
import os
import struct
from functools import lru_cache

from nds_rebuild import _fat, arm9_read, blz_decompress, file_id, narc_unpack


ROM_LAYOUTS = {
    b"POKEMON W2\0\0IRDF": (576704, 333088, "51729bb1560f851fe8aa0ed54b1feee66fb89990c1d3235554627010e9e929f1"),
    b"POKEMON B2\0\0IREF": (576660, 333100, "ca9e7a5a3783aef786b9624e6cdd9363d2845bb60a394422ca37bbbb7109ce02"),
}
RANDOMIZER_DATA = (
    "a/0/0/2", "a/0/0/3", "a/0/1/6", "a/0/1/8", "a/0/1/9", "a/0/2/1",
    "a/0/5/6", "a/0/9/1", "a/0/9/2", "a/1/2/7", "a/1/6/3", "a/2/0/2", "a/2/8/2",
)
GYM_SCRIPTS = (978, 979)


def _region(rom, start, size, limit=None):
    if start < 0 or size < 0 or start + size > len(rom) or (limit is not None and size > limit):
        raise ValueError("Invalid DS ROM region")
    return rom[start:start + size]


def _check_blz(data):
    if len(data) < 8 or struct.unpack_from("<I", data, len(data) - 4)[0] > 4 * 1024 * 1024:
        raise ValueError("Invalid DS code compression")


def _layout_digest(rom, tm_offset, tutor_offset):
    digest = hashlib.sha256()

    def add(data):
        digest.update(struct.pack("<I", len(data)))
        digest.update(data)

    arm9_offset, arm9_entry, arm9_load, arm9_size = struct.unpack_from("<IIII", rom, 0x20)
    code = _region(rom, arm9_offset, arm9_size, 4 * 1024 * 1024)
    module = code.find(b"\x21\x06\xc0\xde") - 0x1C
    if module < 0:
        raise ValueError("Missing ARM9 module parameters")
    end = struct.unpack_from("<I", code, module + 0x14)[0]
    if end:
        _check_blz(_region(code, 0, end - arm9_load))
    arm9, module = arm9_read(rom)
    arm9 = bytearray(arm9)
    struct.pack_into("<I", arm9, module + 0x14, 0)
    arm9[tm_offset:tm_offset + 184] = bytes(184)
    arm9[tm_offset + 196:tm_offset + 202] = bytes(6)
    add(struct.pack("<II", arm9_entry, arm9_load))
    add(arm9)

    arm7_offset, arm7_entry, arm7_load, arm7_size = struct.unpack_from("<IIII", rom, 0x30)
    add(struct.pack("<II", arm7_entry, arm7_load))
    add(_region(rom, arm7_offset, arm7_size, 4 * 1024 * 1024))

    fnt, fnt_size, fat, fat_size = struct.unpack_from("<IIII", rom, 0x40)
    add(_region(rom, fnt, fnt_size, 1024 * 1024))
    _region(rom, fat, fat_size, 1024 * 1024)
    _, files = _fat(rom)
    add(struct.pack("<I", len(files)))
    allowed = {file_id(rom, path) for path in RANDOMIZER_DATA}
    gym_archive = file_id(rom, "a/0/5/6")
    normalized = {}

    for index in (0x50, 0x58):
        table, size = struct.unpack_from("<II", rom, index)
        overlays = bytearray(_region(rom, table, size, 1024 * 1024))
        for offset in range(0, len(overlays), 32):
            number, _, _, _, _, _, file, flags = struct.unpack_from("<8I", overlays, offset)
            if file in allowed:
                raise ValueError("Invalid overlay file")
            if index != 0x50 or number not in (36, 316):
                continue
            start, end = files[file]
            body = _region(rom, start, end - start, 4 * 1024 * 1024)
            if flags & 0x01000000:
                _check_blz(body)
                body = blz_decompress(body)
            body = bytearray(body)
            if number == 36:
                for move in range(60):
                    struct.pack_into("<I", body, tutor_offset + 12 * move, 0)
            else:
                body[11284:11290] = bytes(6)
            normalized[file] = body
            struct.pack_into("<I", overlays, offset + 28, flags & 0xFE000000)
        add(overlays)

    for file, (start, end) in enumerate(files):
        if file in normalized:
            add(normalized[file])
        elif file == gym_archive:
            scripts, _ = narc_unpack(_region(rom, start, end - start, 8 * 1024 * 1024))
            add(struct.pack("<I", len(scripts)))
            for script in GYM_SCRIPTS:
                add(scripts[script])
        elif file not in allowed:
            add(_region(rom, start, end - start))
    return digest.hexdigest()


@lru_cache(maxsize=24)
def _verified_layout(path, fingerprint):
    try:
        with open(path, "rb") as source, mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as rom:
            header = rom[:16]
            layout = ROM_LAYOUTS.get(header)
            if layout is None or rom[0x1E] != 0:
                return None
            tm_offset, tutor_offset, expected = layout
            if _layout_digest(rom, tm_offset, tutor_offset) != expected:
                return None
            if _file_version(os.fstat(source.fileno())) != fingerprint:
                return None
            return header
    except (ValueError, KeyError, IndexError, struct.error, OverflowError):
        return None


def _file_version(stat):
    return stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns


def verified_bw2_header(path):
    path = os.path.realpath(path)
    return _verified_layout(path, _file_version(os.stat(path)))

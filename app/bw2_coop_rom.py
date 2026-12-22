import hashlib
import mmap
import os
import struct
from functools import lru_cache
from typing import NamedTuple

import level_cap_ds
import nature_ds
from nds_rebuild import _fat, arm9_read, blz_decompress, file_id, narc_unpack


ROM_LAYOUTS = {
    b'POKEMON W2\x00\x00IRDF': (576704, 333088, "d7e4fe5d680752963e89201757fee2d8c0c8cf4e65230ce926bdcf0d1c6f7c51", 101916),
    b'POKEMON B2\x00\x00IREF': (576660, 333100, "135d90bad5c20cc866e282c89e1007a4d2599d2f91cce4d4cd91c68d7405eb14", 101872),
}
RANDOMIZER_DATA = (
    "a/0/0/2", "a/0/0/3", "a/0/1/6", "a/0/1/8", "a/0/1/9", "a/0/2/1",
    "a/0/5/6", "a/0/9/1", "a/0/9/2", "a/1/2/7", "a/1/6/3", "a/2/0/2", "a/2/8/2",
)
GYM_SCRIPTS = (978, 979)
SHINY_WINDOW = 0x24
GAME_CODES = {"POKEMON W2": b"IRD", "POKEMON B2": b"IRE"}
LOCALIZED_CODES = b"DEFIJKOS"
MAP_DIGESTS = {
    "a/0/1/2": "3f94e606616c24403fc7851c482320b9f6a8417c485338fcdcd708eecf7d56fd",
    "a/0/0/9": "dcd4150f1f65629c3ec1a7948a9267e8d43dd5fcbec41a383599a09e3a6923a5",
    "a/0/0/8": "d3d1e73dfb092fa163a64da0b169c9df043abe5059c53f22fa404230cfee2c68",
}
GYM_DIGEST = "c1b30cf0d0041253ee7da7a116836fdd83478b293c5cddcda347b4cf041b5c72"
FIELD_MARKER = bytes.fromhex("406c70474069704780697047c0697047006a7047")
ACTOR_TEMPLATE = bytes.fromhex("ff00e70000000000000000000000000000000000ffffffff000000000000000000000000")
SPAWN_CODE = bytes.fromhex("08b50023fff7aeff08bd0000f0b589b0071c0d1c141c00a800212422")
MOVE_CODE = bytes.fromhex("70b50c1c2168161c0a11d112090d")
REMOVE_CODE = bytes.fromhex("10b5041c8830006800f034fd002807d0201c903000688168002901d0")


class BW2Rom(NamedTuple):
    game: str
    code: bytes
    field_marker: int
    actor_template: int
    spawn: int
    move: int
    remove: int
    field_bss: int
    field_bss_size: int


def _region(rom, start, size, limit=None):
    if start < 0 or size < 0 or start + size > len(rom) or (limit is not None and size > limit):
        raise ValueError("Invalid DS ROM region")
    return rom[start:start + size]


def _check_blz(data):
    if len(data) < 8 or struct.unpack_from("<I", data, len(data) - 4)[0] > 4 * 1024 * 1024:
        raise ValueError("Invalid DS code compression")


def _arm9_code(rom):
    arm9_offset, arm9_entry, arm9_load, arm9_size = struct.unpack_from("<IIII", rom, 0x20)
    code = _region(rom, arm9_offset, arm9_size, 4 * 1024 * 1024)
    module = code.find(b"\x21\x06\xc0\xde") - 0x1C
    if module < 0:
        raise ValueError("Missing ARM9 module parameters")
    end = struct.unpack_from("<I", code, module + 0x14)[0]
    if end:
        _check_blz(_region(code, 0, end - arm9_load))
    arm9, module = arm9_read(rom)
    return arm9, module, arm9_entry, arm9_load


def _layout_digest(rom, tm_offset, tutor_offset, shiny_offset=None):
    digest = hashlib.sha256()

    def add(data):
        digest.update(struct.pack("<I", len(data)))
        digest.update(data)

    arm9, module, arm9_entry, arm9_load = _arm9_code(rom)
    arm9 = bytearray(nature_ds.original_arm9(arm9, arm9_load, rom[12:16]))
    struct.pack_into("<I", arm9, module + 0x14, 0)
    arm9[tm_offset:tm_offset + 184] = bytes(184)
    arm9[tm_offset + 196:tm_offset + 202] = bytes(6)
    if shiny_offset is not None:
        arm9[shiny_offset - SHINY_WINDOW:shiny_offset + 4] = bytes(SHINY_WINDOW + 4)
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
    capped = level_cap_ds.original_overlay(rom, bytes(rom[:12]).rstrip(b"\0 ").decode("ascii"))
    if capped:
        normalized[capped["file"]] = capped["data"]

    for index in (0x50, 0x58):
        table, size = struct.unpack_from("<II", rom, index)
        overlays = bytearray(_region(rom, table, size, 1024 * 1024))
        if capped and index == 0x50:
            at = 32 * capped["number"]
            overlays[at:at + 32] = capped["entry"]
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


def _unique(code, pattern):
    index = code.find(pattern)
    if index < 0 or index % 2 or code.find(pattern, index + 1) >= 0:
        raise ValueError("Unrecognized BW2 routine")
    return index


def _overlay(rom, files, index):
    table, size = struct.unpack_from("<II", rom, 0x50)
    if (index + 1) * 32 > size:
        raise ValueError("Missing BW2 overlay")
    entry = _region(rom, table + index * 32, 32)
    number, address, loaded, bss, _, _, file, flags = struct.unpack("<8I", entry)
    if number != index or not 0x02004000 <= address < address + loaded + bss <= 0x023F0000:
        raise ValueError("Invalid BW2 overlay")
    start, end = files[file]
    data = _region(rom, start, end - start, 1024 * 1024)
    if flags & 0x01000000:
        _check_blz(data)
        data = blz_decompress(data)
    if len(data) != loaded:
        raise ValueError("Invalid BW2 overlay length")
    return address, bss, data


def _locate_layout(rom, game, code, verify_maps):
    arm9, _, _, load = _arm9_code(rom)
    if (load != 0x02004000 or arm9[0x1342:0x134A] != bytes.fromhex("0ef06ff808bd08b5")
            or arm9[0xF424:0xF436] != bytes.fromhex("0023102b09da064a99005058012801d9401e")):
        raise ValueError("Unrecognized BW2 frame routine")
    fat, size = struct.unpack_from("<II", rom, 0x48)
    if size != 662 * 8:
        raise ValueError("Unrecognized BW2 file table")
    _region(rom, fat, size)
    _, files = _fat(rom)

    def data(path, limit):
        start, end = files[file_id(rom, path)]
        return _region(rom, start, end - start, limit)

    if verify_maps:
        for path, digest in MAP_DIGESTS.items():
            if hashlib.sha256(data(path, 40 * 1024 * 1024)).hexdigest() != digest:
                raise ValueError("Unrecognized BW2 maps")
        scripts, _ = narc_unpack(data("a/0/5/6", 8 * 1024 * 1024))
        gym = b"".join(scripts[index] for index in GYM_SCRIPTS)
        if hashlib.sha256(gym).hexdigest() != GYM_DIGEST:
            raise ValueError("Unrecognized BW2 gym scripts")

    actor_base, _, actor = _overlay(rom, files, 12)
    field_base, field_bss_size, field = _overlay(rom, files, 36)
    templates = []
    pos = field.find(ACTOR_TEMPLATE)
    while pos >= 0:
        address = field_base + pos
        start = pos + len(ACTOR_TEMPLATE)
        if pos % 4 == 0 and field[start:start + 12] == struct.pack("<3I", address - 0x40, address - 0x10, address - 0x3C):
            templates.append(address)
        pos = field.find(ACTOR_TEMPLATE, pos + 1)
    if len(templates) != 1 or field_bss_size > 128 * 1024:
        raise ValueError("Unrecognized BW2 field template")
    return BW2Rom(
        game, code, field_base + _unique(field, FIELD_MARKER), templates[0],
        actor_base + _unique(actor, SPAWN_CODE) + 1, actor_base + _unique(actor, MOVE_CODE) + 1,
        actor_base + _unique(actor, REMOVE_CODE) + 1, field_base + len(field), field_bss_size,
    )


@lru_cache(maxsize=24)
def _verified_layout(path, fingerprint):
    try:
        with open(path, "rb") as source, mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as rom:
            header = rom[:16]
            game = header[:12].rstrip(b"\0 ").decode("ascii")
            code = header[12:16]
            if (game not in GAME_CODES or code[:3] != GAME_CODES[game] or len(code) != 4
                    or code[-1] not in LOCALIZED_CODES or rom[0x1E] != 0):
                return None
            layout = ROM_LAYOUTS.get(header)
            if layout is not None and _layout_digest(rom, layout[0], layout[1], layout[3]) != layout[2]:
                return None
            revision = _locate_layout(rom, game, code, verify_maps=layout is None)
            if _file_version(os.fstat(source.fileno())) != fingerprint:
                return None
            return revision
    except (ValueError, KeyError, IndexError, struct.error, OverflowError):
        return None


def _file_version(stat):
    return stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns


def verified_bw2_rom(path):
    path = os.path.realpath(path)
    return _verified_layout(path, _file_version(os.stat(path)))

import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import save_editor as SE

GEN4_MAGIC = 0x20060623


def gen4_block(raw, family, name, copy, counters, marker=0):
    start, size = SE.GEN4_LAYOUT[family][name]
    o = copy * 0x40000 + start
    raw[o:o + size] = bytes(size)
    raw[o + 0x10] = marker
    struct.pack_into("<IIII", raw, o + size - 0x14, counters[0], counters[1], size, GEN4_MAGIC)
    foot = SE.GEN4_LAYOUT[family]["footer"]
    struct.pack_into("<H", raw, o + size - 2, SE._crc16_ccitt(bytes(raw[o:o + size - foot])))
    return o


def make_gen4(family="PT", general=((1, 3), (1, 2)), storage=((1, 1), None)):
    raw = bytearray(b"\xFF" * 0x80000)
    for name, copies in (("general", general), ("storage", storage)):
        for copy, counters in enumerate(copies):
            if counters is not None:
                gen4_block(raw, family, name, copy, counters, marker=copy + 1)
    return raw

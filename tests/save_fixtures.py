import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "app"))
import save_editor as SE
import save_gen2 as G2
import save_gen6 as G6
import save_gen7 as G7

GEN4_MAGIC = 0x20060623


def gen4_block(raw, family, name, copy, counters, marker=0, magic=GEN4_MAGIC):
    start, size = SE.GEN4_LAYOUT[family][name]
    o = copy * 0x40000 + start
    raw[o:o + size] = bytes(size)
    raw[o + 0x10] = marker
    bid = 0 if name == "general" else 1
    if family == "HGSS":
        struct.pack_into("<IIIH", raw, o + size - 0x10, counters[0], size, magic, bid)
    else:
        struct.pack_into("<IIIIB", raw, o + size - 0x14, counters[0], counters[1], size, magic, bid)
    foot = SE.GEN4_LAYOUT[family]["footer"]
    struct.pack_into("<H", raw, o + size - 2, SE._crc16_ccitt(bytes(raw[o:o + size - foot])))
    return o


def make_pk3(nat=1, moves=(33,), level=5, pid=0x12345678, otid=0x0001ABCD, item=0, party=True):
    growth = SE.base_table(3)[nat][6]
    head = bytearray(b"\xFF" * 0x20)
    struct.pack_into("<II", head, 0, pid, otid)
    head[8:13] = bytes([0xBB, 0xC9, 0xBF, 0xBF, 0xBB])
    head[18], head[19] = 2, 2
    head[20:23] = bytes([0xCC, 0xBF, 0xBE])
    head[27] = 0
    head[0x1C:0x20] = bytes(4)
    sub = {c: bytearray(12) for c in "GAEM"}
    struct.pack_into("<HHIBB", sub["G"], 0, SE._gen3_internal(nat), item, SE.exp_for_level(growth, level), 0, 70)
    mv = list(moves) + [0] * (4 - len(moves))
    struct.pack_into("<4H", sub["A"], 0, *mv)
    sub["A"][8:12] = bytes(SE._move_pp(3, m) if m else 0 for m in mv)
    struct.pack_into("<BBHI", sub["M"], 0, 0, 0, level | (4 << 11), 0)
    tail = bytearray(20)
    if party:
        tail[4] = level
        struct.pack_into("<6H", tail, 6, 20, 20, 10, 10, 10, 10)
    return SE.pk3_pack(bytes(head), sub, bytes(tail) if party else b"")


def gen3_sector(raw, slot, k, sid, counter, data=None):
    o = slot * 0xE000 + k * 0x1000
    raw[o:o + 0x1000] = bytes(0x1000)
    if data:
        raw[o:o + len(data)] = data
    size = SE.GEN3_SECTION_DATA.get(sid, 3968)
    struct.pack_into("<HHII", raw, o + 0xFF4, sid, SE._g3_checksum(bytes(raw[o:o + size])), SE.GEN3_SIG, counter)
    return o


def gen3_slot_data(party=None, count=None):
    small = bytearray(0xF80)
    small[0:8] = bytes([0xCC, 0xBF, 0xBE, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF])
    small[0xAC] = 1
    s1 = bytearray(0xF80)
    mons = party if party is not None else [make_pk3()]
    struct.pack_into("<I", s1, 0x34, len(mons) if count is None else count)
    for i, m in enumerate(mons):
        s1[0x38 + 100 * i:0x38 + 100 * (i + 1)] = m
    return {0: small, 1: s1}


def make_gen3(counters=(1, 2), party=None, boxes=None, count=None, japanese=False):
    raw = bytearray(b"\xFF" * 0x20000)
    for slot, counter in enumerate(counters):
        if counter is None:
            continue
        data = gen3_slot_data(party, count)
        if japanese:
            data[0][6:8] = b"\0\0"
        storage = bytearray(9 * 3968)
        for (b, i), m in (boxes or {}).items():
            o = 4 + (b * 30 + i) * 80
            storage[o:o + 80] = m
        for k in range(5, 14):
            data[k] = storage[(k - 5) * 3968:(k - 4) * 3968]
        for k in range(14):
            gen3_sector(raw, slot, k, k, counter, data.get(k))
    return raw


def make_gen3_rse(emerald, word=0, money=3000):
    raw = make_gen3()
    for o in range(0, 0x1C000, 0x1000):
        sid = struct.unpack_from("<H", raw, o + 0xFF4)[0]
        if sid == 0:
            struct.pack_into("<I", raw, o + 0xAC, word)
            if emerald:
                raw[o + 0xEE1] = raw[o + 0xEE9] = 0xFF
        elif sid == 1:
            raw[o + 0x234:o + 0x234 + 104] = raw[o + 0x34:o + 0x34 + 104]
            struct.pack_into("<I", raw, o + 0x490, money ^ (word if emerald else 0))
        struct.pack_into("<H", raw, o + 0xFF6, SE._g3_checksum(bytes(raw[o:o + SE.GEN3_SECTION_DATA.get(sid, 3968)])))
    return raw


def make_gen2(family="C"):
    raw = bytearray(0x8000)
    raw[0x2008] = 99
    raw[0x2D0F if family == "C" else 0x2D6B] = 0x7F
    sv = G2.Gen2Save.__new__(G2.Gen2Save)
    sv.raw, sv.tail, sv.family, sv.L, sv.problems = raw, b"", family, G2.LAYOUT[family], []
    p = sv.party_base()
    sv.raw[p + 1] = 0xFF
    for b in range(14):
        sv.raw[sv.box_base(b) + 1] = 0xFF
    return bytearray(sv.finish())


def make_gen6():
    raw = bytearray(0x65600)
    mo = len(raw) - 0x1F0
    struct.pack_into("<I", raw, mo, 0x42454546)
    raw[0x10] = 7
    for i, (ln, bid) in enumerate(((0x100, 0), (0x100, 1))):
        struct.pack_into("<IHH", raw, mo + 4 + 8 * i, ln, bid, 0)
    sv = G6.Gen6Save(raw, "XY")
    return bytearray(sv.finish())


def make_gen7(family="SM"):
    size = {v: k for k, v in G7.FAMILIES.items()}[family]
    raw = bytearray(size)
    mo = size - 0x1F0
    struct.pack_into("<I", raw, mo, 0x42454546)
    raw[0x10] = 7
    for i in range(40):
        struct.pack_into("<IHH", raw, mo + 4 + 8 * i, 0x200, i, 0)
    return bytearray(G7.Gen7Save(raw, family).finish())


def gen5_seal(raw, family, base=0):
    blocks = SE.gen5_blocks(family)
    for o, ln, chk, mirror in blocks[:-1]:
        c = SE._crc16_ccitt(bytes(raw[base + o:base + o + ln]))
        struct.pack_into("<H", raw, base + chk, c)
        struct.pack_into("<H", raw, base + mirror, c)
    t0, tlen, tchk, _ = blocks[-1]
    struct.pack_into("<H", raw, base + tchk, SE._crc16_ccitt(bytes(raw[base + t0:base + t0 + tlen])))


def make_pk45(gen=5, nat=1, moves=(33,), level=5, pid=0x12345678, item=0, party=True):
    growth = SE.base_table(gen)[nat][6]
    head = bytearray(8)
    struct.pack_into("<I", head, 0, pid)
    blk = {c: bytearray(32) for c in "ABCD"}
    struct.pack_into("<HHHHIBB", blk["A"], 0, nat, item, 0xABCD, 0x0001, SE.exp_for_level(growth, level), 70, 65)
    mv = list(moves) + [0] * (4 - len(moves))
    struct.pack_into("<4H", blk["B"], 0, *mv)
    blk["B"][8:12] = bytes(SE._move_pp(gen, m) if m else 0 for m in mv)
    if gen == 5:
        blk["B"][0x19] = 3
    blk["C"][0:22] = b"\xFF" * 22
    blk["D"][0:16] = b"\xFF" * 16
    extra = bytearray(SE.PARTY_SIZE[gen] - 136) if party else b""
    if party:
        extra[4] = level
        struct.pack_into("<6H", extra, 6, 20, 20, 10, 10, 10, 10)
    return SE.pk45_pack(bytes(head), blk, extra)


def make_gen5(family="BW", party=None):
    raw = bytearray(0x80000)
    d = SE.GEN5_BLOCKS[family]["backup"]
    for b in range(24):
        raw[0x400 + b * 0x1000 + 0x10] = b + 1
    if party:
        struct.pack_into("<I", raw, 0x18E04, len(party))
        for i, m in enumerate(party):
            raw[0x18E08 + 220 * i:0x18E08 + 220 * (i + 1)] = m
    gen5_seal(raw, family)
    raw[d:2 * d] = raw[0:d]
    return raw


def make_gen4(family="PT", general=((1, 3), (1, 2)), storage=((1, 1), None)):
    raw = bytearray(b"\xFF" * 0x80000)
    for name, copies in (("general", general), ("storage", storage)):
        for copy, counters in enumerate(copies):
            if counters is not None:
                gen4_block(raw, family, name, copy, counters, marker=copy + 1)
    return raw

import random
import struct

import save_ops as O
import save_gen6 as G6
import save_gen7 as G7
from save_ops import G2, SE
import save_fixtures as F

SPECIES = [1, 25, 64, 129, 201, 151, 95, 133]


def text45(gen, name, size):
    codes = [SE._gen4_save_charset and {v: k for k, v in SE._gen4_save_charset().items()}[c] if gen == 4 else ord(c)
             for c in name] + [0xFFFF]
    return struct.pack(f"<{size}H", *(codes + [0] * (size - len(codes))))


def pk3(rng, nat, level=None, party=False, **kw):
    level = level or rng.randrange(2, 100)
    raw = F.make_pk3(nat, [rng.randrange(1, 355) for _ in range(rng.randrange(1, 5))], level, rng.getrandbits(32),
                     kw.get("otid", 0x0001ABCD), rng.choice([0, 1, 200, 370]), party)
    head, sub, tail = SE.pk3_unpack(raw)
    head = bytearray(head)
    head[8:18] = SE._encode_name(3, SE._species_name(F_RSE, nat), 10)
    sub["E"][0:6] = bytes(rng.randrange(0, 86) for _ in range(6))
    struct.pack_into("<I", sub["M"], 4, rng.getrandbits(32) & (0x3FFFFFFF if rng.random() < 0.9 else 0xFFFFFFFF))
    return SE.pk3_pack(head, sub, tail)


class F_RSE:
    gen, family = 3, "RSE"


def pk45(rng, gen, nat, party=False):
    raw = F.make_pk45(gen, nat, [rng.randrange(1, 460) for _ in range(rng.randrange(1, 5))], rng.randrange(2, 100),
                      rng.getrandbits(32), rng.choice([0, 1, 233, 400]), party)
    head, blk, extra = SE.pk45_unpack(raw)
    A, B, C, D = (blk[c] for c in "ABCD")
    A[15] = 3
    A[16:22] = bytes(rng.randrange(0, 86) for _ in range(6))
    struct.pack_into("<I", B, 16, rng.getrandbits(32) & (0x3FFFFFFF if rng.random() < 0.9 else 0xFFFFFFFF))
    B[0x18] = rng.randrange(0, 256)
    sv = type("S", (), {"gen": gen, "family": "PT"})
    C[0:22] = SE._encode_name(5, SE._species_name(sv, nat), 11) if gen == 5 else text45(4, SE._species_name(sv, nat).upper()
                                                                                       .replace("É", "E"), 11)
    C[0x17] = 10
    D[0:16] = text45(gen, "ROUGE", 8)
    D[0x1C] = 0x85
    return SE.pk45_pack(head, blk, extra)


def gen3(rng, family):
    party = [pk3(rng, nat, party=True) for nat in rng.sample(SPECIES, 4)]
    boxes = {(rng.randrange(14), rng.randrange(30)): pk3(rng, rng.randrange(1, 387)) for _ in range(25)}
    broken = bytearray(pk3(rng, 7))
    broken[0x30] ^= 0x10
    boxes[(3, 3)] = bytes(broken)
    if family == "FRLG":
        raw = F.make_gen3((4, 5), party, boxes)
    else:
        raw = bytearray(F.make_gen3((0xFFFFFFFF, 0), party, boxes))
        word = rng.getrandbits(32) if family == "E" else 0
        for o in range(0, 0x1C000, 0x1000):
            sid = struct.unpack_from("<H", raw, o + 0xFF4)[0]
            if sid == 0:
                struct.pack_into("<I", raw, o + 0xAC, word)
                if family == "E":
                    raw[o + 0xEE1] = raw[o + 0xEE9] = 0xFF
            elif sid == 1:
                raw[o + 0x234:o + 0x234 + 604] = raw[o + 0x34:o + 0x34 + 604]
                raw[o + 0x34:o + 0x34 + 0x200] = bytes(0x200)
                struct.pack_into("<I", raw, o + 0x490, 4321 ^ word)
            F.gen3_sector(raw, o // 0xE000, o % 0xE000 // 0x1000, sid, struct.unpack_from("<I", raw, o + 0xFFC)[0],
                          bytes(raw[o:o + 0xF80]))
    sv = SE.Gen3Save(raw)
    s0 = sv.sections[0][1]
    s0[8] = 1
    struct.pack_into("<IHBB", s0, 0xA, 0x0001ABCD, 312, 7, 59)
    SE._gen3_fix_section(sv, 0)
    names = bytes([0xBC, 0xD5, 0xE6, 0xFF])
    s13 = sv.sections[13][1]
    at = 4 + 420 * 80 - 8 * 3968
    for b in range(14):
        s13[at + 9 * b:at + 9 * b + 4] = names
    SE._gen3_fix_section(sv, 13)
    SE.set_bag(sv, {"items": [[13, 5], [14, 99]], "balls": [[4, 20]], "pc": [[13, 700]], "tm": [[289, 1]]})
    return bytes(sv.raw)


def gen4(rng, family):
    major = (7,) if family == "HGSS" else (7, 3)
    raw = F.make_gen4(family, general=(major, None), storage=(major, None))
    sv = SE.Gen4Save(raw, family)
    g, t = sv.blocks["general"], SE.GEN4_LAYOUT[family]["trainer"]
    sv.raw[g + t:g + t + 16] = text45(4, "ROUGE", 8)
    struct.pack_into("<HHI", sv.raw, g + t + 0x10, 0xABCD, 1, 5000)
    struct.pack_into("<I", sv.raw, g + SE.DEX4[family], 0xBEEFCAFE)
    party = [pk45(rng, 4, nat, True) for nat in rng.sample(SPECIES + [441, 470], 5)]
    struct.pack_into("<I", sv.raw, g + SE.GEN4_LAYOUT[family]["party"], len(party))
    for i, m in enumerate(party):
        SE.write_mon(sv, ("party", i), m)
    for _ in range(25):
        SE.write_mon(sv, ("box", rng.randrange(18), rng.randrange(30)), pk45(rng, 4, rng.randrange(1, 494)))
    broken = bytearray(pk45(rng, 4, 7))
    broken[0x40] ^= 0x10
    SE.write_mon(sv, ("box", 3, 3), bytes(broken))
    SE.set_bag(sv, {"items": [[13, 5], [14, 99]], "balls": [[4, 20]], "tm": [[330, 2]]})
    SE.set_dex(sv, [1, 25, 64, 29], [25])
    return bytes(sv.raw)


def gen5(rng, family):
    raw = F.make_gen5(family, [pk45(rng, 5, nat, True) for nat in rng.sample(SPECIES + [588, 616], 6)])
    raw[0x19404:0x19414] = text45(5, "Écho", 8)
    struct.pack_into("<HH", raw, 0x19414, 0xABCD, 1)
    struct.pack_into("<HBB", raw, 0x19424, 81, 12, 5)
    money = SE.GEN5_BLOCKS[family]["money"][0]
    struct.pack_into("<IB", raw, money, 123456, 0b10110111)
    struct.pack_into("<I", raw, SE.DEX5[family][0], 0xBEEFCAFE)
    for _ in range(25):
        o = 0x400 + rng.randrange(24) * 0x1000 + 136 * rng.randrange(30)
        raw[o:o + 136] = pk45(rng, 5, rng.randrange(1, 650))
    F.gen5_seal(raw, family)
    d = SE.GEN5_BLOCKS[family]["backup"]
    raw[d:2 * d] = raw[0:d]
    sv = SE.Gen5Save(raw, family)
    SE.set_bag(sv, {"items": [[13, 5], [14, 99]], "tm": [[330, 2]]})
    SE.set_dex(sv, [1, 25, 64, 29], [25])
    return SE.save_bytes(sv, bytes(sv.raw))


def fill(rng, sv, count):
    boxes, slots = O.box_shape(sv.gen)
    top = 807 if sv.gen == 7 else SE.DEX_MAX[sv.gen]
    for k in range(count):
        O.SEED[0] = rng.getrandbits(40)
        where = ("party", k) if k < 4 else ("box", rng.randrange(boxes), rng.randrange(slots) if sv.gen > 2 else 0)
        if sv.gen == 2 and where[0] == "box":
            where = ("box", where[1], sv.box_count(where[1]))
        SE.create_mon(sv, where, rng.choice(SPECIES) if k < 4 else rng.randrange(1, top + 1), rng.randrange(1, 101),
                      rng.randrange(25), rng.random() < 0.2, [rng.randrange(1, 250) for _ in range(4)])


def gen2(rng, family, clock):
    raw = F.make_gen2(family)
    sv = O.F2(raw, family) if hasattr(O, "F2") else G2.Gen2Save(raw, family)
    o = sv.at("name")
    sv.raw[o:o + 11] = G2.encode("ROUGE")
    struct.pack_into(">H", sv.raw, sv.at("id"), 0xABCD)
    struct.pack_into(">HBB", sv.raw, sv.at("time"), 33, 4, 5)
    sv.raw[sv.at("curbox")] = 2
    o = sv.at("boxnames")
    sv.raw[o:o + 9 * 14] = b"\x50" * (9 * 14)
    sv.raw[o:o + 5] = G2.encode("BOX1")[:5]
    for key in ("items", "key", "balls", "pc"):
        sv.raw[sv.at(key) + 1] = 0xFF
    fill(rng, sv, 20)
    SE.set_bag(sv, {"items": [[18, 5], [19, 99]], "balls": [[5, 20]], "tm": [[0xBF, 2], [0xF3, 1]], "key": [[7, 1]]})
    SE.set_dex(sv, [1, 25, 64], [25])
    return sv.finish() + bytes(range(clock))


def first_pk6(rng):
    pk = bytearray(232)
    struct.pack_into("<I", pk, 0, rng.getrandbits(32))
    struct.pack_into("<HHHHI", pk, 8, 25, 0, 0xABCD, 1, 1000)
    pk[0x40:0x5A] = G6.encode("Pikachu")
    struct.pack_into("<4H", pk, 0x5A, 33, 0, 0, 0)
    pk[0xB0:0xCA] = G6.encode("Rouge")
    pk[0xDD], pk[0xDF], pk[0xCA] = 5, 24, 70
    return bytes(pk)


def ctr(rng, gen, family):
    size = {v: k for k, v in (G6 if gen == 6 else G7).FAMILIES.items()}[family]
    raw = bytearray(size)
    mo = size - 0x1F0
    if gen == 6:
        lens = [0x3E8] + [(size - 0x600) // 0x200 // 30 * 0x200] * 30
    else:
        lens = [0xE28, 0x200, 0x10, 0xC0, 0x61C, 0x200, 0xF78, 0x200, 0x200, 0x30, 0x200, 0x200, 0x200, 0x5E6, 0x36600]
        lens += [0x120] * 20
        used = sum((x + 0x1FF) & ~0x1FF for x in lens)
        lens += [0x6BA00 + (0x600 if family == "USUM" else 0) - used, 0x200, 0x10]
    struct.pack_into("<I", raw, mo, 0x42454546)
    for i, ln in enumerate(lens):
        struct.pack_into("<IHH", raw, mo + 4 + 8 * i, ln, i, 0)
    sv = G6.Gen6Save(raw, family) if gen == 6 else G7.Gen7Save(raw, family)
    t = sv.TRAINER
    struct.pack_into("<HHBB", sv.raw, t, 0xABCD, 1, 24, 1)
    sv.raw[t + sv.NAME:t + sv.NAME + 0x1A] = G6.encode("Rouge")
    pk = first_pk6(rng)
    G6.place_mon(sv, ("party", 0), pk, lambda: SE.edit_mon(sv, ("party", 0), {"recalc": True}))
    fill(rng, sv, 16)
    sv.write(("box", 5, 5), G6.EMPTY)
    broken = bytearray(sv.read(("party", 0))[:232])
    broken[0x50] ^= 4
    sv.write(("box", 6, 6), bytes(broken))
    if gen == 7:
        o = sv.at[13]
        sv.raw[o:o + 8] = "Bidi".encode("utf-16-le")
    SE.set_bag(sv, {"items": [[13, 5], [14, 99]], "tm": [[330, 2]], "z": [[807, 1]]})
    SE.set_dex(sv, [1, 25, 64, 29], [25])
    return sv.finish()


def mutate(rng, raw, count):
    raw = bytearray(raw)
    for _ in range(count):
        raw[rng.randrange(len(raw))] ^= 1 << rng.randrange(8)
    return bytes(raw)


def samples():
    rng = random.Random("PKLab")
    out = {}

    def add(name, raw, *keys):
        out[name] = (bytes(raw), keys)

    for family, key in (("FRLG", "POKEMON FIREBPRF01"), ("RS", "POKEMON RUBYAXVF01"), ("E", "POKEMON EMERBPEF01")):
        add(f"g3_{family}", gen3(rng, family), None, key, "POKEMON LEAFBPGF01", "POKEMON SAPPAXPF01")
    add("g3_clock", out["g3_E"][0] + bytes(range(16)), None)
    for family, key in (("DP", "POKEMON D"), ("PT", "POKEMON PL"), ("HGSS", "POKEMON SS")):
        add(f"g4_{family}", gen4(rng, family), None, key, "POKEMON B")
    for family, key in (("BW", "POKEMON W"), ("B2W2", "POKEMON B2")):
        add(f"g5_{family}", gen5(rng, family), None, key, "POKEMON HG")
    for family, key, clock in (("C", "CRYSTAL", 0), ("GS", "GOLD", 48)):
        add(f"g2_{family}", gen2(rng, family, clock), None, key)
    for family, key in (("XY", "POKEMON Y"), ("ORAS", "POKEMON AS")):
        add(f"g6_{family}", ctr(rng, 6, family), None, key)
    for family, key in (("SM", "POKEMON M"), ("USUM", "POKEMON US")):
        add(f"g7_{family}", ctr(rng, 7, family), None, key)
    for name in list(out):
        raw = out[name][0]
        add(name + "_abime", mutate(rng, raw, 60), None)
    g2 = bytearray(out["g2_C"][0])
    g2[0x2100] ^= 0xFF
    add("g2_secours", g2, None)
    table = SE.gen5_blocks("BW")[-1]
    g5 = bytearray(out["g5_BW"][0])
    g5[table[0] + 12] ^= 1
    add("g5_table", g5, None)
    g5 = bytearray(out["g5_BW"][0])
    g5[0x400 + 0x900] ^= 1
    add("g5_boite", g5, None)
    add("g3_vierge", b"\xFF" * 0x20000, None)
    add("g4_vierge", b"\xFF" * 0x80000, None)
    add("g6_vierge", bytes(0x65600), None)
    add("g7_vierge", bytes(0x6BE00), None)
    add("taille", bytes(1234), None)
    return out

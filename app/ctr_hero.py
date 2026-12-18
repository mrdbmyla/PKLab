import math
import re
import struct
import threading
import time
from collections import OrderedDict

import numpy

import ctr_avatar
import ctr_rom

MAIN_FLAGS = {0: "main", 1: "str", 2: "gpu", 3: "gpu", 0xC: "data"}
ATTR_TYPES = {0: numpy.int8, 1: numpy.uint8, 2: numpy.int16, 3: numpy.float32}
ETC_TABLE = numpy.array([[2, 8, -2, -8], [5, 17, -5, -17], [9, 29, -9, -29], [13, 42, -13, -42],
                         [18, 60, -18, -60], [24, 80, -24, -80], [33, 106, -33, -106], [47, 183, -47, -183]])
FOLLOW = {"glass": "loc_acchat"}
ALIAS = {"LArm": "LArmA", "RArm": "RArmA"}
HAIR = {0: (52, 40, 40), 1: (196, 150, 96)}
SKIN = (255, 236, 222)
LIGHT = numpy.array([-0.45, 0.8, 0.55]) / numpy.linalg.norm([-0.45, 0.8, 0.55])
SEAT = {2: 0.6, 3: 0.52, 4: 0.78}
GEN6_HEROES = {
    0: ("a/0/2/1", 2),
    1: [("f1_face01", "f1_face01_on"), ("f1_hair_long", "f1_hairlong_on"), ("f1_hat_hat", "f1_hathat_d01c03"),
        ("f1_tops_noslee", "f1_topsnosle_d04b01"), ("f1_btms_pskirt", "f1_btmspskirt_d01b03"),
        ("f1_socks_tights", "f1_socks_od01p01"), ("f1_shoes_shoes", "f1_shoesshoes01_d04c01"),
        ("f1_bag01", "f1_bagbag01_d01b01"), ("f1_point_glasses", "f1_pointglasses_d01p01")],
}
GEN6_PARTS = "a/0/8/8"
GEN6_SKELETON = {1: "f1_base"}


def _u32(d, o):
    return struct.unpack_from("<I", d, o)[0]


def _cstr(d, o):
    return bytes(d[o:d.index(b"\0", o)]).decode("ascii", "replace")


def commands(d, off, words):
    out = []
    i = 0
    while i < words:
        param, hdr = struct.unpack_from("<II", d, off + 4 * i)
        i += 2
        reg = hdr & 0xFFFF
        extra = (hdr >> 20) & 0x7FF
        seq = hdr >> 31
        vals = [param]
        for _ in range(extra):
            vals.append(_u32(d, off + 4 * i))
            i += 1
        if extra & 1:
            i += 1
        for k, v in enumerate(vals):
            out.append((reg + k if seq else reg, v))
    return out


def _f24(raw):
    raw &= 0xFFFFFF
    if raw & 0x7FFFFF == 0:
        return 0.0
    sign = -1.0 if raw & 0x800000 else 1.0
    return sign * (1.0 + (raw & 0xFFFF) / 65536.0) * 2.0 ** (((raw >> 16) & 0x7F) - 63)


def _fixed(words):
    w0, w1, w2 = words
    return (_f24(w2 & 0xFFFFFF), _f24(((w1 & 0xFFFF) << 8) | ((w2 >> 24) & 0xFF)),
            _f24(((w0 & 0xFF) << 16) | ((w1 >> 16) & 0xFFFF)), _f24(w0 >> 8))


def _relocate(data):
    d = bytearray(data)
    v = struct.unpack_from("<12I", d, 8)
    sec = {"main": v[0], "str": v[1], "gpu": v[2], "data": v[3]}
    for i in range(v[9] // 4):
        e = _u32(d, v[4] + 4 * i)
        off, flag = e & 0x1FFFFFF, e >> 25
        if flag in MAIN_FLAGS:
            at = sec["main"] + (off if flag == 1 else off * 4)
            struct.pack_into("<I", d, at, (_u32(d, at) + sec[MAIN_FLAGS[flag]]) & 0xFFFFFFFF)
        elif 0x23 <= flag <= 0x28:
            at = sec["gpu"] + off * 4
            val = (_u32(d, at) + sec["data"]) & 0xFFFFFFFF
            if flag == 0x27:
                val = (val & 0x7FFFFFFF) | 0x80000000
            elif flag == 0x28:
                val &= 0x7FFFFFFF
            struct.pack_into("<I", d, at, val)
    return d, sec


def _mesh(d, obj):
    reg, fixed = {}, {}
    slot, words = None, []
    for r, val in commands(d, _u32(d, obj + 8), _u32(d, obj + 12)):
        if r == 0x232:
            slot, words = val, []
        elif r in (0x233, 0x234, 0x235) and slot is not None:
            words.append(val)
            if len(words) == 3:
                fixed[slot] = _fixed(words)
        else:
            reg[r] = val
    count = (reg[0x202] >> 28) + 1
    fixed_mask = (reg[0x202] >> 16) & 0xFFF
    perm = reg.get(0x2BB, 0) | (reg.get(0x2BC, 0) << 32)
    fmt = reg[0x201] | ((reg[0x202] & 0xFFFF) << 32)
    buf_perm = reg[0x204] | ((reg[0x205] & 0xFFFF) << 32)
    stride = (reg[0x205] >> 16) & 0xFF
    layout, offset = [], 0
    for c in range(reg[0x205] >> 28):
        a = (buf_perm >> (4 * c)) & 0xF
        if a >= 12:
            continue
        f = (fmt >> (4 * a)) & 0xF
        typ, size = ATTR_TYPES[f & 3], (f >> 2) + 1
        item = numpy.dtype(typ).itemsize
        if offset % item:
            offset += item - offset % item
        layout.append((a, typ, size, offset))
        offset += item * size
    parts = []
    faces = _u32(d, obj + 16)
    for k in range(_u32(d, obj + 20)):
        fh = faces + k * 0x34
        mode, node_count = struct.unpack_from("<HH", d, fh)
        nodes = list(struct.unpack_from("<%dH" % node_count, d, fh + 4)) if node_count else []
        ir = dict(commands(d, _u32(d, fh + 0x2C), _u32(d, fh + 0x30)))
        addr, n = ir[0x227], ir[0x228]
        big = addr >> 31
        start = addr & 0x7FFFFFFF
        idx = numpy.frombuffer(bytes(d[start:start + n * (2 if big else 1)]),
                               dtype=numpy.uint16 if big else numpy.uint8).astype(numpy.int64)
        parts.append((mode, nodes, idx[:len(idx) // 3 * 3].reshape(-1, 3)))
    top = max(int(p[2].max()) for p in parts if p[2].size) + 1
    raw = numpy.frombuffer(bytes(d[reg[0x203]:reg[0x203] + top * stride]), dtype=numpy.uint8).reshape(top, stride)
    attrs = {}
    for a, typ, size, off in layout:
        item = numpy.dtype(typ).itemsize
        attrs[(perm >> (4 * a)) & 0xF] = raw[:, off:off + item * size].copy().view(typ).reshape(top, size).astype(float)
    for a in range(count):
        if fixed_mask >> a & 1:
            attrs[(perm >> (4 * a)) & 0xF] = numpy.tile(numpy.array(fixed.get(a, (0.0, 0.0, 0.0, 0.0))), (top, 1))
    return attrs, parts, top


class Bone:
    def __init__(self, name, parent, scale, rotation, translation):
        self.name, self.parent = name, parent
        self.scale, self.rotation, self.translation = scale, rotation, translation


def parse(data):
    d, sec = _relocate(data)
    head = struct.unpack_from("<45I", d, sec["main"])
    models = []
    for i in range(head[1]):
        p = _u32(d, head[0] + 4 * i)
        materials = []
        for k in range(_u32(d, p + 0x38)):
            e = _u32(d, p + 0x34) + k * 0x58
            names = []
            for slot in (0x48, 0x4C, 0x50):
                v = _u32(d, e + slot)
                names.append(_cstr(d, v) if sec["str"] <= v < sec["gpu"] else None)
            materials.append(names)
        bones = []
        sk = _u32(d, p + 0x70)
        for k in range(_u32(d, p + 0x74)):
            b = sk + k * 0x64
            bones.append(Bone(_cstr(d, _u32(d, b + 0x5C)), struct.unpack_from("<h", d, b + 4)[0],
                              struct.unpack_from("<3f", d, b + 8), struct.unpack_from("<3f", d, b + 0x14),
                              struct.unpack_from("<3f", d, b + 0x20)))
        meshes = []
        for k in range(_u32(d, p + 0x44)):
            o = _u32(d, p + 0x40) + k * 0x38
            attrs, parts, top = _mesh(d, o)
            meshes.append({"attrs": attrs, "parts": parts, "count": top,
                           "material": struct.unpack_from("<H", d, o)[0], "node": struct.unpack_from("<H", d, o + 4)[0]})
        models.append({"name": _cstr(d, _u32(d, p + 0x84)), "materials": materials, "bones": bones, "meshes": meshes})
    textures = {}
    for i in range(head[10]):
        p = _u32(d, head[9] + 4 * i)
        regs = dict(commands(d, _u32(d, p), _u32(d, p + 4)))
        textures[_cstr(d, _u32(d, p + 0x1C))] = (regs[0x82] >> 16, regs[0x82] & 0xFFFF, regs[0x8E], bytes(d[regs[0x85]:]))
    return models, textures


def names_of(data):
    if data[:4] != b"BCH\0" or len(data) < 0x40:
        return []
    v = struct.unpack_from("<12I", data, 8)
    return [x.decode("ascii", "replace") for x in data[v[1]:v[1] + v[6]].split(b"\0") if x]


def _etc1(words):
    hi = (words >> numpy.uint64(32)).astype(numpy.int64)
    lo = (words & numpy.uint64(0xFFFFFFFF)).astype(numpy.int64)
    flip = (hi & 1).astype(bool)
    diff = ((hi >> 1) & 1).astype(bool)
    t2, t1 = (hi >> 2) & 7, (hi >> 5) & 7

    def ext5(v):
        return (v << 3) | (v >> 2)

    def ext4(v):
        return (v << 4) | v

    def signed3(v):
        return numpy.where(v >= 4, v - 8, v)

    r1, g1, b1 = (hi >> 27) & 31, (hi >> 19) & 31, (hi >> 11) & 31
    r2, g2, b2 = (r1 + signed3((hi >> 24) & 7)) & 31, (g1 + signed3((hi >> 16) & 7)) & 31, (b1 + signed3((hi >> 8) & 7)) & 31
    c1 = numpy.where(diff[:, None], numpy.stack([ext5(r1), ext5(g1), ext5(b1)], 1),
                     numpy.stack([ext4((hi >> 28) & 15), ext4((hi >> 20) & 15), ext4((hi >> 12) & 15)], 1))
    c2 = numpy.where(diff[:, None], numpy.stack([ext5(r2), ext5(g2), ext5(b2)], 1),
                     numpy.stack([ext4((hi >> 24) & 15), ext4((hi >> 16) & 15), ext4((hi >> 8) & 15)], 1))
    out = numpy.zeros((len(words), 4, 4, 3), numpy.int64)
    for x in range(4):
        for y in range(4):
            bit = x * 4 + y
            idx = (((lo >> (bit + 16)) & 1) << 1) | ((lo >> bit) & 1)
            second = numpy.where(flip, y >= 2, x >= 2)
            out[:, y, x] = numpy.where(second[:, None], c2, c1) + ETC_TABLE[numpy.where(second, t2, t1), idx][:, None]
    return numpy.clip(out, 0, 255).astype(numpy.uint8)


def _morton():
    order = numpy.zeros((64, 2), int)
    for i in range(64):
        order[i] = ((i & 1) | ((i >> 1) & 2) | ((i >> 2) & 4), ((i >> 1) & 1) | ((i >> 2) & 2) | ((i >> 3) & 4))
    return order


MORTON = _morton()


def texture(width, height, fmt, raw):
    img = numpy.zeros((height, width, 4), numpy.uint8)
    if fmt in (0xC, 0xD):
        block = 16 if fmt == 0xD else 8
        n = width * height // 16
        data = numpy.frombuffer(raw[:n * block], dtype=numpy.uint8).reshape(n, block)
        alpha = None
        if fmt == 0xD:
            a = data[:, :8].copy().view("<u8")[:, 0]
            alpha = numpy.zeros((n, 4, 4), numpy.uint8)
            for x in range(4):
                for y in range(4):
                    alpha[:, y, x] = (((a >> numpy.uint64(4 * (x * 4 + y))) & numpy.uint64(15)) * 17).astype(numpy.uint8)
            data = data[:, 8:]
        rgb = _etc1(data.copy().view("<u8")[:, 0])
        k = 0
        for ty in range(0, height, 8):
            for tx in range(0, width, 8):
                for by, bx in ((0, 0), (0, 4), (4, 0), (4, 4)):
                    img[ty + by:ty + by + 4, tx + bx:tx + bx + 4, :3] = rgb[k]
                    img[ty + by:ty + by + 4, tx + bx:tx + bx + 4, 3] = alpha[k] if alpha is not None else 255
                    k += 1
        return img[::-1]
    bpp = {0: 32, 1: 24, 2: 16, 3: 16, 4: 16, 5: 16, 6: 16, 7: 8, 8: 8, 9: 8, 0xA: 4, 0xB: 4}.get(fmt)
    if bpp is None:
        img[:] = 200
        return img
    total = width * height
    if bpp >= 8:
        arr = numpy.frombuffer(raw[:total * bpp // 8], dtype=numpy.uint8).reshape(-1, bpp // 8).astype(numpy.uint32)
    else:
        b = numpy.frombuffer(raw[:total // 2], dtype=numpy.uint8)
        arr = numpy.stack([b & 15, b >> 4], 1).reshape(-1, 1).astype(numpy.uint32)
    px = numpy.zeros((total, 4), numpy.uint32)
    px[:, 3] = 255
    if fmt == 0:
        px = arr[:, ::-1]
    elif fmt == 1:
        px[:, :3] = arr[:, ::-1]
    elif bpp == 16:
        w = arr[:, 0] | (arr[:, 1] << 8)
        if fmt == 2:
            px[:, 0], px[:, 1], px[:, 2] = ((w >> 11) & 31) * 255 // 31, ((w >> 6) & 31) * 255 // 31, ((w >> 1) & 31) * 255 // 31
            px[:, 3] = (w & 1) * 255
        elif fmt == 3:
            px[:, 0], px[:, 1], px[:, 2] = ((w >> 11) & 31) * 255 // 31, ((w >> 5) & 63) * 255 // 63, (w & 31) * 255 // 31
        elif fmt == 4:
            px[:, 0], px[:, 1], px[:, 2], px[:, 3] = ((w >> 12) & 15) * 17, ((w >> 8) & 15) * 17, ((w >> 4) & 15) * 17, (w & 15) * 17
        else:
            px[:, :3] = arr[:, 1:2]
            px[:, 3] = arr[:, 0]
    elif fmt == 7:
        px[:, :3] = arr[:, 0:1]
    elif fmt == 8:
        px[:, :3] = 255
        px[:, 3] = arr[:, 0]
    elif fmt == 9:
        px[:, :3] = (arr[:, 0:1] >> 4) * 17
        px[:, 3] = (arr[:, 0] & 15) * 17
    elif fmt == 0xA:
        px[:, :3] = arr[:, 0:1] * 17
    else:
        px[:, :3] = 255
        px[:, 3] = arr[:, 0] * 17
    px = px.astype(numpy.uint8)
    k = 0
    for ty in range(0, height, 8):
        for tx in range(0, width, 8):
            img[ty + MORTON[:, 1], tx + MORTON[:, 0]] = px[k * 64:(k + 1) * 64]
            k += 1
    return img[::-1]


def euler(r):
    x, y, z = r
    cx, sx, cy, sy, cz, sz = math.cos(x), math.sin(x), math.cos(y), math.sin(y), math.cos(z), math.sin(z)
    return (numpy.array([[cz, -sz, 0], [sz, cz, 0], [0, 0, 1]]) @ numpy.array([[cy, 0, sy], [0, 1, 0], [-sy, 0, cy]])
            @ numpy.array([[1, 0, 0], [0, cx, -sx], [0, sx, cx]]))


class Skeleton:
    def __init__(self, bones):
        self.bones = bones
        self.index = {b.name: i for i, b in enumerate(bones)}
        self.bind = None
        self.bind = self.world({})
        self.inverse = [numpy.linalg.inv(m) for m in self.bind]

    def world(self, pose):
        out = []
        for b in self.bones:
            local = numpy.eye(4)
            rot = euler(b.rotation)
            extra = pose.get(b.name, pose.get(ALIAS.get(b.name)))
            if extra is not None:
                rot = rot @ extra
            local[:3, :3] = rot * numpy.array(b.scale)
            local[:3, 3] = b.translation
            out.append(out[b.parent] @ local if b.parent >= 0 else local)
        if self.bind is not None:
            for child, anchor in FOLLOW.items():
                c, a = self.index.get(child), self.index.get(anchor)
                if c is not None and a is not None:
                    out[c] = out[a] @ self.inverse[a] @ self.bind[c]
        return out


class Model:
    def __init__(self, skeleton, meshes, tint):
        self.skeleton = skeleton
        self.meshes = meshes
        self.height = max(float(m["pos"][:, 1].max()) for m in meshes)
        self.tint = tint


def _part_meshes(model, textures, hide_hat_hair=False):
    out = []
    names = [b.name for b in model["bones"]]
    for mesh in model["meshes"]:
        if hide_hat_hair and mesh["node"] == 1 and "hair" in model["name"]:
            continue
        mats = model["materials"][mesh["material"]] if mesh["material"] < len(model["materials"]) else []
        texname = next((n for n in mats if n and n != "projection_dummy" and n in textures), None)
        attrs = mesh["attrs"]
        if 0 not in attrs:
            continue
        for mode, nodes, tri in mesh["parts"]:
            if not tri.size:
                continue
            out.append({"pos": attrs[0][:, :3], "uv": attrs.get(4, numpy.zeros((mesh["count"], 2)))[:, :2],
                        "idx": attrs.get(7, numpy.zeros((mesh["count"], 1))).astype(int),
                        "wt": attrs.get(8, numpy.ones((mesh["count"], 1))), "nodes": [names[n] for n in nodes if n < len(names)],
                        "tri": tri, "tex": textures.get(texname) if texname else None, "texname": texname or "",
                        "rigid": mode == 2})
    return out


def _decode(textures):
    return {n: texture(w, h, f, raw) for n, (w, h, f, raw) in textures.items()}


def _texture_count(data):
    if data[:4] != b"BCH\0":
        return 0
    main = struct.unpack_from("<I", data, 8)[0]
    return struct.unpack_from("<I", data, main + 40)[0]


def _garc_count(fs, name):
    base, _ = fs.files[name]
    hsize = struct.unpack_from("<I", fs._read(base + 4, 4))[0]
    return struct.unpack_from("<H", fs._read(base + hsize + 8, 2))[0]


def load_gen6(path):
    fs = ctr_rom.RomFS(path)
    try:
        heroes = {}
        source, index = GEN6_HEROES[0]
        mm = ctr_rom.garc_file(fs, source, index)
        if mm[:1] == b"\x11":
            mm = ctr_rom.lz11(mm)
        offs = struct.unpack_from("<2I", mm, 4)
        models, textures = parse(mm[offs[0]:offs[1]])
        model = models[0]
        sk = Skeleton(model["bones"])
        heroes[0] = Model(sk, _part_meshes(model, _decode(textures)), {"hair": HAIR[0], "face": SKIN})
        wanted = {m for m, _ in GEN6_HEROES[1]} | set(GEN6_SKELETON.values())
        tex_wanted = {t for _, t in GEN6_HEROES[1]}
        found, tex_found = {}, {}
        for k in range(_garc_count(fs, GEN6_PARTS)):
            raw = ctr_rom.garc_file(fs, GEN6_PARTS, k)
            if raw is None:
                continue
            if raw[:1] == b"\x11":
                raw = ctr_rom.lz11(raw)
            names = names_of(raw)
            if _texture_count(raw):
                for n in names:
                    if n in tex_wanted and n not in tex_found:
                        tex_found[n] = raw
            for n in names:
                if "@" in n:
                    owner = n.split("@", 1)[1]
                    if owner in wanted and owner not in found:
                        found[owner] = raw
                    break
            else:
                if "f1_base" in names and "f1_base" not in found:
                    found["f1_base"] = raw
            if len(found) == len(wanted) and len(tex_found) == len(tex_wanted):
                break
        if "f1_base" in found:
            base = parse(found["f1_base"])[0][0]
            sk = Skeleton(base["bones"])
            meshes = []
            has_hat = any("hat" in m for m, _ in GEN6_HEROES[1])
            for model_name, tex_name in GEN6_HEROES[1]:
                if model_name not in found or tex_name not in tex_found:
                    continue
                part = parse(found[model_name])[0][0]
                tex = _decode(parse(tex_found[tex_name])[1])
                own = Skeleton(part["bones"])
                extra = {}
                for b in part["bones"]:
                    if b.name in sk.index:
                        continue
                    anchor = b
                    while anchor.parent >= 0 and anchor.name not in sk.index:
                        anchor = part["bones"][anchor.parent]
                    if anchor.name in sk.index:
                        extra[b.name] = (anchor.name, own.inverse[own.index[anchor.name]] @ own.bind[own.index[b.name]])
                img = tex.get(tex_name)
                mapping = {}
                for mats in part["materials"]:
                    for n in mats:
                        if n and n != "projection_dummy":
                            mapping[n] = img
                for mesh in _part_meshes(part, mapping, hide_hat_hair=has_hat):
                    mesh["extra"] = extra
                    meshes.append(mesh)
            if meshes:
                heroes[1] = Model(sk, meshes, {"hair": HAIR[1], "face": SKIN})
        return heroes
    finally:
        fs.close()


GF_FORMATS = {2: 3, 3: 1, 4: 0, 0x16: 4, 0x17: 2, 0x23: 5, 0x24: 6, 0x25: 7, 0x26: 8, 0x27: 9, 0x28: 0xA, 0x29: 0xB, 0x2A: 0xC, 0x2B: 0xD}
GEN7 = ("POKEMON S", "POKEMON M", "POKEMON US", "POKEMON UM")
GEN7_SLOTS = ("face01", "hair", "hat", "tops", "bottoms", "legs", "shoes", "bag")
GEN7_SLOT = re.compile(r"^p([12])_(face01|hair|hat|tops|bottoms|legs|shoes|bag)")
GEN7_SKIN = numpy.array([250, 214, 186])
GEN7_EYE = numpy.array([70, 60, 55])
GEN7_HAIR = (70, 52, 44)
GEN7_REQUIRED = ("face01", "tops")


def _gf_sections(d):
    count = _u32(d, 4)
    pos = 0x10
    out = []
    for _ in range(count):
        length = _u32(d, pos + 8)
        out.append((bytes(d[pos:pos + 8]).split(b"\0")[0].decode("ascii", "replace"), pos + 0x10, length))
        pos += 0x10 + length
    return out


def _pstr(d, o):
    n = d[o]
    return bytes(d[o + 1:o + 1 + n]).decode("ascii", "replace"), o + 1 + n


def _gf_bones(d, o):
    for _ in range(4):
        o += 4 + 0x44 * _u32(d, o)
    o += 32 + 64
    length, offset = struct.unpack_from("<II", d, o)
    o += 8 + offset + length + 8
    count = _u32(d, o)
    o += 0x10
    raw = []
    for _ in range(count):
        name, o = _pstr(d, o)
        parent, o = _pstr(d, o)
        o += 1
        v = struct.unpack_from("<9f", d, o)
        o += 36
        raw.append((name, parent, v[0:3], v[3:6], v[6:9]))
    names = [b[0] for b in raw]
    return [Bone(b[0], names.index(b[1]) if b[1] in names else -1, b[2], b[3], b[4]) for b in raw]


def _gf_attrs(d, cmd, count, vbuf):
    reg, fixed = {}, {}
    slot, words = None, []
    for r, val in commands(d, cmd[0], cmd[1]):
        if r == 0x232:
            slot, words = val, []
        elif r in (0x233, 0x234, 0x235) and slot is not None:
            words.append(val)
            if len(words) == 3:
                fixed[slot] = _fixed(words)
        else:
            reg[r] = val
    total = (reg[0x202] >> 28) + 1
    mask = (reg[0x202] >> 16) & 0xFFF
    perm = reg.get(0x2BB, 0) | (reg.get(0x2BC, 0) << 32)
    fmt = reg[0x201] | ((reg[0x202] & 0xFFFF) << 32)
    stride = (reg[0x205] >> 16) & 0xFF
    order = reg[0x204] | ((reg[0x205] & 0xFFFF) << 32)
    layout, offset = [], 0
    for c in range(reg[0x205] >> 28):
        a = (order >> (4 * c)) & 0xF
        f = (fmt >> (4 * a)) & 0xF
        typ, size = ATTR_TYPES[f & 3], (f >> 2) + 1
        item = numpy.dtype(typ).itemsize
        if offset % item:
            offset += item - offset % item
        layout.append((a, typ, size, offset))
        offset += item * size
    raw = numpy.frombuffer(bytes(vbuf[:count * stride]), dtype=numpy.uint8).reshape(count, stride)
    attrs = {}
    for a, typ, size, off in layout:
        item = numpy.dtype(typ).itemsize
        attrs[(perm >> (4 * a)) & 0xF] = raw[:, off:off + item * size].copy().view(typ).reshape(count, size).astype(float)
    for a in range(total):
        if mask >> a & 1:
            attrs[(perm >> (4 * a)) & 0xF] = numpy.tile(numpy.array(fixed.get(a, (0.0, 0.0, 0.0, 0.0))), (count, 1))
    return attrs


def _gf_mesh(d, o):
    subs = _u32(d, o + 0x68)
    p = o + 0x80
    cmds = []
    while True:
        length, index, count, _ = struct.unpack_from("<4I", d, p)
        p += 16
        cmds.append((p, length // 4))
        p += length
        if index >= count - 1:
            break
    heads = []
    for _ in range(subs):
        p += 4
        n = _u32(d, p)
        p += 4
        material = bytes(d[p:p + n]).split(b"\0")[0].decode("ascii", "replace")
        p += n
        bones = list(d[p + 1:p + 1 + d[p]])
        p += 0x20
        vc, ic, vl, il = struct.unpack_from("<4I", d, p)
        p += 16
        heads.append((material, bones, vc, vl, il))
    out = []
    for i, (material, bones, vc, vl, il) in enumerate(heads):
        vbuf = d[p:p + vl]
        p += vl
        ibuf = d[p:p + il]
        p += il
        attrs = _gf_attrs(d, cmds[i * 3], vc, vbuf)
        reg = dict(commands(d, cmds[i * 3 + 2][0], cmds[i * 3 + 2][1]))
        big = reg[0x227] >> 31
        idx = numpy.frombuffer(bytes(ibuf[:reg[0x228] * (2 if big else 1)]), dtype=numpy.uint16 if big else numpy.uint8).astype(numpy.int64)
        out.append({"material": material, "bones": bones, "attrs": attrs, "count": vc, "tri": idx[:len(idx) // 3 * 3].reshape(-1, 3)})
    return out


def _gf_model(d):
    secs = _gf_sections(d)
    bones = _gf_bones(d, secs[0][1])
    materials, meshes = {}, []
    for name, o, length in secs[1:]:
        if name == "material":
            key, _ = _pstr(d, o + 4)
            materials[key] = [t.decode("ascii", "replace") for t in re.findall(rb"([A-Za-z0-9_]+)\.tga", bytes(d[o:o + length]))]
        elif name == "mesh":
            meshes += _gf_mesh(d, o)
    return {"bones": bones, "materials": materials, "meshes": meshes}


def _gf_texture(d, o):
    length = _u32(d, o + 0x18)
    name = bytes(d[o + 0x28:o + 0x68]).split(b"\0")[0].decode("ascii", "replace")
    w, h, f = struct.unpack_from("<HHH", d, o + 0x68)
    return name[:-4] if name.endswith(".tga") else name, (w, h, GF_FORMATS.get(f, -1), bytes(d[o + 0x80:o + 0x80 + length]))


def gf_load(raw):
    n = struct.unpack_from("<H", raw, 2)[0]
    offs = struct.unpack_from("<%dI" % (n + 1), raw, 4)
    models, textures = [], {}
    for i in range(n):
        s = raw[offs[i]:offs[i + 1]]
        if s[:4] == b"\x13\x12\x04\x15":
            name, tex = _gf_texture(s, 0)
            textures[name] = tex
        elif len(s) >= 0x18 and s[:4] == b"\0\0\x01\0":
            counts = struct.unpack_from("<5I", s, 4)
            pos = 0x18
            for sec, c in enumerate(counts):
                for _ in range(c):
                    a = _u32(s, pos)
                    pos += 4
                    addr = _u32(s, a + 1 + s[a])
                    if sec == 0:
                        models.append(_gf_model(s[addr:]))
                    elif sec == 1:
                        name, tex = _gf_texture(s, addr)
                        textures[name] = tex
    return models, textures


def _resize_mask(m, shape):
    if m.shape[:2] == shape:
        return m
    ys = (numpy.arange(shape[0]) * m.shape[0] // shape[0])
    xs = (numpy.arange(shape[1]) * m.shape[1] // shape[1])
    return m[ys][:, xs]


def _gen7_colors(name, textures, hair):
    img = texture(*textures[name]).astype(float)
    rgb = img[..., :3]

    def mask(suffix):
        t = textures.get(name + suffix)
        if t is None:
            return None
        return _resize_mask(texture(*t)[..., 3:4].astype(float) / 255, rgb.shape[:2])

    if "_face" in name:
        rgb = rgb * GEN7_SKIN / 255
        m = mask("_m01")
        if m is not None and "mouth" not in name:
            rgb = rgb * (1 - m) + rgb * GEN7_EYE / 255 * m
    elif "_hair" in name:
        rgb = rgb * numpy.array(hair) / 255
    elif "legs" in name or "tops" in name:
        m = mask("_m01")
        if m is not None:
            rgb = rgb * (1 - m) + rgb * GEN7_SKIN / 255 * m
    img[..., :3] = rgb
    return numpy.clip(img, 0, 255).astype(numpy.uint8)


def _gen7_hero(parts):
    skeleton, meshes = None, []
    for models, textures in parts:
        for model in models:
            if skeleton is None and len(model["bones"]) > 40:
                skeleton = Skeleton(model["bones"])
            if skeleton is None:
                continue
            names = [b.name for b in model["bones"]]
            attach = {}
            if any(n not in skeleton.index for n in names):
                own = Skeleton(model["bones"])
                for k, name in enumerate(names):
                    a = k
                    while a >= 0 and names[a].replace("_attach", "") not in skeleton.index:
                        a = own.bones[a].parent
                    if a >= 0:
                        attach[name] = (skeleton.index[names[a].replace("_attach", "")], own.inverse[a])
            for mesh in model["meshes"]:
                attrs, n = mesh["attrs"], mesh["count"]
                if 0 not in attrs or not mesh["tri"].size:
                    continue
                texname = next((t for t in model["materials"].get(mesh["material"], [])
                                if t in textures and not t.startswith(("Chara_", "Default_", "Liner"))), None)
                meshes.append({"pos": attrs[0][:, :3], "uv": attrs.get(4, numpy.zeros((n, 2)))[:, :2],
                               "idx": attrs.get(7, numpy.zeros((n, 1))).astype(int), "wt": attrs.get(8, numpy.ones((n, 1))),
                               "nodes": [names[b] if b < len(names) else "" for b in mesh["bones"]], "tri": mesh["tri"],
                               "tex": _gen7_colors(texname, textures, GEN7_HAIR) if texname else None,
                               "texname": texname or "", "rigid": False, "attach": attach})
    if skeleton is None or not any("_face" in m["texname"] for m in meshes) or "LThigh" not in skeleton.index:
        return None
    return Model(skeleton, meshes, {})


def _gen7_slot(raw):
    try:
        models, textures = gf_load(raw)
    except Exception:
        return None
    for model in models:
        for material in model["materials"]:
            m = GEN7_SLOT.match(material)
            if m and (m.group(2) != "face01" or len(model["bones"]) > 40):
                return int(m.group(1)) - 1, m.group(2), (models, textures)
    return None


def load_gen7(path):
    fs = ctr_rom.RomFS(path)
    try:
        found = {}
        for name in sorted(n for n in fs.files if n.startswith(("a/1/", "a/2/0/", "a/2/1/"))):
            try:
                raw = ctr_rom.garc_file(fs, name, 0)
            except Exception:
                continue
            if not raw:
                continue
            if raw[:1] == b"\x11":
                try:
                    raw = ctr_rom.lz11(raw)
                except Exception:
                    continue
            if raw[:2] != b"CM":
                continue
            slot = _gen7_slot(raw)
            if slot is not None and (slot[0], slot[1]) not in found:
                found[(slot[0], slot[1])] = slot[2]
            if len(found) == 2 * len(GEN7_SLOTS):
                break
        heroes = {}
        for gender in (0, 1):
            if any((gender, slot) not in found for slot in GEN7_REQUIRED):
                continue
            model = _gen7_hero([found[(gender, slot)] for slot in GEN7_SLOTS if (gender, slot) in found])
            if model is not None:
                heroes[gender] = model
        return heroes
    finally:
        fs.close()


def _skin(mesh, skeleton, posed):
    pos = numpy.c_[mesh["pos"], numpy.ones(len(mesh["pos"]))]
    idx, wt = mesh["idx"], mesh["wt"].astype(float)
    if wt.shape[1] < idx.shape[1]:
        wt = numpy.c_[wt, numpy.zeros((len(wt), idx.shape[1] - wt.shape[1]))]
    if wt.max() > 1.5:
        wt = wt / 100.0
    mats = []
    for name in mesh["nodes"]:
        k = skeleton.index.get(name)
        extra = mesh.get("extra", {}).get(name)
        attach = mesh.get("attach", {}).get(name)
        if attach is not None:
            mats.append(posed[attach[0]] @ attach[1])
            continue
        if k is None and extra is not None:
            a = skeleton.index[extra[0]]
            bone = posed[a] @ extra[1]
            mats.append(bone if mesh["rigid"] else bone @ numpy.linalg.inv(skeleton.bind[a] @ extra[1]))
        elif k is None:
            mats.append(numpy.eye(4))
        elif mesh["rigid"]:
            mats.append(posed[k])
        else:
            mats.append(posed[k] @ skeleton.inverse[k])
    mats = numpy.array(mats) if mats else numpy.eye(4)[None]
    out = numpy.zeros((len(pos), 3))
    total = numpy.zeros(len(pos))
    for c in range(idx.shape[1]):
        w = wt[:, c]
        m = mats[numpy.clip(idx[:, c], 0, len(mats) - 1)]
        out += w[:, None] * numpy.einsum("nij,nj->ni", m, pos)[:, :3]
        total += w
    total[total == 0] = 1
    return out / total[:, None]


def pose(gait, phase):
    R = math.radians
    s, c = math.sin(2 * math.pi * phase), math.cos(2 * math.pi * phase)
    if gait in (2, 3, 4):
        pedal = math.sin(2 * math.pi * phase) if gait == 2 else 0.0
        legs = {2: (-70, 85), 3: (-80, 95), 4: (-60, 70)}[gait]
        p = {
            "LThigh": euler([0, R(legs[0] + 14 * pedal), R(-8 if gait == 4 else 0)]),
            "RThigh": euler([0, R(legs[0] - 14 * pedal), R(8 if gait == 4 else 0)]),
            "LLeg": euler([0, R(legs[1] - 10 * pedal), 0]),
            "RLeg": euler([0, R(legs[1] + 10 * pedal), 0]),
            "LArmA": euler([0, 0, R(-62)]) @ euler([0, R(-45 if gait == 2 else -25), 0]),
            "RArmA": euler([0, 0, R(62)]) @ euler([0, R(-45 if gait == 2 else -25), 0]),
            "LForeArm": euler([0, R(-30), 0]),
            "RForeArm": euler([0, R(-30), 0]),
            "Spine1": euler([0, R(-14 if gait == 2 else -4), 0]),
        }
        return p, 0.0
    if gait == 1:
        a, k, b, lean, elbow, bob = 42, 75, 45, 12, 70, 0.6
    else:
        a, k, b, lean, elbow, bob = 24, 30, 22, 2, 12, 0.3
    if phase is None:
        return {"LArmA": euler([0, 0, R(-72)]), "RArmA": euler([0, 0, R(72)]),
                "LForeArm": euler([0, R(-8), 0]), "RForeArm": euler([0, R(-8), 0])}, 0.0
    return {
        "LThigh": euler([0, R(-a * s), 0]),
        "RThigh": euler([0, R(a * s), 0]),
        "LLeg": euler([0, R(k * max(0.0, c) + 4), 0]),
        "RLeg": euler([0, R(k * max(0.0, -c) + 4), 0]),
        "LArmA": euler([0, 0, R(-72)]) @ euler([0, R(b * s), 0]),
        "RArmA": euler([0, 0, R(72)]) @ euler([0, R(-b * s), 0]),
        "LForeArm": euler([0, R(-elbow), 0]),
        "RForeArm": euler([0, R(-elbow), 0]),
        "Spine1": euler([0, R(-lean), 0]),
    }, -abs(c) * bob


def _raster(tris, uvs, texs, shade, n):
    depth = numpy.full((n, n), numpy.inf)
    color = numpy.zeros((n, n, 3))
    for k in range(len(tris)):
        if k % 64 == 63:
            time.sleep(0)
        (x0, y0, z0), (x1, y1, z1), (x2, y2, z2) = tris[k]
        minx, maxx = max(0, int(min(x0, x1, x2))), min(n - 1, int(max(x0, x1, x2)) + 1)
        miny, maxy = max(0, int(min(y0, y1, y2))), min(n - 1, int(max(y0, y1, y2)) + 1)
        if minx > maxx or miny > maxy:
            continue
        area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0)
        if abs(area) < 1e-9:
            continue
        gx, gy = numpy.meshgrid(numpy.arange(minx, maxx + 1) + 0.5, numpy.arange(miny, maxy + 1) + 0.5)
        w0 = ((x1 - gx) * (y2 - gy) - (x2 - gx) * (y1 - gy)) / area
        w1 = ((x2 - gx) * (y0 - gy) - (x0 - gx) * (y2 - gy)) / area
        w2 = 1 - w0 - w1
        inside = (w0 >= -1e-6) & (w1 >= -1e-6) & (w2 >= -1e-6)
        if not inside.any():
            continue
        z = w0 * z0 + w1 * z1 + w2 * z2
        sub = depth[miny:maxy + 1, minx:maxx + 1]
        tex = texs[k]
        if tex is not None:
            uv = uvs[k]
            th, tw = tex.shape[:2]
            u = w0 * uv[0, 0] + w1 * uv[1, 0] + w2 * uv[2, 0]
            v = w0 * uv[0, 1] + w1 * uv[1, 1] + w2 * uv[2, 1]
            texel = tex[((1 - numpy.mod(v, 1.0)) * th).astype(int) % th, (numpy.mod(u, 1.0) * tw).astype(int) % tw]
            ok = inside & (z < sub) & (texel[..., 3] > 100)
            rgb = texel[..., :3].astype(float)
        else:
            ok = inside & (z < sub)
            rgb = numpy.full(z.shape + (3,), 200.0)
        if not ok.any():
            continue
        sub[ok] = z[ok]
        color[miny:maxy + 1, minx:maxx + 1][ok] = rgb[ok] * shade[k]
    return depth, color


def draw(model, gait, phase, pitch, yaw):
    n = ctr_avatar.SIZE * ctr_avatar.SCALE
    span = ctr_avatar.SPAN
    body_pose, bob = pose(gait, phase)
    posed = model.skeleton.world(body_pose)
    unit = model.height
    cp, sp = math.cos(pitch), math.sin(pitch)
    inverse = numpy.array([[math.cos(-yaw), 0, math.sin(-yaw)], [0, 1, 0], [-math.sin(-yaw), 0, math.cos(-yaw)]])
    right = inverse @ numpy.array([1.0, 0.0, 0.0])
    up = inverse @ numpy.array([0.0, cp, -sp])
    forward = inverse @ numpy.array([0.0, -sp, -cp])
    anchor = numpy.array([0.0, ctr_avatar.ANCHOR_Y, 0.0])
    lift = numpy.array([0.0, 0.0, 0.0])
    if gait in SEAT:
        waist = posed[model.skeleton.index["Waist"]][1, 3] / unit if "Waist" in model.skeleton.index else 0.37
        lift = numpy.array([0.0, SEAT[gait] - waist, {2: -0.02, 3: -0.08, 4: -0.06}[gait]])
    else:
        lift = numpy.array([0.0, bob / unit, 0.0])
    light = LIGHT
    tris, uvs, texs, shades = [], [], [], []
    scale = n / span
    for mesh in model.meshes:
        p = _skin(mesh, model.skeleton, posed) / unit + lift
        rel = p - anchor
        sx = n / 2 + (rel @ right) * scale
        sy = n / 2 - (rel @ up) * scale
        sz = rel @ forward + 4.0
        t = mesh["tri"]
        normal = numpy.cross(p[t[:, 1]] - p[t[:, 0]], p[t[:, 2]] - p[t[:, 0]])
        length = numpy.linalg.norm(normal, axis=1)
        length[length == 0] = 1
        lam = numpy.abs((normal / length[:, None]) @ light)
        tone = numpy.where(lam > 0.35, 1.0, 0.8)
        tex = mesh["tex"]
        for key, col in model.tint.items():
            if tex is not None and key in mesh["texname"]:
                tex = (tex.astype(float) * numpy.array(col + (255,)) / 255).astype(numpy.uint8)
                break
        pts = numpy.stack([sx, sy, sz], 1)
        tris.append(pts[t])
        uvs.append(mesh["uv"][t])
        texs += [tex] * len(t)
        shades.append(tone)
    if not tris:
        return numpy.full((n, n), numpy.inf), numpy.zeros((n, n, 3))
    tris, uvs, shades = numpy.concatenate(tris), numpy.concatenate(uvs), numpy.concatenate(shades)
    area = ((tris[:, 1, 0] - tris[:, 0, 0]) * (tris[:, 2, 1] - tris[:, 0, 1])
            - (tris[:, 2, 0] - tris[:, 0, 0]) * (tris[:, 1, 1] - tris[:, 0, 1]))
    keep = numpy.where(area < 0)[0]
    return _raster(tris[keep], uvs[keep], [texs[i] for i in keep], shades[keep], n)


def render(model, gait, phase, pitch, yaw, colors=None):
    depth, color = draw(model, gait, phase, pitch, yaw)
    if gait in (2, 3, 4):
        vd, vc = ctr_avatar._trace(ctr_avatar.figure(0, gait, phase, colors, rider=False), pitch, yaw)
        nearer = vd < depth
        depth = numpy.where(nearer, vd, depth)
        color = numpy.where(nearer[..., None], vc, color)
    return ctr_avatar.compose(depth, color, pitch, gait)


class Heroes:
    def __init__(self, rom_path, game_key):
        self.models = {}
        self.fallback = ctr_avatar.Avatars()
        self.cache = OrderedDict()
        self.queue = []
        self.pending = set()
        self.lock = threading.Condition()
        self.ready = False
        self.closed = False
        self.rom_path, self.game_key = rom_path, game_key
        threading.Thread(target=self._run, daemon=True).start()

    def _run(self):
        try:
            if self.rom_path and self.game_key in ("POKEMON X", "POKEMON Y"):
                self.models = load_gen6(self.rom_path)
            elif self.rom_path and self.game_key in GEN7:
                self.models = load_gen7(self.rom_path)
        except Exception:
            self.models = {}
        self.ready = True
        while not self.closed:
            with self.lock:
                while not self.queue and not self.closed:
                    self.lock.wait(1.0)
                if self.closed:
                    return
                key = self.queue.pop()
            try:
                gender, gait, frame, pitch_step, yaw_step, colors = key
                image = render(self.models[gender], gait, frame / 4, math.radians(pitch_step * 5),
                               yaw_step * math.pi / 8, colors)
                image.info["key"] = ("hero",) + key
            except Exception:
                image = None
            with self.lock:
                self.pending.discard(key)
                if image is not None:
                    self.cache[key] = image
                    while len(self.cache) > ctr_avatar.CACHE:
                        self.cache.popitem(last=False)

    def get(self, gender, gait, frame, pitch, yaw, colors=None):
        key = (gender, gait, frame, round(math.degrees(pitch) / 5), int(round(yaw / (math.pi / 8))) % 16, colors)
        if self.ready and gender in self.models:
            with self.lock:
                image = self.cache.get(key)
                if image is not None:
                    self.cache.move_to_end(key)
                    return image
                if key not in self.pending:
                    self.pending.add(key)
                    self.queue.append(key)
                    self.lock.notify()
        return self.fallback.get(gender, gait, frame, pitch, yaw, colors)

    def close(self):
        self.closed = True
        with self.lock:
            self.lock.notify_all()

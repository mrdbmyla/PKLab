import re
import struct

BASE = 0x100000
STEPS = {
    "XY": [[6], [76], [21], [22], [23], [24], [25], [26], [187, 269, 270, 271, 276]],
    "ORAS": [[561], [563], [567], [569], [570], [571], [552], [572], [553, 554, 555, 556, 557]],
    "SM": [[23], [90], [154], [155], [149, 152, 153, 156, 129, 413, 414]],
    "USUM": [[23], [90], [154], [497], [149, 153, 156, 489, 494, 495, 496]],
}
TEXT_END = {"XY": 0x43C000, "ORAS": 0x47A000, "SM": 0x496000, "USUM": 0x4BA000}
FLAG = {"XY": (0xE2850F52, 0xE3A01EA5), "ORAS": (0xE2850D05, 0xE3A01EAA)}
OBEY = {"SM": 0x31D, "USUM": 0x321}
OBEY_LEVELS = bytes((20, 35, 50, 65, 80, 100))


def _pattern(*words):
    return re.compile(b"".join(w if isinstance(w, bytes) else re.escape(struct.pack("<I", w)) for w in words), re.S)


ANY, BL = b"....", b"...\xeb"
SETUP = re.compile(rb"\xd8\x10\xa0\xe3...\xeb\x00\x00\x50\xe3(?:..[\xc4\xc6]\x05...\x0a|\x00\xf0\x20\xe3\x00\xf0\x20\xe3)", re.S)
EGG = _pattern(0xE92D4070, 0xE1A04000, 0xE590000C, 0xE1A06001, BL, 0xE1A05000, 0xE594000C, BL, 0xE3560000)
GROW = {6: _pattern(0xE92D4070, 0xE1A02001, 0xE59F6054, 0xE1A01000, 0xE2864018, 0xE8940011, BL),
        7: _pattern(0xE92D4070, 0xE1A02001, 0xE59F6054, 0xE1A01000, 0xE2864010, 0xE8940011, BL)}
MINEXP = {6: _pattern(0xE3500064, 0x83A00064, 0xE1A01000, 0xE59F0004, 0xE590001C, b"...\xea"),
          7: _pattern(0xE3500064, 0x83A00064, 0xE1A01000, 0xE59F0004, 0xE5900014, b"...\xea")}
GETFLAG = _pattern(0xE3510000, 0xE92D4010, b"...\x0a", 0xE3510A03)
PROGRESS = {"XY": _pattern(0xE5950000, ANY, 0xE2805A13, 0xE2855F52, 0xE1A00005, BL),
            "ORAS": _pattern(0xE5950000, ANY, 0xE2805801, 0xE2855D00 | 0xC5, 0xE1A00005, BL)}

HOOK6 = """
E59E2010 ldr r2, [lr, #0x10]
ldr r3 =EA000015
E1520003 cmp r2, r3
059E2030 ldreq r2, [lr, #0x30]
ldreq r3 =E7960105
01520003 cmpeq r2, r3
bne orig
E92D41F3 push {r0, r1, r4, r5, r6, r7, r8, lr}
E0844104 add r4, r4, r4, lsl #2
E0866104 add r6, r6, r4, lsl #2
E5960000 ldr r0, [r6]
E3500000 cmp r0, #0
beq out
E59B7004 ldr r7, [fp, #4]
E5977010 ldr r7, [r7, #0x10]
E597007C ldr r0, [r7, #0x7c]
E5905000 ldr r5, [r0]
E2855A13 add r5, r5, #0x13000
@flags
@flag
bl getflag
E3500000 cmp r0, #0
bne out
E5D750A3 ldrb r5, [r7, #0xa3]
E3550008 cmp r5, #8
83A05008 movhi r5, #8
adr r0 caps
E7D05005 ldrb r5, [r0, r5]
E3550064 cmp r5, #100
bhs out
E1D800BC ldrh r0, [r8, #0xc]
E3A01000 mov r1, #0
bl grow
E1A00005 mov r0, r5
bl minexp
E5981008 ldr r1, [r8, #8]
E0500001 subs r0, r0, r1
33A00000 movlo r0, #0
E5961000 ldr r1, [r6]
E1510000 cmp r1, r0
85860000 strhi r0, [r6]
E3500000 cmp r0, #0
bne out
E1D801B0 ldrh r0, [r8, #0x10]
E3500000 cmp r0, #0
beq out
E8BD41F3 pop {r0, r1, r4, r5, r6, r7, r8, lr}
E92D4008 push {r3, lr}
bl orig
E8BD4008 pop {r3, lr}
E3500000 cmp r0, #0
112FFF1E bxne lr
E28EF06C add pc, lr, #0x6c
out:
E8BD41F3 pop {r0, r1, r4, r5, r6, r7, r8, lr}
orig:
E92D4070 push {r4, r5, r6, lr}
b egg
"""

HOOK7 = """
E59E2010 ldr r2, [lr, #0x10]
ldr r3 =E3A0100D
E1520003 cmp r2, r3
059E2008 ldreq r2, [lr, #8]
ldreq r3 =1A000004
01520003 cmpeq r2, r3
bne orig
E59DC004 ldr ip, [sp, #4]
E59C200C ldr r2, [ip, #0xc]
ldr r3 =E0857204
E1520003 cmp r2, r3
059C204C ldreq r2, [ip, #0x4c]
ldreq r3 =E5D00019
01520003 cmpeq r2, r3
bne orig
E92D41F3 push {r0, r1, r4, r5, r6, r7, r8, lr}
E59D4020 ldr r4, [sp, #0x20]
E0855204 add r5, r5, r4, lsl #4
E5950000 ldr r0, [r5]
E3500000 cmp r0, #0
beq out
E59B7004 ldr r7, [fp, #4]
E597700C ldr r7, [r7, #0xc]
@obey
E3560064 cmp r6, #100
bhs out
E2566014 subs r6, r6, #20
33A06000 movlo r6, #0
E0866186 add r6, r6, r6, lsl #3
E1A063A6 lsr r6, r6, #7
adr r0 caps
E7D06006 ldrb r6, [r0, r6]
E3560064 cmp r6, #100
bhs out
E1D900BC ldrh r0, [sb, #0xc]
E3A01000 mov r1, #0
bl grow
E1A00006 mov r0, r6
bl minexp
E5991008 ldr r1, [sb, #8]
E0500001 subs r0, r0, r1
33A00000 movlo r0, #0
E5951000 ldr r1, [r5]
E1510000 cmp r1, r0
85850000 strhi r0, [r5]
E3500000 cmp r0, #0
bne out
E1D901B0 ldrh r0, [sb, #0x10]
E3500000 cmp r0, #0
beq out
E8BD41F3 pop {r0, r1, r4, r5, r6, r7, r8, lr}
E92D4008 push {r3, lr}
bl orig
E8BD4008 pop {r3, lr}
E3500000 cmp r0, #0
112FFF1E bxne lr
E8BD4010 pop {r4, lr}
E0857204 add r7, r5, r4, lsl #4
E28EF048 add pc, lr, #0x48
out:
E8BD41F3 pop {r0, r1, r4, r5, r6, r7, r8, lr}
orig:
E92D4070 push {r4, r5, r6, lr}
b egg
"""
COND = {"beq": 0x0A, "bne": 0x1A, "bhs": 0x2A, "b": 0xEA, "bl": 0xEB}


class CapError(ValueError):
    pass


def branch(src, dst, op="b"):
    d = dst - src - 8
    if src % 4 or dst % 4 or not -0x2000000 <= d < 0x2000000:
        raise CapError("branche hors de portée")
    return COND[op] << 24 | d >> 2 & 0xFFFFFF


def branch_target(src, word):
    d = word & 0xFFFFFF
    return src + 8 + ((d - (1 << 24) if d & 0x800000 else d) << 2)


def assemble(source, base, symbols, caps):
    lines = [x for x in source.split("\n") if x]
    labels, at = dict(symbols), base
    for x in lines:
        if x.endswith(":"):
            labels[x[:-1]] = at
        else:
            at += 4
    pool = []
    for x in lines:
        if "=" in x and x.split("=")[1] not in pool:
            pool.append(x.split("=")[1])
    for v in pool:
        labels["=" + v] = at
        at += 4
    labels["caps"] = at
    out, at = bytearray(), base
    for x in lines:
        if x.endswith(":"):
            continue
        part = x.split(" ")
        if x[0] == "@":
            w = labels[x]
        elif part[0] in COND:
            w = branch(at, labels[part[1]], part[0])
        elif part[0] in ("ldr", "ldreq"):
            w = (0xE59F0000 if part[0] == "ldr" else 0x059F0000) | int(part[1][1:]) << 12 | labels[part[2]] - at - 8
        elif part[0] == "adr":
            w = 0xE28F0000 | int(part[1][1:]) << 12 | labels[part[2]] - at - 8
        else:
            w = int(part[0], 16)
        out += struct.pack("<I", w)
        at += 4
    for v in pool:
        out += struct.pack("<I", int(v, 16))
    out += bytes(caps)
    return bytes(out) + bytes(-len(out) % 4)


def _one(pattern, code, end, what):
    hits = [m.start() for m in pattern.finditer(code, 0, end) if not m.start() % 4]
    if len(hits) != 1:
        raise CapError(f"{what} {'introuvable' if not hits else 'ambigu'}")
    return hits[0]


def _word(code, at):
    return struct.unpack_from("<I", code, at)[0]


def _check6(code, family, end, setup, flag):
    if struct.pack("<I", 0xE584507C) not in code[max(0, setup - 0x140):setup] \
            or struct.pack("<I", 0xE5C400A3) not in code[setup:setup + 0x60]:
        raise CapError("compteur de badges introuvable")
    hits = [m for m in PROGRESS[family].finditer(code, setup, min(end, setup + 0x100)) if not m.start() % 4]
    if len(hits) != 1:
        raise CapError("drapeaux d'événements introuvables")
    at = hits[0].end() - 4
    if branch_target(at, _word(code, at)) != flag:
        raise CapError("lecture des drapeaux inattendue")


def _check7(code, family, setup):
    part = code[setup:setup + 0x80]
    hits = [i for i in range(0, len(part) - 7, 4) if _word(part, i) == 0xE7D10000
            and _word(part, i + 4) == 0xE5C60000 | OBEY[family]]
    if len(hits) != 1:
        raise CapError("niveau des tampons introuvable")
    for i in range(0, hits[0], 4):
        w = _word(part, i)
        if w & 0xFFFFF000 == 0xE59F1000:
            table = _word(code, setup + i + 8 + (w & 0xFFF)) - BASE
            if code[table:table + 6] == OBEY_LEVELS:
                return
    raise CapError("table des tampons inattendue")


def _records(code, family, caps):
    end = TEXT_END[family]
    if len(code) < end:
        raise CapError("code du jeu trop court")
    gen = 6 if family in FLAG else 7
    setup = _one(SETUP, code, end, "préparation du combat")
    egg = _one(EGG, code, end, "test d'œuf")
    grow = _one(GROW[gen], code, end, "courbe d'expérience")
    minexp = _one(MINEXP[gen], code, end, "seuil d'expérience")
    symbols = {"egg": egg + 4, "grow": grow, "minexp": minexp}
    if gen == 6:
        flag = _one(GETFLAG, code, end, "drapeau de Maître")
        _check6(code, family, end, setup, flag)
        symbols.update({"getflag": flag, "@flags": FLAG[family][0], "@flag": FLAG[family][1]})
    else:
        _check7(code, family, setup)
        symbols["@obey"] = 0xE5D76000 | OBEY[family]
    used = len(code[:end].rstrip(b"\0"))
    start = (used + 0x13) & ~0xF
    if end - used >= 0x1000:
        raise CapError("fin du code inattendue")
    blob = assemble(HOOK6 if gen == 6 else HOOK7, start, symbols, caps)
    if start + len(blob) > end:
        raise CapError("pas assez de place")
    return [(start, blob), (egg, struct.pack("<I", branch(egg, start)))]


def patch(code, family, caps, log):
    try:
        if family not in STEPS:
            raise CapError("jeu non pris en charge")
        caps = list(caps or [])
        if len(caps) != len(STEPS[family]) or any(type(c) is not int or not 1 <= c <= 100 for c in caps):
            raise CapError(f"{len(STEPS[family])} plafonds entre 1 et 100 attendus")
        out = _records(bytes(code), family, caps)
    except (CapError, struct.error) as e:
        log.append(f"Level cap : NON appliqué ({e})")
        return []
    what = "badges obtenus" if family in FLAG else "grandes épreuves réussies"
    log.append(f"Level cap : {' / '.join(str(c) for c in caps[:-1])} selon les {what}, "
               f"{caps[-1]} pour la Ligue, puis aucun plafond après le titre de Maître")
    return out

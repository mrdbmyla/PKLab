import re
import struct

GAMES2 = ("GOLD", "SILVER", "CRYSTAL")
GAMES3 = ("RUBY", "SAPPHIRE", "EMERALD", "FIRERED", "LEAFGREEN")
TITLES = {"GOLD": b"POKEMON_GLD", "SILVER": b"POKEMON_SLV", "CRYSTAL": b"PM_CRYSTAL",
          "RUBY": b"POKEMON RUBY", "SAPPHIRE": b"POKEMON SAPP", "EMERALD": b"POKEMON EMER",
          "FIRERED": b"POKEMON FIRE", "LEAFGREEN": b"POKEMON LEAF"}

_HOENN = [[264], [265], [266], [267], [268], [269], [270], [271], [260, 261, 262, 263, 334]]
_KANTO3 = [[413], [414], [415], [416], [417], [419], [418], [349], [409, 410, 411, 412, 437, 438, 439]]
_JOHTO = [[(1, 0)], [(3, 0)], [(2, 0)], [(4, 0)], [(7, 0)], [(6, 0)], [(5, 0)], [(8, 0)],
          [(11, 0), (15, 0), (13, 0), (14, 0), (16, 0), (19, 0)],
          [(35, 0)], [(18, 0)], [(21, 0)], [(26, 0)], [(17, 0)], [(46, 0)], [(64, 0)], [(63, 0)]]
STEPS = {"GOLD": _JOHTO, "SILVER": _JOHTO, "CRYSTAL": _JOHTO, "RUBY": _HOENN, "SAPPHIRE": _HOENN,
         "EMERALD": _HOENN, "FIRERED": _KANTO3, "LEAFGREEN": _KANTO3}

MAGIC = b"PKLVLCAP"
GBA = 0x08000000


class _Refus(Exception):
    pass


def _caps(caps, game):
    try:
        caps = list(caps)
    except TypeError:
        raise _Refus("plafonds invalides")
    if len(caps) != len(STEPS[game]):
        raise _Refus(f"{len(caps)} plafonds au lieu de {len(STEPS[game])}")
    if any(isinstance(c, bool) or not isinstance(c, int) or not 2 <= c <= 100 for c in caps):
        raise _Refus("plafond hors de 2 à 100")
    for k in range(1, len(caps)):
        caps[k] = max(caps[k - 1], caps[k])
    return bytes(caps)


def _once(pat, rom, what, lo=0, hi=None):
    hits = list(re.compile(pat, re.S).finditer(rom, lo, len(rom) if hi is None else hi))
    if len(hits) != 1:
        raise _Refus(f"{what} introuvable : {len(hits)} au lieu de 1")
    return hits[0]


def _previous(rom, code_at, jump):
    hits = [m.start() for m in re.finditer(re.escape(MAGIC), rom)]
    if not hits:
        return None
    if len(hits) != 1 or rom.count(jump(hits[0] + code_at)) != 1:
        raise _Refus("ancien plafond illisible")
    return hits[0]


G2_SITE = (rb"\x3e\x01\xcd(?P<param>..)\x7e\xfe\x7e\xcc..(?P<site>\xf0(?P<q3>.)\xea(?P<s1>..)\xf0(?P<q2>.)\xea(?P<s0>..))"
           rb"\xfa..\x21..\xcd..\x21..\xcd")
G2_EXP = rb"\x19\x7e\xea(?P<species>..)\xcd(?P<base>..)\xc5\x16\x64\x21(?P<exp>..)\x3e(?P<bank>.)\xcf\xc1"
G2_JOHTO = rb"\xfa(..)\x57\xe6\x04\x87\x87\x47\x7a\xe6\x10\x0f\x0f\x4f"


def _asm2(items):
    out, labels, fix = bytearray(), {}, []
    for it in items:
        if isinstance(it, str):
            labels[it] = len(out)
        elif isinstance(it, tuple):
            out += bytes([it[0], 0])
            fix.append((len(out), it[1]))
        else:
            out += it
    for at, name in fix:
        d = labels[name] - at
        if not -128 <= d <= 127:
            raise _Refus("saut trop long")
        out[at - 1] = d & 0xFF
    return bytes(out)


def _u16(b):
    return b[0] | b[1] << 8


def _w(v):
    return struct.pack("<H", v)


def _bank_free(rom, bank):
    end = (bank + 1) * 0x4000
    i = end
    while i > end - 0x4000 and rom[i - 1] == 0:
        i -= 1
    return i + 16, end - i - 16


def _jump2(at):
    return bytes([0x3E, at // 0x4000, 0x21]) + _w(at % 0x4000 + 0x4000) + b"\xcf\0\0\0\0"


def _patch2(rom, caps):
    r = bytes(rom)
    old = _previous(r, len(MAGIC) + len(caps), _jump2)
    if old is not None:
        return [(old + len(MAGIC), caps)]
    m = _once(G2_SITE, r, "calcul de l'expérience")
    e = _once(G2_EXP, r, "calcul du niveau maximal", m.start(), m.start() + 220)
    badges = _u16(_once(G2_JOHTO, r, "badges de Johto").group(1))
    _once(rb"\xfa" + re.escape(_w(badges + 1)) + rb"\x47\xfa" + re.escape(_w(badges)) + rb"\x4f", r, "badges de Kanto")
    s0, s1, q3 = _u16(m["s0"]), _u16(m["s1"]), m["q3"][0]
    if s1 != s0 + 1 or m["q2"][0] != q3 - 1:
        raise _Refus("calcul de l'expérience inattendu")
    species, base, exp = e["species"], e["base"], e["exp"]
    bank = m.start() // 0x4000

    def code(at):
        return _asm2([
            bytes([0xF0, q3, 0xEA]) + _w(s1), bytes([0xF0, q3 - 1, 0xEA]) + _w(s0),
            b"\xfa" + _w(badges) + b"\x67\xfa" + _w(badges + 1) + b"\x6f\x01\x00\x10",
            "bit", b"\x29\x79\xce\x00\x4f\x05", (0x20, "bit"),
            b"\x21" + _w((at + len(MAGIC)) % 0x4000 + 0x4000) + b"\x09\x7e\xfe\x64\xd0\x57\xd5",
            b"\xaf\xcd" + m["param"] + b"\x7e\xea" + species + b"\xcd" + base,
            b"\xd1\x21" + exp + b"\x3e" + e["bank"] + b"\xcf",
            b"\x3e\x0a\xcd" + m["param"],
            bytes([0xF0, q3, 0x96, 0x5F, 0x2B, 0xF0, q3 - 1, 0x9E, 0x57, 0x2B, 0xF0, q3 - 2, 0x9E]),
            (0x38, "zero"), b"\xc0",
            b"\x21" + _w(s1) + b"\x7e\x93\x2b\x7e\x9a\xd8", (0x18, "set"),
            "zero", b"\x11\x00\x00",
            "set", b"\x21" + _w(s0) + b"\x7a\x22\x73\xc9"])

    need = len(MAGIC) + len(caps) + len(code(0))
    banks = [(b, 0) for b in (bank, e["bank"][0])]
    banks += [(b, 0x400) for b in sorted(range(1, len(r) // 0x4000), key=lambda b: -_bank_free(r, b)[1])]
    for b, spare in banks:
        at, room = _bank_free(r, b)
        if room >= need + spare:
            break
    else:
        raise _Refus("pas de place libre dans la ROM")
    return [(at, MAGIC + caps + code(at)), (m.start("site"), _jump2(at + len(MAGIC) + len(caps)))]


G3_LOOP = b"\x19\x2C\x00\xD1\x01\x36\x01\x37\x05\x2F"
G3_LEVEL = rb"\x38\x21(....)\x64\x28.\xd1"
G3_SITE = {False: rb"(?P<reg>\x89\x46|\x81\x46)(?P<site>.\x48\x01\x68\x01\x20\x01\x40\x00\x29).\xd0",
           True: rb"(?P<reg>\x98\x46)(?P<site>.\x48\x00\x88\x01\x21\x01\x40\x00\x29).\xd0"}
G3_FLAG = (rb"\x10\xb5\x00\x04\x04\x0c\x20\x1c....\x00\x28\x09\xd0\x00\x78\x07\x21\x21\x40\x08\x41\x01\x21\x08\x40"
           rb"\x00\x28\x01\xd0\x01\x20\x00\xe0\x00\x20\x10\xbc\x02\xbc\x08\x47")
EXP_TOP = [1000000, 600000, 1640000, 1059860, 800000, 1250000]
FLAGS3 = {"RUBY": (0x807, 0x804), "SAPPHIRE": (0x807, 0x804), "EMERALD": (0x867, 0x864),
          "FIRERED": (0x820, 0x82C), "LEAFGREEN": (0x820, 0x82C)}


def _h(r, o):
    return struct.unpack_from("<H", r, o)[0]


def _lit(r, at, rd=None):
    ins = _h(r, at)
    if ins >> 11 != 9 or rd is not None and ins >> 8 & 7 != rd:
        raise _Refus("code de l'expérience inattendu")
    return struct.unpack_from("<I", r, ((at + 4) & ~3) + (ins & 0xFF) * 4)[0]


def _bl(r, at):
    a, b = _h(r, at), _h(r, at + 2)
    if a >> 11 != 0x1E or b >> 11 != 0x1F:
        raise _Refus("appel inattendu")
    off = (a & 0x7FF) << 12 | (b & 0x7FF) << 1
    return at + 4 + (off - 0x800000 if off >= 0x400000 else off)


def _asm3(items, pool):
    labels, n = {}, 0
    for it in items:
        if isinstance(it, str):
            labels[it] = n
        else:
            n += 4 if isinstance(it, tuple) and it[0] == "bl" else 2
    if n % 4:
        items, n = items + [0x46C0], n + 2
    words = []
    out = []
    for it in items:
        here = 2 * len(out)
        if isinstance(it, str):
            continue
        if isinstance(it, int):
            out.append(it)
        elif it[0] == "ldr":
            value = pool[it[2]]
            if value not in words:
                words.append(value)
            out.append(0x4800 | it[1] << 8 | (n + 4 * words.index(value) - ((here + 4) & ~3)) >> 2)
        elif it[0] == "bl":
            d = labels[it[1]] - here - 4
            out += [0xF000 | d >> 12 & 0x7FF, 0xF800 | d >> 1 & 0x7FF]
        else:
            out.append(it[0] | (labels[it[1]] - here - 4) >> 1 & 0xFF)
    return struct.pack(f"<{len(out)}H", *out) + b"".join(struct.pack("<I", w) for w in words)


def _site3(site, code):
    jump = b"\x00\x48\x00\x47" + struct.pack("<I", GBA + code | 1)
    return b"\xc0\x46" + jump if site % 4 else jump + b"\xc0\x46"


CAPS3 = 12
CODE3 = len(MAGIC) + CAPS3


def _patch3(rom, game, caps):
    r = bytes(rom)
    caps = caps.ljust(CAPS3, b"\0")
    old = _previous(r, CODE3, lambda c: b"\x00\x48\x00\x47" + struct.pack("<I", GBA + c | 1))
    if old is not None:
        return [(old + len(MAGIC), caps)]
    s = _once(re.escape(G3_LOOP), r, "calcul de l'expérience", 0, 0x80000).start()
    rs = game in ("RUBY", "SAPPHIRE")
    lv = _once(G3_LEVEL, r, "test du niveau 100", s + 0x100, s + 0x180)
    get_mon = _bl(r, lv.start(1))
    party = _lit(r, lv.start() - 4, 1)
    m = _once(G3_SITE[rs], r, "calcul du gain", s + 0x200, s + 0x320)
    site = m.start("site")
    damage = _lit(r, m.start() - 2)
    battle = _lit(r, site, 0)
    species = _lit(r, s + 0xC, 3) - GBA
    if rs:
        holder = _lit(r, s + 0x110, 5) + _lit(r, lv.start() - 14, 1)
    else:
        holder = _lit(r, s + 0x104, 5)
        if _h(r, lv.start() - 10) != 0x7C01:
            raise _Refus("code de l'expérience inattendu")
    if any(not (0x2000000 <= a < 0x2040000 or 0x3000000 <= a < 0x3008000) for a in (party, damage, battle, holder)):
        raise _Refus("adresses inattendues")
    if not 0 < species < len(r) - 28 * 412 or any(r[species + 28 * i + 0x13] > 5 for i in range(1, 412)):
        raise _Refus("table des espèces inattendue")
    flag_get = _once(G3_FLAG, r, "lecture des badges").start()
    tables = [t.start() for t in re.finditer(re.escape(struct.pack("<6I", 0, 1, 8, 27, 64, 125)), r)
              if t.start() + 404 * 6 <= len(r)
              and [struct.unpack_from("<I", r, t.start() + 404 * i + 400)[0] for i in range(6)] == EXP_TOP]
    if len(tables) != 1:
        raise _Refus("table d'expérience introuvable")
    pool = {"clear": FLAGS3[game][1], "badge": FLAGS3[game][0], "flag": GBA + flag_get | 1,
            "caps": 0, "holder": holder, "party": party, "mon": GBA + get_mon | 1, "species": GBA + species,
            "size": 404, "exp": GBA + tables[0], "damage": damage, "battle": battle, "back": GBA + site + 10 | 1}
    items = [
        0xB4FC,
        ("ldr", 0, "clear"), ("ldr", 3, "flag"), ("bl", "far"), 0x2800, (0xD100, "out"),
        0x2400, 0x2500,
        "badge", ("ldr", 0, "badge"), 0x1940, ("ldr", 3, "flag"), ("bl", "far"), 0x1824, 0x3501, 0x2D08, (0xD100, "badge"),
        ("ldr", 1, "caps"), 0x5D0C, 0x2C64, (0xD200, "out"),
        ("ldr", 0, "holder"), *([0x7800] if rs else [0x6800, 0x7C00]),
        0x2164, 0x4348, ("ldr", 1, "party"), 0x1845,
        0x1C28, 0x210B, ("ldr", 3, "mon"), ("bl", "far"),
        0x211C, 0x4348, ("ldr", 1, "species"), 0x1840, 0x7CC0,
        ("ldr", 1, "size"), 0x4348, ("ldr", 1, "exp"), 0x1840, 0x00A1, 0x5846,
        0x1C28, 0x2119, ("ldr", 3, "mon"), ("bl", "far"),
        0x1A36, (0xD200, "room"), 0x2600,
        "room", ("ldr", 1, "damage"), 0x6808, 0x42B0, (0xD900, "out"), 0x600E,
        "out", 0xBCFC, ("ldr", 0, "battle"), *([0x8800, 0x2101, 0x4001] if rs else [0x6801, 0x2001, 0x4001]),
        ("ldr", 0, "back"), 0x2900, 0x4700,
        "far", 0x4718]
    need = CODE3 + len(_asm3(items, pool))
    runs = [(t.end() - t.start(), t.start()) for t in re.finditer(rb"\xff{4096,}", r)]
    size, start = max(runs, default=(0, 0))
    at = (start + 0x1000 + 3) & ~3
    if at + need + 0x100 > start + size:
        raise _Refus("pas de place libre dans la ROM")
    pool["caps"] = GBA + at + len(MAGIC)
    return [(at, MAGIC + caps + _asm3(items, pool)), (site, _site3(site, at + CODE3))]


def patch(rom, game, caps, log):
    try:
        if game not in STEPS:
            raise _Refus(f"jeu non géré : {game}")
        values = _caps(caps, game)
        head = 0x134 if game in GAMES2 else 0xA0
        if bytes(rom[head:head + len(TITLES[game])]) != TITLES[game]:
            raise _Refus("la ROM n'est pas celle du jeu annoncé")
        edits = _patch2(rom, values) if game in GAMES2 else _patch3(rom, game, values)
    except (_Refus, struct.error, IndexError) as e:
        log.append(f"Level cap : NON appliqué ({e or 'ROM illisible'})")
        return False
    for at, data in edits:
        rom[at:at + len(data)] = data
    if game in GAMES2:
        struct.pack_into(">H", rom, 0x14E, (sum(rom) - rom[0x14E] - rom[0x14F]) & 0xFFFF)
    log.append("Level cap : plafond selon les badges : "
               + ", ".join(f"{k} → niv. {c}" for k, c in enumerate(values))
               + (" ; aucun plafond après le titre de Maître" if game in GAMES3 else "")
               + " (Super Bonbon et pension non concernés)")
    return True

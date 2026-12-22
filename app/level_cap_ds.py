import hashlib
import re
import struct

import nds_rebuild as N

DP = [[246], [315], [317], [316], [318], [250], [319], [320], [261, 262, 263, 264, 267]]
PLATINUM = [[246], [315], [318], [317], [316], [250], [319], [320], [261, 262, 263, 264, 267]]
HGSS = [[20], [21], [30], [31], [34], [33], [32], [35], [245, 247, 418, 246, 244, 255],
        [258], [254], [256], [257], [253], [259], [261], [260]]
UNOVA = [[11, 12, 13], [21], [22], [23], [24], [25], [131]]
UNOVA_END = [228, 229, 230, 231, 586, 587, 232]
UNOVA2 = [[156], [157], [154], [153], [158], [155], [159], [160], [38, 39, 40, 41, 341]]
STEPS = {
    "POKEMON D": DP, "POKEMON P": DP, "POKEMON PL": PLATINUM, "POKEMON HG": HGSS, "POKEMON SS": HGSS,
    "POKEMON B": UNOVA + [[133], UNOVA_END], "POKEMON W": UNOVA + [[132], UNOVA_END],
    "POKEMON B2": UNOVA2, "POKEMON W2": UNOVA2,
}

MAGIC = b"PKLCAP1\0"
FAIL = "Level cap : NON appliqué ({})"
OVERLAYS = {"POKEMON D": 11, "POKEMON P": 11, "POKEMON PL": 16, "POKEMON HG": 12, "POKEMON SS": 12,
            "POKEMON B": 93, "POKEMON W": 93, "POKEMON B2": 167, "POKEMON W2": 167}
GEN5 = ("POKEMON B", "POKEMON W", "POKEMON B2", "POKEMON W2")
JOHTO = ("POKEMON HG", "POKEMON SS")
BL = rb"(.[\xf0-\xf7].[\xf8-\xff])"
GROW = 0x100
BIG_OVERLAY = 0x28000

EXP4 = re.compile(rb"\x30\x1c\x08\x21\x00\x22" + BL + rb"(.)\x90\x30\x1c" + BL
                  + rb"\2\x99\x08\x1a\xe0\x63\2\x99(.)\x98\x0a\x18\2\x92", re.S)
BADGES4 = re.compile(BL + rb"\x08\x28.\xdb.\xb0\x00\x20\xf8\xbd(?:\x38\x1c|.\x98)\x0a[\x20-\x27]" + BL, re.S)
TRAINER4 = re.compile(rb"\x00\x21" + BL + rb"(?:.\x90|\x07\x1c)\x84\x20", re.S)
BASE_EXP4 = re.compile(rb"\x38\xb5\x05\x1c\x05\x21\x00\x22" + BL + rb"\x04\x1c\x28\x1c[\xa0\xa1]\x21\x00\x22" + BL
                       + rb"\x01\x1c\x20\x1c" + BL + rb"\x38\xbd", re.S)
COUNT4 = bytes.fromhex("837e0022002b06d00120191c0142")
COUNT4_JOHTO = bytes.fromhex("18b4847e0023002c06d00121221c0a42")
CLEARED4 = bytes.fromhex("407fc007c00f7047")
CODE4 = bytes.fromhex(
    "f0b5051c00f0fcff061c2068002100f0f7ff071c00f0f4ff082800d9082000490c5c082803d1787fc00700d06424"
    "281c0521002200f0e4ff211c00f0e1ff801b00d200200599814200d90590301cf0bd")

START5 = (bytes.fromhex("00904068019102921d1c"), bytes.fromhex("00900191101c02921d1c"))
END5 = re.compile(rb"(.)\x98\x00\x24\x00\x28.\xd9\x0c\x27\x26\x1c\x7e\x43\xa8\x59\x00\x28.\xd0\x21\x06\x01\x98"
                  rb"\x09\x0e" + BL + rb"\x02\x99\xaa\x19" + BL + rb"\x60\x1c\x00\x04\x04\x0c\1\x98\x84\x42.\xd3"
                  rb"((.)\xb0([\xf0\xf8])\xbd)", re.S)
BADGES5 = re.compile(rb"\x68\x68" + BL + rb"\x06\x1c\x08\x2e.\xd2\x38\x1c\x0f\x21" + BL
                     + rb"\x00\x04\x04\x0c\x71\x1c\x0a\x20\x48\x43", re.S)
LEVEL5 = re.compile(rb"\xf8\xb5\x88\xb0\x05\x1c\x14\x1c\x2a\x7e\x0e\x1c\x64\x2a.\xd3..\xa8\x68\x31\x68\x52\x1c"
                    rb"\x47\x18(.)\x49\x07\x90\x12\x04\xa8\x89\x69\x5c\x12\x0c" + BL + rb"\x87\x42", re.S)
MEMBER5 = bytes.fromhex("027e914202d28900405870470020")
CODE5 = bytes.fromhex(
    "00984068046800f0fbff082800d9082000490f5c082809d1803421680868004a904203d10879c00700d06427002409988442"
    "15d20198211c00f0e2ff061cb0890049715c3a1c00f0dbffb168401a00d200202968814200d928600c350134e6e70db0f0bd")
DEX_MAGIC = 0xBEEFCAFE


def _pad(text):
    raw = text + b"\0"
    return raw + b"\0" * (-len(raw) % 4)


NAMES5 = {
    "BW": (b"btl_server.c", b"btl_server_flow.c", b"", b"btl_client.c", b"btl_net.c", b"btl_pokeparam.c", b"",
           b"btl_calc.c", b"btlv_core.c", b"btlv_scu.c", b"btl_rec.c", b"btl_adapter.c", b"btl_field.c"),
    "B2W2": (b"btl_main.c", b"btl_server.c", b"btl_server_flow.c", b"", b"que->writePtr < BTL_SERVER_CMD_QUE_SIZE",
             b"que->writePtr < (BTL_SERVER_CMD_QUE_SIZE-1)", b"que->writePtr < (BTL_SERVER_CMD_QUE_SIZE-2)",
             b"que->writePtr < (BTL_SERVER_CMD_QUE_SIZE-3)", b"btl_client.c", b"btl_net.c", b"btl_pokeparam.c", b"",
             b"0", b"btl_calc.c", b"btlv_core.c", b"btlv_scu.c", b"btl_rec.c", b"btl_adapter.c", b"btl_field.c",
             b"pokewood_cutin.c"),
}
KEPT5 = b"btlv_core.c"


class CapError(Exception):
    pass


def _one(rx, data, what):
    hits = list(rx.finditer(data))
    if len(hits) != 1:
        raise CapError(f"{what} : {len(hits)} trouvé(s) au lieu de 1")
    return hits[0]


def _bl_target(raw, at):
    hi, lo = struct.unpack("<HH", raw)
    off = (hi & 0x7FF) << 12 | (lo & 0x7FF) << 1
    return at + 4 + (off - 0x800000 if off & 0x400000 else off)


def _bl(at, target):
    off = target - at - 4
    if not -0x400000 <= off < 0x400000 or off & 1:
        raise CapError("appel hors de portée")
    return struct.pack("<HH", 0xF000 | off >> 12 & 0x7FF, 0xF800 | off >> 1 & 0x7FF)


def _call(match, group, base):
    return _bl_target(match.group(group), base + match.start(group))


def _literal(at, target):
    off = target - (at + 4 & ~3)
    if not 0 <= off <= 1020 or off & 3:
        raise CapError("constante hors de portée")
    return off // 4


def _expect(data, base, address, wanted, what):
    o = address - base
    if o < 0 or data[o:o + len(wanted)] != wanted:
        raise CapError(f"{what} : code inattendu")


def _overlay_entry(rom, number):
    table, size = struct.unpack_from("<II", rom, 0x50)
    if not 0 <= number < size // 32:
        raise CapError("overlay absent")
    return table + 32 * number, struct.unpack_from("<8I", rom, table + 32 * number)


def _battle_overlay(rom, game_key, rx):
    known = OVERLAYS[game_key]
    count = struct.unpack_from("<I", rom, 0x54)[0] // 32
    for number in [known] + [n for n in range(count) if n != known]:
        if number >= count:
            continue
        found = _overlay_entry(rom, number)
        if number != known and found[1][2] < BIG_OVERLAY:
            continue
        try:
            body = N.overlay_read(rom, number)
        except (IndexError, struct.error):
            continue
        if rx.search(body):
            if found[1][0] != number or found[1][2] != len(body):
                raise CapError("table des overlays inattendue")
            return number, found[1], body
    raise CapError("code du gain d'expérience introuvable")


def _width(caps):
    return len(caps) + 3 & ~3


def _table(caps):
    return bytes(caps).ljust(_width(caps), b"\0")


def _meta(source):
    return MAGIC + struct.pack("<III", *source[:3]) + source[3]


def _plan4(body, base, end_ram, a9, load, caps, source, johto):
    if end_ram != base + len(body):
        raise CapError("overlay de combat inattendu")
    hit = _one(EXP4, body, "gain d'expérience")
    if hit.start() % 2:
        raise CapError("gain d'expérience : code inattendu")
    get_data, base_exp = _call(hit, 1, base), _call(hit, 3, base)
    frame = hit.group(4)[0]
    form = BASE_EXP4.match(a9, base_exp - load)
    if not form or _call(form, 1, load) != get_data or _call(form, 2, load) != get_data:
        raise CapError("table d'expérience : code inattendu")
    exp_at = _call(form, 3, load)
    hit_badges = _one(BADGES4, body, "badges")
    count = _call(hit_badges, 1, base)
    if _call(hit_badges, 2, base) != count:
        raise CapError("badges : code inattendu")
    _expect(a9, load, count, COUNT4_JOHTO if johto else COUNT4, "badges")
    before = max(0, hit_badges.start() - 0x100)
    trainer = _call(_one(TRAINER4, body[before:hit_badges.start()], "dresseur"), 1, base + before)
    near = a9[count - load:count - load + 0x200]
    champion = not johto and near.count(CLEARED4) == 1
    words = [i for i in range(0, len(a9) - 3, 4) if a9[i:i + 4] == struct.pack("<I", end_ram)]
    if len(words) != 1:
        raise CapError(f"début de la mémoire libre : {len(words)} trouvé(s) au lieu de 1")
    code = bytearray(CODE4)
    top = len(caps) - 1
    code[0x18] = code[0x1C] = top
    code[0x22] = 8 if champion else 0xFF
    code[0x44] = code[0x4A] = frame + 5
    for at, target in ((0x04, get_data), (0x0E, trainer), (0x14, count), (0x34, get_data), (0x3A, exp_at)):
        code[at:at + 4] = _bl(end_ram + at, target)
    table_at = end_ram + len(code) + 4
    code[0x1E] = _literal(end_ram + 0x1E, end_ram + len(code))
    code += struct.pack("<I", table_at) + _table(caps) + _meta(source)
    new = bytearray(body + bytes(code).ljust(GROW, b"\0"))
    site = hit.start(1)
    new[site:site + 4] = _bl(base + site, end_ram)
    return bytes(new), (words[0], struct.pack("<I", end_ram + GROW)), champion


def _plan5(body, base, caps, source, family):
    hit = _one(END5, body, "gain d'expérience")
    begin = max(body.rfind(start, 0, hit.start()) for start in START5)
    if begin < 4 or hit.start() - begin > 0x400 or body[begin - 4:begin - 2] != hit.group(6) + b"\xb5" \
            or body[begin - 2] != hit.group(5)[0] | 0x80:
        raise CapError("gain d'expérience : code inattendu")
    member = _call(hit, 2, base)
    _expect(body, base, member, MEMBER5, "équipe")
    hit_badges = _one(BADGES5, body, "badges")
    badges = _call(hit_badges, 1, base)
    o = badges - base
    if o < 0 or body[o:o + 2] != b"\0\x68" or body[o + 3:o + 8] != b"\x30\0\x78\x70\x47" or body[o + 2] < 0x18:
        raise CapError("badges : code inattendu")
    dex = body[o + 2] - 0x18
    hit_level = _one(LEVEL5, body, "table d'expérience")
    exp_at = _call(hit_level, 2, base)
    at = hit_level.start(1)
    form_at = (at + 4 & ~3) + 4 * hit_level.group(1)[0]
    form = struct.unpack_from("<I", body, form_at)[0]
    if form > 0x400:
        raise CapError("table d'expérience : code inattendu")
    names = NAMES5[family]
    block = b"".join(map(_pad, names))
    if body.count(block) != 1:
        raise CapError("place libre introuvable")
    first = body.find(block)
    kept = first + block.find(KEPT5 + b"\0")
    second, last = kept + len(KEPT5) + 1, first + len(block)
    if first % 4 or kept - first < len(CODE5) or last - second < 12 + _width(caps) + 28:
        raise CapError("place libre insuffisante")
    new = bytearray(body)
    refs = 0
    spare = struct.pack("<I", base + kept + 5)
    for p in range(0, len(body) - 3, 4):
        target = struct.unpack_from("<I", body, p)[0] - base
        if first <= target < last and not kept <= target < second:
            if not any(body[q + 1] >> 3 == 9 and (q + 4 & ~3) + 4 * body[q] == p for q in range(max(0, p - 1024), p, 2)):
                raise CapError("place libre utilisée autrement que prévu")
            new[p:p + 4] = spare
            refs += 1
    if refs < len(names) - 1:
        raise CapError("place libre inattendue")
    here = base + first
    lits = base + second
    code = bytearray(CODE5)
    code[0x0A] = code[0x0E] = code[0x14] = len(caps) - 1
    code[0x18], code[0x2E], code[0x60] = dex, hit.group(1)[0], hit.group(5)[0]
    code[0x62] = hit.group(6)[0]
    for off, target in ((0x06, badges), (0x38, member), (0x46, exp_at)):
        code[off:off + 4] = _bl(here + off, target)
    for i, off in enumerate((0x10, 0x1E, 0x40)):
        code[off] = _literal(here + off, lits + 4 * i)
    data = struct.pack("<III", lits + 12, DEX_MAGIC, form) + _table(caps) + _meta(source)
    new[first:kept] = bytes(code).ljust(kept - first, b"\0")
    new[second:last] = data.ljust(last - second, b"\0")
    site = hit.start(4)
    new[site:site + 4] = _bl(base + site, here)
    return bytes(new)


def _find_meta(body):
    at = body.find(MAGIC)
    if at < 0:
        return None
    start, end, flags = struct.unpack_from("<III", body, at + 8)
    return at, (start, end, flags, bytes(body[at + 20:at + 28]))


def _digest(data):
    return hashlib.blake2s(bytes(data), digest_size=8).digest()


def _store_arm9(rom, offset, value):
    off, _, load, size = struct.unpack_from("<IIII", rom, 0x20)
    a9, mp = N.arm9_read(rom)
    end = struct.unpack_from("<I", a9, mp + 0x14)[0]
    if end:
        raw = N.patch_compressed(bytes(rom[off:off + end - load]), offset, value)
        if raw is not None:
            rom[off:off + len(raw)] = raw
            return
    N.code_set_bytes(rom, None, offset, value)


def _blank(rom, start, end):
    return bytes(rom[start:end]).count(b"\xFF") == max(0, min(end, len(rom)) - start)


def _slot(rom, values, size, reserved=0):
    fat = N._fat(rom)[1]
    start, end = fat[values[6]]
    limit = min([s for s, e in fat if s >= end and e > s] + [N._content_end(rom)])
    if start + size <= limit:
        return start
    at = (max(N._content_end(rom), reserved) + 0x1FF) & ~0x1FF
    if at + size > 0x20000000 or not _blank(rom, at, len(rom)):
        raise CapError("place insuffisante dans la ROM")
    return at


def _pack(rom, body, values, reserved=0):
    data = N.blz_compress(body) if values[7] >> 24 & 1 else body
    if data is None:
        raise CapError("compression impossible")
    return data, _slot(rom, values, len(data), reserved)


def _backup_place(rom, size):
    at = (N._content_end(rom) + 0x1FF) & ~0x1FF
    return at if at + size <= len(rom) and _blank(rom, at, len(rom)) else 0


def _claim(rom, end):
    if end > struct.unpack_from("<I", rom, 0x80)[0]:
        struct.pack_into("<I", rom, 0x80, end)
        struct.pack_into("<H", rom, 0x15E, N.crc16(rom[:0x15E]))
    N.keep_readable(rom, end)


def _store_overlay(rom, number, data, at, grow):
    entry, values = _overlay_entry(rom, number)
    fat = struct.unpack_from("<I", rom, 0x48)[0] + 8 * values[6]
    start, end = struct.unpack_from("<II", rom, fat)
    total = len(rom)
    while total < at + len(data):
        total *= 2
    rom.extend(b"\xFF" * (total - len(rom)))
    rom[start:end] = b"\xFF" * (end - start)
    rom[at:at + len(data)] = data
    struct.pack_into("<II", rom, fat, at, at + len(data))
    struct.pack_into("<I", rom, entry + 8, values[2] + grow)
    if values[7] >> 24 & 1:
        struct.pack_into("<I", rom, entry + 28, values[7] & 0xFF000000 | len(data))
    _claim(rom, at + len(data))


def _build(rom, game_key, caps, body, entry, source):
    if game_key in GEN5:
        return _plan5(body, entry[1], caps, source, "B2W2" if game_key.endswith("2") else "BW"), None, True
    a9, _ = N.arm9_read(rom)
    load = struct.unpack_from("<I", rom, 0x28)[0]
    return _plan4(body, entry[1], entry[1] + entry[2] + entry[3], a9, load, caps, source, game_key in JOHTO)


def _label(game_key, caps, champion):
    text = "Level cap : " + ", ".join(f"{k} badge{'s' * (k > 1)} = N.{c}" for k, c in enumerate(caps))
    if game_key in JOHTO:
        return text
    if not champion:
        return text + " (reste au dernier plafond après le titre de Maître)"
    return text + (" ; plus de plafond avec le Pokédex National" if game_key in GEN5 else
                   " ; plus de plafond après le titre de Maître")


def _valid(game_key, caps):
    return (isinstance(caps, (list, tuple)) and len(caps) == len(STEPS[game_key])
            and all(type(c) is int and 1 <= c <= 100 for c in caps))


def patch(rom, game_key, caps, log):
    try:
        if game_key not in STEPS:
            raise CapError("jeu non pris en charge")
        if not _valid(game_key, caps):
            raise CapError(f"plafonds invalides : {len(STEPS[game_key])} niveaux de 1 à 100 attendus")
        if bytes(rom[:12]).rstrip(b"\0 ") != game_key.encode():
            raise CapError("la ROM ne correspond pas au jeu")
        number, entry, body = _battle_overlay(rom, game_key, EXP4_OR_DONE if game_key not in GEN5 else END5_OR_DONE)
        done = _find_meta(body)
        if done:
            at = done[0]
            champion = game_key in GEN5 or body[at - _width(caps) - 4 - len(CODE4) + 0x22] == 8
            body = body[:at - _width(caps)] + _table(caps) + body[at:]
            _store_overlay(rom, number, *_pack(rom, body, entry, done[1][1]), 0)
            log.append(_label(game_key, caps, champion) + " (mis à jour)")
            return True
        start, end = N._fat(rom)[1][entry[6]]
        before = bytes(rom[start:end])
        backup = _backup_place(rom, len(before)) if game_key in GEN5 else 0
        source = (backup, backup and backup + len(before), entry[7], _digest(before))
        body, word, champion = _build(rom, game_key, caps, body, entry, source)
        data, at = _pack(rom, body, entry, source[1])
        if word:
            _store_arm9(rom, *word)
            at = _slot(rom, entry, len(data))
        _store_overlay(rom, number, data, at, GROW if word else 0)
        if backup:
            rom[backup:backup + len(before)] = before
            _claim(rom, source[1])
    except (CapError, ValueError, KeyError, IndexError, struct.error) as error:
        log.append(FAIL.format(error))
        return False
    log.append(_label(game_key, caps, champion))
    return True


EXP4_OR_DONE = re.compile(EXP4.pattern + b"|" + re.escape(MAGIC), re.S)
END5_OR_DONE = re.compile(END5.pattern + b"|" + re.escape(MAGIC), re.S)


def original_overlay(rom, game_key):
    try:
        if game_key not in GEN5:
            return None
        number = OVERLAYS[game_key]
        entry_at, entry = _overlay_entry(rom, number)
        body = N.overlay_read(rom, number)
        done = _find_meta(body)
        if not done:
            return None
        at, source = done
        start, end, flags, digest = source
        raw = bytes(rom[start:end])
        if not raw or len(raw) > 0x200000 or _digest(raw) != digest:
            return None
        before = N.blz_decompress(raw) if flags >> 24 & 1 else raw
        width = _width(STEPS[game_key])
        caps = list(body[at - width:at - width + len(STEPS[game_key])])
        if not _valid(game_key, caps) or _build(rom, game_key, caps, before, entry, source)[0] != body:
            return None
        return {"number": number, "file": entry[6], "data": raw,
                "entry": bytes(rom[entry_at:entry_at + 28]) + struct.pack("<I", flags)}
    except (CapError, ValueError, KeyError, IndexError, TypeError, struct.error):
        return None

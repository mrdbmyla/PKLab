import re
import struct

import nds_rebuild as N
from level_cap_ds import CapError, _bl, _bl_target

GEN4 = ("POKEMON D", "POKEMON P", "POKEMON PL", "POKEMON HG", "POKEMON SS")
GEN5 = ("POKEMON B", "POKEMON W", "POKEMON B2", "POKEMON W2")
MAGIC = b"PKLNAT1\0"
FAIL = "Natures et talents : NON appliqués ({})"
DONE = "Natures et talents des dresseurs : choisis selon le set de chaque Pokémon"

BL = rb"(.[\xf0-\xf7].[\xf8-\xff])"
CREATE4 = re.compile(rb"\xff\x21....\x03\x1c\x01\x20\x00\x90\x1b\x06\x01[\x96\x97]\x02\x20\x02\x90\x00\x20\x03\x90"
                     rb".{6,10}\x1b\x0e" + BL, re.S)
CODE4 = bytes.fromhex(
    "3bb5140a22d01206120e0798610903d04008400001390843e406e40e15d0013c40004008011c1925ad06a94200d3491b"
    "6d08192df9d2a14207d001252d02401906311929f7d31939f5e70790014c05943bbd")

FINISH5 = re.compile(rb".\x88.\x78.\x98\x21\x1c" + BL, re.S)
NATURE5 = re.compile(rb"\x28\x1c\x00\x21\x00\x22" + BL + rb"\x00\x12\x19\x21....\x09\x06\x28\x1c\x09\x0e" + BL, re.S)
GENDER5 = bytes.fromhex("f8b51d1c0f23161c1e40f02313401c11002a24d006aa128800040904000c090c")
GENDER5_NEW = GENDER5[:-6] + bytes.fromhex("0906000c090e")
CODE5 = bytes.fromhex("0eb51206120e00f000f807bc090a02d0013900f000f800bd")

SECURE = 0x800
SERVICE = re.compile(rb".\xdf(?:\x08\x1c)?\x70\x47", re.S)
MARGIN = 16
COOP_FILLER = {
    b"IREF": bytes.fromhex("74e573d07997eae87f88a1616204b7dd9fc7f7982d0d9e17ecea1cbd86e813a8"),
    b"IRDF": bytes.fromhex("139148e9a900bc18e948df004cf74c41e2fb94d7ca19881f9c2bd6dd219a4a29"),
}


def write(member, offset, game_key, nature, ability):
    gen5 = game_key in GEN5
    if not gen5 and game_key not in GEN4:
        raise ValueError("jeu non pris en charge")
    if nature is not None and (type(nature) is not int or not 0 <= nature < 25):
        raise ValueError("nature invalide")
    if ability is not None and (type(ability) is not int or not 0 <= ability < (3 if gen5 else 2)):
        raise ValueError("talent invalide")
    if offset < 0 or offset + (8 if gen5 else 6) > len(member):
        raise ValueError("entrée de dresseur invalide")
    kind = 0 if nature is None else nature + 1
    if gen5:
        member[offset + 7] = kind
        if ability is not None:
            member[offset + 1] = member[offset + 1] & 0x0F | ability + 1 << 4
    else:
        member[offset + 3] = kind | (0 if ability is None else ability + 1) << 5


def _calls(code, load):
    for at in range(0, len(code) - 3, 2):
        if code[at + 1] >> 3 == 0x1E and code[at + 3] >> 3 in (0x1D, 0x1F):
            yield _bl_target(code[at:at + 4], load + at) & ~1


def _place(code, load, size):
    marks = [(m.start(), m.end()) for m in SERVICE.finditer(code[:SECURE])]
    gaps = [(right[0] - left[1], left[1], right[0]) for left, right in zip(marks, marks[1:])]
    if len(gaps) < 8:
        raise CapError("place libre introuvable")
    used = {target - load for target in _calls(code, load) if 0 <= target - load < SECURE}
    for _, start, end in sorted(gaps, reverse=True):
        start = start + 3 & ~3
        if start + size + MARGIN > end:
            break
        if not any(start - 4 <= target < start + size for target in used):
            return start
    raise CapError("place libre insuffisante")


def _sites(rx, code, load, span):
    hits = list(rx.finditer(code))
    if len(hits) != 4 or hits[-1].start() - hits[0].start() > span or any(m.start(1) % 2 for m in hits):
        raise CapError(f"création des équipes : {len(hits)} trouvé(s) au lieu de 4")
    targets = {_bl_target(m.group(1), load + m.start(1)) for m in hits}
    if len(targets) != 1:
        raise CapError("création des équipes : code inattendu")
    return [m.start(1) for m in hits], targets.pop()


def _edits4(code, load):
    sites, create = _sites(CREATE4, code, load, 0x600)
    body = CODE4.ljust(len(CODE4) + 3 & ~3, b"\0") + struct.pack("<I", create | 1) + MAGIC
    return sites, body, []


def _edits5(code, load):
    sites, finish = _sites(FINISH5, code, load, 0x600)
    ends = list(NATURE5.finditer(code))
    if len(ends) != 1 or not 0 <= load + ends[0].start() - finish < 0x180:
        raise CapError("nature : code inattendu")
    if code.count(GENDER5) != 1:
        raise CapError("forme : code inattendu")
    nature = _bl_target(ends[0].group(2), load + ends[0].start(2))
    return sites, (finish, nature), [(code.find(GENDER5), GENDER5_NEW)]


def _edits(code, load, gen5):
    sites, body, edits = (_edits5 if gen5 else _edits4)(code, load)
    at = _place(code, load, len(CODE5) + len(MAGIC) if gen5 else len(body))
    if gen5:
        finish, nature = body
        body = bytearray(CODE5 + MAGIC)
        body[6:10] = _bl(load + at + 6, finish)
        body[18:22] = _bl(load + at + 18, nature)
    return [(at, bytes(body))] + edits + [(site, _bl(load + site, load + at)) for site in sites]


def _apply(code, edits):
    out = bytearray(code)
    for at, data in edits:
        out[at:at + len(data)] = data
    return bytes(out)


def _installed(code, load, gen5):
    at = code.find(MAGIC)
    if at < 0:
        return False
    start = at - (len(CODE5) if gen5 else (len(CODE4) + 3 & ~3) + 4)
    if code.count(MAGIC) != 1 or start < 0 or _sites(FINISH5 if gen5 else CREATE4, code, load, 0x600)[1] != load + start:
        raise CapError("code déjà modifié autrement")
    return True


def _store(rom, code, module, edits):
    offset, _, load, size = struct.unpack_from("<4I", rom, 0x20)
    end = struct.unpack_from("<I", code, module + 0x14)[0]
    if not end:
        rom[offset:offset + size] = _apply(code, edits)
        return
    raw = bytes(rom[offset:offset + end - load])
    for at, data in edits:
        raw = N.patch_compressed(raw, at, data)
        if raw is None:
            N.arm9_write(rom, _apply(code, edits), module)
            return
    rom[offset:offset + len(raw)] = raw


def patch(rom, game_key, log):
    try:
        gen5 = game_key in GEN5
        if not gen5 and game_key not in GEN4:
            raise CapError("jeu non pris en charge")
        if bytes(rom[:12]).rstrip(b"\0 ") != game_key.encode():
            raise CapError("la ROM ne correspond pas au jeu")
        code, module = N.arm9_read(rom)
        load = struct.unpack_from("<I", rom, 0x28)[0]
        if not _installed(code, load, gen5):
            _store(rom, code, module, _edits(code, load, gen5))
    except (CapError, ValueError, KeyError, IndexError, struct.error) as error:
        log.append(FAIL.format(error))
        return False
    log.append(DONE)
    return True


def original_arm9(code, load, rom_code):
    code = bytes(code)
    filler = COOP_FILLER.get(bytes(rom_code))
    at = code.find(MAGIC) - len(CODE5)
    if not filler or at < 0:
        return code
    try:
        sites, _ = _sites(FINISH5, code, load, 0x600)
        finish = _bl_target(code[at + 6:at + 10], load + at + 6)
        before = _apply(code, [(at, filler), (code.find(GENDER5_NEW), GENDER5)]
                        + [(site, _bl(load + site, finish)) for site in sites])
        return before if _apply(before, _edits(before, load, True)) == code else code
    except (CapError, IndexError, struct.error):
        return code

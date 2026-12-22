import re
import struct

import level_cap_gb as L

OFFSET = 3
MAGIC = b"PKLNATUR"
SITE = rb"(?P<reg>[\x21\x29])\x88\x48\x01\x40\x1a\xff\x21(?P<div>.[\xf0-\xf7].[\xf8-\xff])\x00\x06\x06\x0e"
PID = rb"\x82\x44(?:\x2c\x19|\x43\x46\xdc\x19|\x2d\x19|\x43\x46\xdd\x19)$"
CALL = rb"\x00\x47\xc0\x46\x08\x47\xc0\x46\x10\x47\xc0\x46(\x18\x47)\xc0\x46"

HOOK = [
    0xB530, 0x1C04, 0x78E5, 0x2D00, (0xD000, "iv"),
    0x0969, 0x2900, (0xD000, "nature"), 0x2902, (0xD800, "nature"), 0x3901,
    0x4650, 0x0840, 0x0040, 0x4308, 0x4682,
    "nature", 0x201F, 0x4005, (0xD000, "iv"), 0x3D01, 0x2D18, (0xD800, "iv"),
    0x4650, 0x2119, 0xDF06, 0x1A68, 0x3019, 0x2115, 0x4348, 0x2119, 0xDF06, 0x0209, 0x448A,
    "iv", 0x8820, 0x0141, 0x1A08, 0x21FF, 0xDF06, 0x0600, 0x0E06,
    0xBC30, 0xBC02, 0x4708]


def mark(nature=None, ability=None):
    if nature is not None and (isinstance(nature, bool) or nature not in range(25)):
        raise ValueError("nature hors de 0 à 24")
    if ability is not None and (isinstance(ability, bool) or ability not in (0, 1)):
        raise ValueError("talent hors de 0 à 1")
    return (0 if nature is None else nature + 1) | (0 if ability is None else ability + 1) << 5


def _bl(at, to):
    d = to - at - 4
    if not -0x400000 <= d < 0x400000:
        raise L._Refus("appel trop lointain")
    return struct.pack("<HH", 0xF000 | d >> 12 & 0x7FF, 0xF800 | d >> 1 & 0x7FF)


def _call(site, reg, via, hook):
    literal = struct.pack("<I", L.GBA + hook | 1)
    head = bytes([reg - 0x21 + 0x20, 0x1C, (site % 4 == 0) + 1, 0x4B]) + _bl(site + 4, via) + b"\x02\xe0"
    return head + (literal + b"\xc0\x46" if site % 4 else b"\xc0\x46" + literal)


def _edits(r):
    hits = [m.start() for m in re.finditer(re.escape(MAGIC), r)]
    if hits:
        if len(hits) != 1 or r.count(struct.pack("<I", L.GBA + hits[0] + len(MAGIC) | 1), 0, 0x100000) != 4:
            raise L._Refus("ancien patch illisible")
        return []
    sites = [m for m in re.finditer(SITE, r[:0x100000], re.S) if re.search(PID, r[max(0, m.start() - 6):m.start()], re.S)]
    if len(sites) != 4 or [m["reg"][0] for m in sites] != [0x21, 0x21, 0x29, 0x29] \
            or sites[-1].start() - sites[0].start() > 0x400:
        raise L._Refus(f"création des équipes introuvable : {len(sites)} au lieu de 4")
    div = {L._bl(r, m.start("div")) for m in sites}
    if len(div) != 1:
        raise L._Refus("création des équipes inattendue")
    div = div.pop()
    via = L._once(CALL, r, "appel indirect", max(0, div - 0x1000), max(0, div + 0x1000)).start(1)
    code = MAGIC + L._asm3(HOOK, {})
    size, start = max(((t.end() - t.start(), t.start()) for t in re.finditer(rb"\xff{4096,}", r)), default=(0, 0))
    at = (start + 0x1000 + 3) & ~3
    if at + len(code) + 0x100 > start + size:
        raise L._Refus("pas de place libre dans la ROM")
    return [(at, code)] + [(m.start(), _call(m.start(), m["reg"][0], via, at + len(MAGIC))) for m in sites]


def patch(rom, game, log):
    try:
        if game not in L.GAMES3:
            raise L._Refus(f"jeu non géré : {game}")
        if bytes(rom[0xA0:0xAC]) != L.TITLES[game]:
            raise L._Refus("la ROM n'est pas celle du jeu annoncé")
        edits = _edits(bytes(rom))
    except (L._Refus, struct.error, IndexError) as e:
        log.append(f"Natures et talents : NON appliqués ({e or 'ROM illisible'})")
        return False
    for at, data in edits:
        rom[at:at + len(data)] = data
    log.append("Natures et talents des dresseurs : choisis selon le set de chaque Pokémon")
    return True

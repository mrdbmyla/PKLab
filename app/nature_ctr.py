import struct

BASE = 0x100000
TEXT_END = {"XY": 0x43C000, "ORAS": 0x47A000}
NATIVE = ("SM", "USUM")
NOP = 0xE1A00000
AND_LEVEL, AND_FORM = 0xE20220FF, 0xE20110FF
ENTRY = (0xE92D4FFF, 0xE24DD04C, 0xE28D0038, 0xE1A06003, 0xE1A07002)
DRAW = (0xE1A00424, 0xE3E03018, 0xE082C092, 0xE1A021A2, 0xE0200392)
STORE = (0xE1CD02B0, 0xE1A00C0A, 0xE1B00E20, 0x0A00000C, 0xE3500001, 0x05CD8022, 0x0A00000C, 0xE3500002, 0x05CD9022,
         0x0A000009, 0xE3500003, 0x05CD1022, 0x0A000006, 0xE3A02000, 0xE1A01002, 0xE1A00002, NOP)
TAIL = (0xE1A00784, 0xE1A00FA0, 0xE5CD0022)
PATCHED = (0xE5DD2055, 0xE2422001, 0xE3520019, 0x31A00002, 0xE1CD02B0, 0xE1A00C0A, 0xE1B00E20, 0x0A000008, 0xE3500003,
           0x8A000006, 0xE2400001, 0xE5CD0022, 0xEA000006, NOP, NOP, NOP, NOP)


class NatureError(ValueError):
    pass


def _pack(words):
    return struct.pack(f"<{len(words)}I", *words)


def _check(nature, ability):
    if nature is not None and (type(nature) is not int or not 0 <= nature < 25):
        raise ValueError("nature entre 0 et 24")
    if ability is not None and (type(ability) is not int or not 0 <= ability <= 2):
        raise ValueError("talent 0, 1 ou 2 (caché)")


def write6(entry, offset, nature, ability):
    _check(nature, ability)
    if nature is not None:
        entry[offset + 3] = nature + 1
    if ability is not None:
        entry[offset + 1] = entry[offset + 1] & 0x0F | (ability + 1) << 4


def write7(entry, offset, nature, ability):
    _check(nature, ability)
    if nature is not None:
        entry[offset + 1] = nature
    if ability is not None:
        entry[offset] = entry[offset] & 0x0F | (ability + 1) << 4


def read6(entry, offset):
    nature, ability = entry[offset + 3], entry[offset + 1] >> 4
    return nature - 1 if 0 < nature <= 25 else None, ability - 1 if 0 < ability <= 3 else None


def level6(entry, offset):
    return entry[offset + 2]


def _find(code, words, end, what):
    data, hits, at = _pack(words), [], -1
    while (at := code.find(data, at + 1, end)) >= 0:
        if not at % 4:
            hits.append(at)
    if len(hits) != 1:
        raise NatureError(f"{what} {'introuvable' if not hits else 'ambigu'}")
    return hits[0]


def _calls(code, target, end):
    out = []
    for i, (w,) in enumerate(struct.iter_unpack("<I", code[:end])):
        if w >> 24 == 0xEB:
            d = w & 0xFFFFFF
            if i * 4 + 8 + ((d - (1 << 24) if d & 0x800000 else d) << 2) == target:
                out.append(i * 4)
    return out


def _records(code, end):
    if len(code) < end:
        raise NatureError("code du jeu trop court")
    draw = _find(code, DRAW + STORE + TAIL, end, "tirage de la nature")
    entry = _find(code, ENTRY, end, "création du Pokémon")
    if not 0 < draw - entry < 0x400:
        raise NatureError("création du Pokémon inattendue")
    calls = _calls(code, entry, end)
    if len(calls) != 4:
        raise NatureError("lecture des équipes inattendue")
    out = []
    for at in calls:
        before = struct.unpack_from("<8I", code, at - 32)
        if before[6:] != (AND_LEVEL, AND_FORM) or not any(w & 0xFFF0FFFF == 0xE1D020B2 for w in before[:6]):
            raise NatureError("lecture du niveau inattendue")
        out.append((at - 8, _pack((NOP,))))
    out.append((entry + 16, _pack((0xE20270FF,))))
    out.append((draw + 4 * len(DRAW), _pack(PATCHED)))
    return sorted(out)


def patch(code, family, log):
    if family in NATIVE:
        log.append("Natures et talents des dresseurs : choisis selon le set de chaque Pokémon")
        return []
    try:
        if family not in TEXT_END:
            raise NatureError("jeu non pris en charge")
        out = _records(bytes(code), TEXT_END[family])
    except (NatureError, struct.error) as e:
        log.append(f"Natures et talents : NON appliqués ({e})")
        return []
    log.append("Natures et talents des dresseurs : choisis selon le set de chaque Pokémon")
    return out

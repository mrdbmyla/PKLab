import os
import struct

import save_editor as SE
import save_gen2 as G2
import save_gen6 as G6
import save_gen7 as G7
import save_repair as R

MAX_SIZE = 8 << 20
CTR_SIZES = tuple(G6.FAMILIES) + tuple(G7.FAMILIES)
FILL_SIZES = (G2.SAVE_SIZE, 0x20000, 0x80000)
GOOD = ("ok", "secours")

DSV_TEXT = b"|<--Snip above here to create a raw sav by excluding this DeSmuME savedata footer:"
DSV_COOKIE = b"|-DESMUME SAVE-|"
DUC_MAGIC = b"ARDS000000000001"
SPS_MAGIC = struct.pack("<I", 13) + b"SharkPortSave" + struct.pack("<I", 0x000F0000)
GSV_MAGIC = b"ADVSAVEG"
GSV_FOOTER = b"xV4\x12"
NOCASH_MAGIC = b"NocashGbaBackupMediaSavDataFile"

NORMAL = "La taille de ce fichier est normale."
NORMAL_UNKNOWN = "La taille de ce fichier est normale, mais aucune partie n'est reconnue."
TOO_LONG = "Ce fichier est trop long : le surplus est vide et peut être retiré."
TOO_SHORT = "Ce fichier est trop court, mais il contient une partie complète : il peut être complété."
FORMATS = {
    "dsv": "Ce fichier vient de l'émulateur DeSmuME : il peut être converti.",
    "duc": "Ce fichier vient d'un Action Replay DS : il peut être converti.",
    "sps": "Ce fichier vient d'un SharkPort ou d'un GameShark : il peut être converti.",
    "gsv": "Ce fichier vient d'un GameShark SP : il peut être converti.",
}
LOST = "Ce fichier est coupé et des données indispensables manquent : il n'est pas récupérable."
UNKNOWN = "Aucune partie reconnue dans ce fichier, ou il en manque trop pour l'identifier : rien n'est proposé."
EMPTY = "Ce fichier est vide : il n'y a rien à récupérer."
AMBIGUOUS = "Plusieurs lectures de ce fichier sont possibles : rien n'est proposé."
EXTRA = "Ce fichier contient une partie, suivie de données inconnues : rien n'est retiré, par prudence."
NOCASH = "Ce fichier vient de l'émulateur NO$GBA : ce format n'est pas converti. Exporte une sauvegarde .sav depuis NO$GBA."
BAD_WRAP = "Ce fichier vient d'un autre programme, mais il est abîmé : rien n'est proposé."
MON_ISSUES = "Ce fichier est trop court et certains Pokémon ont des problèmes : rien n'est proposé, par prudence."
TOO_BIG = "Ce fichier est trop gros pour être une sauvegarde."

NOTE_OLDER = "Le jeu chargera une version plus ancienne de la partie : la plus récente est abîmée."
NOTE_NEWER = "La partie coupée contenait peut-être une sauvegarde plus récente."
NOTE_EXTRAS = "Le Panthéon et les combats enregistrés peuvent être perdus."
NOTE_BACKUP = "La copie de secours interne du jeu est incomplète : le jeu la réécrira à sa prochaine sauvegarde."
NOTE_DAMAGED = "La sauvegarde contenue dans ce fichier a des problèmes : lance « Diagnostiquer » sur la copie convertie."


class Refused(ValueError):
    pass


def _result(status, message, out=None, notes=(), missing=()):
    return {"status": status, "message": message, "out": out, "notes": list(notes), "missing": list(missing)}


def _rtc_ok(tail):
    regs = struct.unpack_from("<10I", tail)
    return any(tail) and all(r < 0x100 for r in regs) and (len(tail) == 44 or tail[44:48] == b"\0" * 4)


def _uniform(tail):
    return not tail.strip(b"\xFF") or not tail.strip(b"\0")


def _dsv(raw):
    size = len(DSV_TEXT) + 24 + len(DSV_COOKIE)
    if not raw.endswith(DSV_COOKIE):
        return None
    body = raw[:-size]
    if len(raw) <= size or raw[-size:-size + len(DSV_TEXT)] != DSV_TEXT:
        raise Refused(BAD_WRAP)
    _, pad_size, _, _, _, version = struct.unpack_from("<6I", raw, len(raw) - 40)
    if version != 0 or pad_size != len(body):
        raise Refused(BAD_WRAP)
    return body


def _duc(raw):
    if raw.startswith(DUC_MAGIC):
        return raw[500:]
    if len(raw) == 0x80000 + 0xA4 and raw[:4] == b"\0" * 4 and raw[0xA3] == 0xC0:
        return raw[0xA4:]
    return None


def _shark_sum(header, payload, signed_header):
    total = 0
    for part, signed in ((header, signed_header), (payload, True)):
        for b in part:
            total = (total + ((b - 256 if signed and b > 127 else b) << (total % 24))) & 0xFFFFFFFF
    return total


def _sps(raw):
    if not raw.startswith(SPS_MAGIC):
        return None
    pos = len(SPS_MAGIC)
    try:
        for _ in range(3):
            pos += 4 + struct.unpack_from("<I", raw, pos)[0]
        size = struct.unpack_from("<I", raw, pos)[0]
        header, payload = raw[pos + 4:pos + 0x20], raw[pos + 0x20:pos + 4 + size]
        expected = struct.unpack_from("<I", raw, pos + 4 + size)[0]
    except struct.error:
        raise Refused(BAD_WRAP) from None
    if not 0x1C < size <= 0x2001C or len(payload) != size - 0x1C or not any(
            _shark_sum(header, payload, signed) == expected for signed in (False, True)):
        raise Refused(BAD_WRAP)
    if not _uniform(raw[pos + 8 + size:]):
        raise Refused(EXTRA)
    return payload


def _gsv(raw):
    if not raw.startswith(GSV_MAGIC):
        return None
    size = {5: 0x10000, 6: 0x20000}.get(struct.unpack_from("<I", raw, 0x1C)[0]) if len(raw) > 0x430 else None
    if size is None or raw[0x42C:0x430] != GSV_FOOTER or len(raw) < 0x430 + size:
        raise Refused(BAD_WRAP)
    if not _uniform(raw[0x430 + size:]):
        raise Refused(EXTRA)
    return raw[0x430:0x430 + size]


def unwrap(raw):
    if raw.startswith(NOCASH_MAGIC):
        raise Refused(NOCASH)
    for kind, read in (("dsv", _dsv), ("duc", _duc), ("sps", _sps), ("gsv", _gsv)):
        body = read(raw)
        if body is not None:
            return kind, body
    return None, raw


def _structure_errors(rep):
    return [i["text"] for i in rep["structure"] if i["level"] == "error"]


def _trimmed(raw, diagnose):
    n, extra = len(raw), False
    for group in ((G2.SAVE_SIZE, G2.SAVE_SIZE + 48, G2.SAVE_SIZE + 44), (0x20000, 0x20010), (0x80000,),
                  *((s,) for s in CTR_SIZES)):
        if n <= group[0]:
            continue
        rep = diagnose(raw[:group[0]])
        if not rep["family"] or rep["state"] in ("vierge", "non_pris_en_charge"):
            continue
        for size in group:
            clock = raw[group[0]:size]
            if n <= size or not _uniform(raw[size:]) or (group[0] == G2.SAVE_SIZE and clock and not _rtc_ok(clock)):
                continue
            notes = [NOTE_DAMAGED] if rep["state"] not in GOOD else [NOTE_OLDER] if rep["state"] == "secours" else []
            yield _result("convertible", TOO_LONG, raw[:size], notes)
            break
        else:
            extra = True
    if extra:
        yield _result("inconnu", EXTRA)


def _g2_end(family):
    boxes = 0x6000 + 7 * 0x450
    return max(boxes, G2.LAYOUT[family]["backup_sum"] + 2)


def _missing(rep, n):
    if rep["gen"] == 2:
        cut = [str(b + 1) for b in range(14)
               if (2 if b < 7 else 3) * 0x2000 + (b % 7) * 0x450 + G2.BOX_BYTES > n]
        return ["Boîtes du PC coupées : " + ", ".join(cut) + "."] if cut else ["Copie de secours interne coupée."]
    if rep["gen"] == 5:
        blocks = SE.gen5_blocks(rep["family"])
        cut = sum(chk + 2 > n for _, _, chk, _ in blocks)
        return [f"{cut} blocs de données coupés sur {len(blocks)}."] if cut else _structure_errors(rep)
    return _structure_errors(rep)


def _fill_notes(rep, n):
    notes = [NOTE_OLDER] if rep["state"] == "secours" else []
    if rep["gen"] == 3:
        return notes + ([NOTE_NEWER] if n < 0x1C000 else []) + [NOTE_EXTRAS]
    if rep["gen"] == 4:
        start, size = SE.GEN4_LAYOUT[rep["family"]]["storage"]
        return notes + ([NOTE_NEWER] if n < 0x40000 + start + size else []) + [NOTE_EXTRAS]
    if rep["gen"] == 5:
        return notes + ([NOTE_BACKUP] if n < 2 * SE.GEN5_BLOCKS[rep["family"]]["backup"] else []) + [NOTE_EXTRAS]
    return notes


def _filled(raw, diagnose):
    n = len(raw)
    for size in FILL_SIZES:
        if n >= size:
            continue
        out = raw + b"\xFF" * (size - n)
        rep = diagnose(out)
        if not rep["gen"] or rep["state"] in ("vierge", "non_pris_en_charge"):
            continue
        if (rep["gen"] == 2 and n < _g2_end(rep["family"])) or _structure_errors(rep):
            yield _result("perdu", LOST, missing=_missing(rep, n))
        elif rep["state"] in GOOD:
            yield _result("convertible", TOO_SHORT, out, _fill_notes(rep, n))
        else:
            yield _result("inconnu", MON_ISSUES)


def _expected_size(key):
    gen, family = R.key_family(key) or (None, None)
    if gen in (6, 7):
        return next(s for s, f in (G6 if gen == 6 else G7).FAMILIES.items() if f == family)
    return {2: G2.SAVE_SIZE, 3: 0x20000, 4: 0x80000, 5: 0x80000}.get(gen, 0)


def _normal_size(n):
    return G2.SAVE_SIZE <= n <= G2.SAVE_SIZE + 0x40 or n in (0x20000, 0x20010, 0x80000) or n in CTR_SIZES


def _plain(raw, diagnose, expected):
    if not raw:
        return _result("inconnu", EMPTY)
    normal = _normal_size(len(raw)) and len(raw) >= expected
    rep = diagnose(raw) if _normal_size(len(raw)) else None
    if normal:
        known = rep["family"] or rep["state"] in ("reparable", "irrecuperable") or R._blank(raw)
        refused = rep["state"] == "non_pris_en_charge" and "DS non reconnue" not in rep["structure"][-1]["text"]
        if known or refused:
            return _result("normal", NORMAL)
    if R._blank(raw):
        return _result("inconnu", UNKNOWN)
    found = [*_trimmed(raw, diagnose), *_filled(raw, diagnose)]
    for status in ("convertible", "perdu", "inconnu"):
        hits = [f for f in found if f["status"] == status]
        if len(hits) == 1:
            return hits[0]
        if hits:
            return _result("inconnu", AMBIGUOUS)
    return _result("normal", NORMAL_UNKNOWN) if normal else _result("inconnu", UNKNOWN)


def analyse(raw, key=None, table=None, pockets=None):
    raw, expected = bytes(raw), _expected_size(key)
    mismatch = []

    def diagnose(data):
        rep = R.diagnose_bytes(data, key, table, pockets)
        if rep["state"] == "non_pris_en_charge" and any(i["text"] == R.ROM_MISMATCH for i in rep["structure"]) \
                and R.diagnose_bytes(data)["family"]:
            mismatch.append(True)
        return rep

    try:
        kind, body = unwrap(raw)
    except Refused as e:
        return _result("inconnu", str(e))
    res = _plain(body, diagnose, expected)
    if kind and res["status"] == "normal":
        rep = diagnose(body)
        if rep["family"] and rep["state"] not in ("vierge", "non_pris_en_charge"):
            notes = [] if rep["state"] == "ok" else [NOTE_OLDER] if rep["state"] == "secours" else [NOTE_DAMAGED]
            return _result("convertible", FORMATS[kind], body, notes)
        res = _result("inconnu", UNKNOWN)
    elif kind and res["status"] == "convertible":
        res["message"] = FORMATS[kind]
        res["notes"].insert(0, TOO_LONG if len(res["out"]) < len(body) else TOO_SHORT)
    if mismatch and res["status"] == "inconnu":
        return _result("inconnu", R.ROM_MISMATCH)
    if res["message"] in (UNKNOWN, NORMAL_UNKNOWN) and len(body) < expected and not mismatch and not R._blank(body):
        return _result("perdu", LOST, missing=[f"Taille du fichier : {len(body) // 1024} Ko, au lieu de {expected // 1024} Ko."])
    return res


def _read(path):
    with open(path, "rb") as f:
        raw = f.read(MAX_SIZE + 1)
    if len(raw) > MAX_SIZE:
        raise ValueError(TOO_BIG)
    return raw


def check_file(path, key=None, table=None, pockets=None):
    raw = _read(path)
    res = analyse(raw, key, table, pockets)
    out = res.pop("out")
    return {**res, "size": len(raw), "newSize": len(out) if out is not None else None, "sha256": R._sha(raw)}


def convert_file(path, sha256, key=None, table=None, pockets=None, now=None):
    changed = "Le fichier a changé entre-temps : aucune copie n'a été créée, vérifie de nouveau sa taille."
    raw = _read(path)
    if R._sha(raw) != sha256:
        raise ValueError(changed)
    res = analyse(raw, key, table, pockets)
    if res["status"] != "convertible":
        raise ValueError(res["message"])
    created = R.create_dated(os.path.splitext(path)[0] + ".converti-", ".sav", res["out"], now)
    try:
        if _read(created) != res["out"]:
            raise OSError("La copie convertie n'a pas pu être vérifiée : elle a été retirée.")
        if R._sha(_read(path)) != sha256:
            raise ValueError(changed)
    except BaseException:
        os.unlink(created)
        raise
    return {"path": created, "size": len(res["out"]), "sha256": R._sha(res["out"])}

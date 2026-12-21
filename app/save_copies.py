import os
import re
import struct
import time

import save_editor as SE
import save_gen2 as G2
import save_repair as R

MAX_SIZE = 1 << 20
STAMP = r"(\d{8}-\d{6})(?:-\d+)?"
FLAGS = re.IGNORECASE if os.name == "nt" else 0
GONE = "Cette copie n'existe plus ou a changé : affiche de nouveau les anciennes copies."
CHANGED = "La sauvegarde a changé entre-temps : rien n'a été modifié, affiche de nouveau les anciennes copies."
OTHER_GAME = "Cette copie vient d'un autre jeu."
UNKNOWN_GAME = "Impossible de confirmer que cette copie vient du même jeu."
DAMAGED = "Cette copie est abîmée."
BLANK = "Cette copie ne contient aucune partie."
UNSUPPORTED = "Cette copie n'est pas reconnue."
UNREADABLE = "Cette copie est illisible."
IDENTICAL = "Cette copie est identique à la sauvegarde actuelle."
OLDER = "Le jeu chargera une version plus ancienne contenue dans cette copie."
MON_ISSUES = "Des Pokémon de cette copie ont des problèmes à corriger."
MAYBE_OTHER = "Cette copie vient peut-être d'un autre jeu : Rubis, Saphir et Émeraude se ressemblent."
NO_CLOCK = "Cette copie ne contient pas l'horloge : l'heure du jeu peut être à régler."
OTHER_TRAINER = "Le dresseur n'est pas le même que dans la sauvegarde actuelle."


def _patterns(path):
    base = re.escape(os.path.basename(path))
    stem = re.escape(os.path.splitext(os.path.basename(path))[0])
    names = (
        ("origine", rf"{base}\.bak"),
        ("restauration", rf"{base}\.avant_restauration(?:-{STAMP})?"),
        ("chasse", rf"{base}\.avant_shiny4_garde"),
        ("reparation", rf"{base}\.avant_reparation-{STAMP}"),
        ("retour", rf"{base}\.avant_retour-{STAMP}"),
        ("lecture", rf"{base}\.(\d+)\.bak"),
        ("lecture", rf"{base}\.[a-z0-9_]{{8}}\.bak"),
        ("lecture", rf"{stem}\.ml\d\.sav(?:\.[a-z0-9_]{{8}})?\.bak"),
    )
    return [(kind, re.compile(p, FLAGS)) for kind, p in names]


def _date(kind, match, info):
    stamp = match.group(1) if match.lastindex else ""
    try:
        if stamp and kind in ("reparation", "restauration", "retour"):
            return int(time.mktime(time.strptime(stamp, "%Y%m%d-%H%M%S")) * 1000)
        if stamp and 1_000_000_000 <= int(stamp) <= 0xFFFFFFFF:
            return int(stamp) * 1000
    except (ValueError, OverflowError):
        pass
    return int(info.st_mtime * 1000)


def find_copies(path):
    path = os.path.abspath(path)
    patterns = _patterns(path)
    out = []
    with os.scandir(os.path.dirname(path)) as entries:
        for e in entries:
            for kind, pattern in patterns:
                m = pattern.fullmatch(e.name)
                if not m:
                    continue
                try:
                    if not e.is_symlink() and e.is_file(follow_symlinks=False):
                        info = e.stat(follow_symlinks=False)
                        out.append({"name": e.name, "path": e.path, "kind": kind, "size": info.st_size,
                                    "date": _date(kind, m, info)})
                except OSError:
                    pass
                break
    return sorted(out, key=lambda c: (-c["date"], c["name"]))


def _read(path):
    with open(path, "rb") as f:
        raw = f.read(MAX_SIZE + 1)
    if len(raw) > MAX_SIZE:
        raise ValueError(UNSUPPORTED)
    return raw


def _playtime(sv):
    if sv.gen == 2:
        h, m = struct.unpack_from(">HB", sv.raw, sv.at("time"))
    elif sv.gen == 3:
        h, m = struct.unpack_from("<HB", sv.sections[0][1], 0xE)
    elif sv.gen == 4:
        h, m = struct.unpack_from("<HB", sv.general(), SE.GEN4_LAYOUT[sv.family]["trainer"] + 0x22)
    elif sv.gen == 5:
        h, m = struct.unpack_from("<HB", sv.raw, 0x19424)
    else:
        h, m = struct.unpack_from("<HB", sv.raw, sv.blocks[6 if sv.gen == 6 else 16][0])
    return [h, m] if h <= 999 and m < 60 else None


def _safe_playtime(sv):
    try:
        return _playtime(sv)
    except Exception:
        return None


def _player(raw, key):
    try:
        sv = SE.open_save_bytes(raw, key)
        t = sv.trainer()
        return {"name": t["name"], "tid": t["tid"], "sid": t["sid"], "playtime": _safe_playtime(sv)}
    except Exception:
        return None


def _problems(rep):
    return sum(i["level"] in ("error", "warning")
               for i in rep["structure"] + [i for m in rep["mons"] for i in m["issues"]])


def _expected(raw, key, table, pockets):
    rep = R.diagnose_bytes(raw, key, table, pockets)
    if rep["gen"] and rep["family"] and rep["state"] != "non_pris_en_charge":
        return rep["gen"], rep["family"]
    return R.key_family(key)


def _has_clock(raw):
    tail = raw[G2.SAVE_SIZE:]
    return bool(tail) and not R._blank(tail)


def _g3_game(raw):
    try:
        sv = SE.Gen3Save(raw[:0x20000])
        return ("E" if sv.is_emerald() else "RS") if sv.family == "RSE" else None
    except Exception:
        return None


def _g3_verdict(raw, current, key):
    copy, actual = _g3_game(raw), _g3_game(current)
    titles = {"POKEMON RUBY": "RS", "POKEMON SAPP": "RS", "POKEMON EMER": "E"}
    rom = next((g for t, g in titles.items() if isinstance(key, str) and key.startswith(t)), None)
    if not copy or not (rom or actual):
        return None
    if rom and actual and rom != actual:
        return MAYBE_OTHER
    return OTHER_GAME if copy != (rom or actual) else None


def _assess(raw, current, expected, player, key, table, pockets):
    rep = R.diagnose_bytes(raw, key, table, pockets)
    out = {"state": rep["state"], "problems": _problems(rep), "identical": raw == current, "refusal": None,
           "warnings": [], "player": None}
    structure = any(i["level"] == "error" for i in rep["structure"])
    if rep["state"] == "vierge":
        out["refusal"] = BLANK
    elif rep["state"] == "non_pris_en_charge":
        other = any(i["text"] == R.ROM_MISMATCH for i in rep["structure"])
        out["refusal"] = OTHER_GAME if other else UNSUPPORTED
    elif not rep["gen"] or not rep["family"]:
        out["refusal"] = DAMAGED if structure else UNSUPPORTED
    elif not expected:
        out["refusal"] = UNKNOWN_GAME
    elif (rep["gen"], rep["family"]) != tuple(expected):
        out["refusal"] = OTHER_GAME
    elif structure:
        out["refusal"] = DAMAGED
    elif rep["gen"] == 3:
        verdict = _g3_verdict(raw, current, key)
        if verdict == MAYBE_OTHER:
            out["warnings"].append(verdict)
        else:
            out["refusal"] = verdict
    if out["refusal"] in (None, OTHER_GAME, UNKNOWN_GAME):
        out["player"] = _player(raw, key)
    if out["refusal"] is None:
        if rep["state"] == "secours":
            out["warnings"].append(OLDER)
        if rep["state"] in ("reparable", "irrecuperable"):
            out["warnings"].append(MON_ISSUES)
        if rep["gen"] == 2 and _has_clock(current) and not _has_clock(raw):
            out["warnings"].append(NO_CLOCK)
        if player and out["player"] and any(player[k] != out["player"][k] for k in ("name", "tid", "sid")):
            out["warnings"].append(OTHER_TRAINER)
        if out["identical"]:
            out["refusal"] = IDENTICAL
    return out


def list_copies(path, key=None, table=None, pockets=None):
    current = _read(path)
    expected, player = _expected(current, key, table, pockets), _player(current, key)
    copies = []
    for c in find_copies(path):
        row = {k: c[k] for k in ("name", "kind", "size", "date")}
        try:
            raw = _read(c["path"])
            row.update(_assess(raw, current, expected, player, key, table, pockets), sha256=R._sha(raw))
        except (OSError, ValueError) as e:
            row.update(state="non_pris_en_charge", problems=0, identical=False, warnings=[], player=None, sha256=None,
                       refusal=UNSUPPORTED if isinstance(e, ValueError) else UNREADABLE)
        copies.append(row)
    return {"sha256": R._sha(current), "player": player, "copies": copies}


def _refuse_link(path):
    if os.path.islink(path):
        raise ValueError("Cette sauvegarde est un raccourci vers un autre fichier : rien n'est modifié.")


def _swap(path, current, raw, tag, now, check, changed):
    backup = R._write_backup(path, current, now, tag)
    if _read(backup) != current:
        raise OSError("La copie de la sauvegarde actuelle n'a pas pu être vérifiée : rien n'a été modifié.")
    R._replace_if_unchanged(path, raw, R._sha(current), check, changed)
    if _read(path) != raw:
        raise OSError("La sauvegarde relue est différente : ta partie d'avant est gardée dans la copie créée à côté.")
    return backup


def restore_original(path, now=None, check=None):
    _refuse_link(path)
    if check:
        check()
    current, raw = _read(path), _read(path + ".bak")
    if not raw:
        raise ValueError(BLANK)
    if raw == current:
        return {"changed": False, "backup": None}
    changed = "La sauvegarde a changé entre-temps : rien n'a été modifié, recommence."
    return {"changed": True, "backup": _swap(path, current, raw, "avant_restauration", now, check, changed)}


def restore_copy(path, name, sha256, copy_sha256, key=None, table=None, pockets=None, now=None, check=None):
    _refuse_link(path)
    copy = next((c for c in find_copies(path) if c["name"] == name), None)
    if copy is None:
        raise ValueError(GONE)
    current = _read(path)
    if R._sha(current) != sha256:
        raise ValueError(CHANGED)
    raw = _read(copy["path"])
    if R._sha(raw) != copy_sha256:
        raise ValueError(GONE)
    verdict = _assess(raw, current, _expected(current, key, table, pockets), None, key, table, pockets)
    if verdict["refusal"]:
        raise ValueError(verdict["refusal"])
    return {"backup": _swap(path, current, raw, "avant_retour", now, check, CHANGED), "sha256": R._sha(raw)}

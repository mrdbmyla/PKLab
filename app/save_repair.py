import struct

import save_editor as SE

STATES = ("ok", "vierge", "secours", "reparable", "irrecuperable", "non_pris_en_charge")
BLANK_TEXT = "Sauvegarde vierge : jamais enregistrée en jeu. Rien à réparer."


def _new():
    return {"gen": None, "family": None, "state": "ok", "structure": [], "mons": [], "fixes": []}


def _issue(rep, iid, level, text):
    rep["structure"].append({"id": iid, "level": level, "text": text})


def _fix(rep, fid, label, default=False, risk="attention"):
    rep["fixes"].append({"id": fid, "label": label, "default": default, "risk": risk})


def _blank(raw):
    return not bytes(raw).strip(b"\xFF") or not bytes(raw).strip(b"\x00")


def _refuse(rep, text):
    rep["state"] = "non_pris_en_charge"
    rep["fixes"] = []
    rep["mons"] = []
    _issue(rep, "refus", "error", text)


def _set_blank(rep):
    rep["state"] = "vierge"
    _issue(rep, "vierge", "info", BLANK_TEXT)


def diagnose_bytes(raw, game_key=None, table=None, pockets=None):
    raw = bytes(raw)
    rep = _new()
    try:
        _dispatch(rep, raw, game_key, table, pockets)
    except Exception as e:
        _refuse(rep, f"Analyse impossible : {e}")
    if rep["state"] == "ok":
        errors = any(i["level"] == "error" for i in rep["structure"]) or any(
            i["level"] == "error" for m in rep["mons"] for i in m["issues"])
        if errors:
            rep["state"] = "reparable" if rep["fixes"] else "irrecuperable"
    return rep


def _dispatch(rep, raw, game_key, table, pockets):
    n = len(raw)
    if n in (0x20000, 0x20010):
        return _gen3(rep, raw[:0x20000], table, pockets)
    if n == 0x80000:
        return _nds(rep, raw, game_key, table, pockets)
    _refuse(rep, f"Format de sauvegarde inconnu ({n} octets).")


GEN4_MAGIC = 0x20060623
GEN4_MAGIC_KR = 0x20070903
G4_NAMES = {"general": "général", "storage": "boîtes"}


def _g4_magic(raw, fam):
    start, size = SE.GEN4_LAYOUT[fam]["general"]
    for copy in (0, 0x40000):
        o = copy + start + size
        if struct.unpack_from("<I", raw, o - 0xC)[0] == size:
            m = struct.unpack_from("<I", raw, o - 0x8)[0]
            if m in (GEN4_MAGIC, GEN4_MAGIC_KR):
                return m
    return None


def _nds(rep, raw, game_key, table, pockets):
    if game_key in SE.GEN4_FAMILY:
        fams = [SE.GEN4_FAMILY[game_key]]
    elif game_key in SE.GEN5_FAMILY:
        fams = []
    else:
        fams = ["PT", "HGSS", "DP"]
    for fam in fams:
        if _g4_magic(raw, fam) is not None or game_key in SE.GEN4_FAMILY:
            return _gen4(rep, raw, fam, table, pockets)
    if _blank(raw):
        return _set_blank(rep)
    _refuse(rep, "Sauvegarde DS non reconnue.")


def _gen4(rep, raw, fam, table, pockets):
    rep["gen"], rep["family"] = 4, fam
    if _blank(raw):
        return _set_blank(rep)
    if _g4_magic(raw, fam) == GEN4_MAGIC_KR:
        return _refuse(rep, "Sauvegarde coréenne : non prise en charge par le réparateur.")
    L = SE.GEN4_LAYOUT[fam]
    for name in ("general", "storage"):
        start, size = L[name]
        states = []
        for copy in (0, 1):
            o = copy * 0x40000 + start
            if SE.gen4_block_ok(raw, fam, name, o):
                states.append("ok")
            elif _blank(raw[o + size - 0x14:o + size]):
                states.append("vide")
            else:
                states.append("abime")
        label = G4_NAMES[name]
        if "ok" not in states:
            if "abime" not in states:
                if name == "general":
                    return _set_blank(rep)
                _issue(rep, f"g4_{name}", "error", f"Bloc {label} absent.")
                continue
            _issue(rep, f"g4_{name}", "error",
                   f"Bloc {label} : aucune copie valide, le jeu annoncera une sauvegarde corrompue.")
            for copy in (0, 1):
                if states[copy] == "abime":
                    _fix(rep, f"g4_recalc_{name}_{copy}",
                         f"Bloc {label}, copie {copy + 1} : recalculer la somme de contrôle (données acceptées telles quelles)")
            continue
        good = [c for c in (0, 1) if states[c] == "ok"]
        active = good[0]
        if len(good) == 2 and SE.gen4_newer(raw, 0x40000 + start, start, size):
            active = 1
        other = 1 - active
        _issue(rep, f"g4_{name}_actif", "info", f"Bloc {label} : copie {active + 1} valide, c'est celle que le jeu charge.")
        if states[other] == "abime":
            if SE.gen4_newer(raw, other * 0x40000 + start, active * 0x40000 + start, size):
                rep["state"] = "secours"
                _issue(rep, f"g4_{name}_{other}", "warning",
                       f"Bloc {label} : la copie la plus récente ({other + 1}) est abîmée, le jeu chargera la précédente "
                       "et la progression enregistrée depuis sera perdue.")
                _fix(rep, f"g4_recalc_{name}_{other}",
                     f"Bloc {label}, copie {other + 1} : recalculer la somme de contrôle (données acceptées telles quelles)")
            else:
                _issue(rep, f"g4_{name}_{other}", "info",
                       f"Bloc {label} : ancienne copie {other + 1} abîmée, sans conséquence.")


def g3_slot(raw, slot):
    sectors, signed, valid, counter = [], set(), set(), None
    for k in range(14):
        o = slot * 0xE000 + k * 0x1000
        sid, csum, sig, cnt = struct.unpack_from("<HHII", raw, o + 0xFF4)
        if sig != SE.GEN3_SIG or sid > 13:
            continue
        sectors.append((o, sid))
        signed.add(sid)
        if SE._g3_checksum(raw[o:o + SE.GEN3_SECTION_DATA.get(sid, 3968)]) == csum:
            valid.add(sid)
            counter = cnt
        elif counter is None:
            counter = cnt
    status = "EMPTY" if not sectors else "OK" if len(valid) == 14 else "ERROR"
    return {"status": status, "counter": counter or 0, "sectors": sectors,
            "complete": len(signed) == 14 and len(sectors) == 14,
            "bad": sorted(signed - valid), "missing": sorted(set(range(14)) - signed)}


def _g3_detail(s):
    parts = []
    if s["bad"]:
        parts.append("sommes fausses : sections " + ", ".join(map(str, s["bad"])))
    if s["missing"]:
        parts.append("sections absentes : " + ", ".join(map(str, s["missing"])))
    return " ; ".join(parts)


def _g3_recalc_fix(rep, slot):
    _fix(rep, f"g3_recalc_slot{slot}",
         f"Recalculer les sommes de contrôle de l'emplacement {slot + 1} (ses données seront acceptées telles quelles)")


def _gen3(rep, raw, table, pockets):
    rep["gen"] = 3
    if _blank(raw[:0x1C000]):
        return _set_blank(rep)
    slots = [g3_slot(raw, s) for s in (0, 1)]
    if all(s["status"] == "EMPTY" for s in slots):
        return _set_blank(rep)
    ok = [i for i in (0, 1) if slots[i]["status"] == "OK"]
    active = None
    if len(ok) == 2:
        active = 0 if SE.counter_cmp(slots[0]["counter"], slots[1]["counter"]) >= 0 else 1
    elif ok:
        active = ok[0]
    if active is None:
        _issue(rep, "g3_aucun", "error", "Aucun emplacement valide : le jeu annoncera une sauvegarde corrompue.")
        for i in (0, 1):
            if slots[i]["status"] == "ERROR":
                _issue(rep, f"g3_slot{i}", "error", f"Emplacement {i + 1} : {_g3_detail(slots[i])}.")
                if slots[i]["complete"]:
                    _g3_recalc_fix(rep, i)
        return
    small = next(o for o, sid in slots[active]["sectors"] if sid == 0)
    if raw[small + 6:small + 8] == b"\0\0":
        return _refuse(rep, "Sauvegarde japonaise : non prise en charge par le réparateur.")
    _issue(rep, "g3_actif", "info",
           f"Emplacement {active + 1} valide (compteur {slots[active]['counter']}) : c'est celui que le jeu charge.")
    other = 1 - active
    so = slots[other]
    if so["status"] == "ERROR":
        if SE.counter_cmp(so["counter"], slots[active]["counter"]) > 0:
            rep["state"] = "secours"
            _issue(rep, f"g3_slot{other}", "warning",
                   f"La dernière sauvegarde (emplacement {other + 1}) est abîmée ({_g3_detail(so)}) : le jeu chargera "
                   "la précédente et la progression enregistrée depuis sera perdue.")
            if so["complete"]:
                _g3_recalc_fix(rep, other)
        else:
            _issue(rep, f"g3_slot{other}", "info",
                   f"Ancien emplacement {other + 1} abîmé : sans conséquence, il sera remplacé à la prochaine sauvegarde.")
    sv = SE.Gen3Save(raw)
    rep["family"] = sv.family

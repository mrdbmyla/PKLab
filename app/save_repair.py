import struct

import save_editor as SE
import save_gen2 as G2
import save_gen6 as G6
import save_gen7 as G7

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
    if n in G6.FAMILIES or n in G7.FAMILIES:
        return _ctr(rep, raw, game_key)
    if G2.SAVE_SIZE <= n <= G2.SAVE_SIZE + 0x40:
        return _gen2(rep, raw[:G2.SAVE_SIZE], game_key, table, pockets)
    _refuse(rep, f"Format de sauvegarde inconnu ({n} octets).")


G2_CHECK2 = {"C": 0x2D0F, "GS": 0x2D6B}
G2_UNKNOWN = ("Aucune sauvegarde 2G reconnue : partie jamais enregistrée, ou version japonaise ou coréenne "
              "(non prises en charge). Rien n'est modifié.")


def g2_shell(raw, fam):
    sv = G2.Gen2Save.__new__(G2.Gen2Save)
    sv.raw, sv.tail, sv.family, sv.L, sv.problems = bytearray(raw), b"", fam, G2.LAYOUT[fam], []
    return sv


def g2_main_ok(sv):
    a, b, c = sv.L["main"]
    return G2._sum(sv.raw, a, b) == struct.unpack_from("<H", sv.raw, c)[0]


def g2_list_len(raw, base, cap):
    for i in range(cap):
        if raw[base + 1 + i] == 0xFF:
            return i
    return cap


def _gen2(rep, raw, game_key, table, pockets):
    rep["gen"] = 2
    if _blank(raw):
        return _set_blank(rep)
    fams = [G2.FAMILY_BY_GAME[game_key]] if game_key in G2.FAMILY_BY_GAME else ["C", "GS"]
    checks = [lambda f: g2_main_ok(g2_shell(raw, f)) and raw[G2_CHECK2[f]] == 0x7F,
              lambda f: g2_main_ok(g2_shell(raw, f)),
              lambda f: g2_shell(raw, f)._backup_ok() and raw[G2_CHECK2[f]] == 0x7F,
              lambda f: g2_shell(raw, f)._backup_ok(),
              lambda f: raw[0x2008] == 99 and raw[G2_CHECK2[f]] == 0x7F]
    fam = next((f for check in checks for f in fams if check(f)), None)
    if fam is None:
        rep["state"] = "vierge"
        return _issue(rep, "g2_inconnu", "info", G2_UNKNOWN)
    rep["family"] = fam
    sv = g2_shell(raw, fam)
    main_ok, backup_ok = g2_main_ok(sv), sv._backup_ok()
    if main_ok:
        _issue(rep, "g2_principal", "info", "Copie principale valide.")
        if not backup_ok:
            _issue(rep, "g2_secours", "info", "Copie de secours abîmée : le jeu la réécrit au prochain chargement.")
    elif backup_ok:
        rep["state"] = "secours"
        _issue(rep, "g2_principal", "warning",
               "Copie principale abîmée : le jeu chargera la copie de secours et la recopiera.")
        _fix(rep, "g2_restore_main", "Recopier la copie de secours sur la copie principale (ce que fait le jeu)",
             True, "sûr")
        sv._restore_from_backup()
    else:
        _issue(rep, "g2_copies", "error", "Les deux copies sont abîmées : le jeu annoncera une sauvegarde corrompue.")
        _fix(rep, "g2_recalc", "Recalculer les sommes de contrôle (données acceptées telles quelles)")
        return
    n = sv.raw[sv.party_base()]
    if n > 6:
        _issue(rep, "g2_equipe", "error", f"Équipe : {n} Pokémon annoncés (6 au maximum).")
        _fix(rep, "g2_party_count", f"Équipe : ramener le nombre à {g2_list_len(sv.raw, sv.party_base(), 6)}")
    for b in range(14):
        base = sv.box_base(b)
        n = sv.raw[base]
        if n > G2.BOX_SLOTS:
            _issue(rep, f"g2_boite_{b}", "error", f"Boîte {b + 1} : {n} Pokémon annoncés (20 au maximum).")
            _fix(rep, f"g2_box_count_{b}",
                 f"Boîte {b + 1} : ramener le nombre à {g2_list_len(sv.raw, base, G2.BOX_SLOTS)}")


def _ctr(rep, raw, game_key):
    mod = G6 if len(raw) in G6.FAMILIES else G7
    rep["gen"] = 6 if mod is G6 else 7
    if _blank(raw):
        return _set_blank(rep)
    try:
        sv = mod.open_save(raw, game_key)
    except ValueError as e:
        if "vide" in str(e):
            return _set_blank(rep)
        return _refuse(rep, str(e))
    rep["family"] = sv.family
    for p in sv.problems:
        _issue(rep, "ctr_" + p, "error", p[0].upper() + p[1:] + ".")
    if any(("somme" in p or "signature" in p) for p in sv.problems):
        _fix(rep, "ctr_recalc", "Recalculer les sommes de contrôle 3DS (pas de copie de secours : données acceptées "
                                "telles quelles)")
    if not sv.problems:
        _issue(rep, "ctr_ok", "info", f"Les {len(sv.blocks)} blocs de la sauvegarde sont valides.")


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
    if game_key in SE.GEN5_FAMILY:
        return _gen5(rep, raw, SE.GEN5_FAMILY[game_key], table, pockets)
    for fam in ("BW", "B2W2"):
        d = SE.GEN5_BLOCKS[fam]["backup"]
        if any(SE.gen5_block_ok(raw, base, SE.gen5_blocks(fam)[-1]) for base in (0, d)):
            return _gen5(rep, raw, fam, table, pockets)
    _refuse(rep, "Sauvegarde DS non reconnue.")


def g5_block_name(i):
    if i == 0:
        return "noms des boîtes"
    if i <= 24:
        return f"boîte {i}"
    return {25: "sac", 26: "équipe", 27: "dresseur"}.get(i, f"n° {i}")


def _gen5(rep, raw, fam, table, pockets):
    rep["gen"], rep["family"] = 5, fam
    blocks = SE.gen5_blocks(fam)
    d = SE.GEN5_BLOCKS[fam]["backup"]
    table_bad, backup_bad = False, 0
    for i, block in enumerate(blocks[:-1]):
        o, ln, chk, mirror = block
        c = SE._crc16_ccitt(raw[o:o + ln])
        name = g5_block_name(i)
        if c != struct.unpack_from("<H", raw, chk)[0]:
            if SE.gen5_block_ok(raw, d, block):
                _issue(rep, f"g5_{i}", "error", f"Bloc {name} abîmé ; sa copie de secours est saine.")
                _fix(rep, f"g5_restore_{i}", f"Bloc {name} : reprendre la copie de secours", True)
            else:
                _issue(rep, f"g5_{i}", "error", f"Bloc {name} abîmé, sans copie de secours saine.")
                _fix(rep, f"g5_recalc_{i}", f"Bloc {name} : recalculer la somme de contrôle (données acceptées telles quelles)")
            continue
        if struct.unpack_from("<H", raw, mirror)[0] != c:
            table_bad = True
        if not SE.gen5_block_ok(raw, d, block):
            backup_bad += 1
    if not SE.gen5_block_ok(raw, 0, blocks[-1]):
        table_bad = True
    if table_bad:
        _issue(rep, "g5_table", "error", "Table des sommes de contrôle incohérente (données des blocs intactes).")
        _fix(rep, "g5_table", "Réécrire la table des sommes de contrôle", True, "sûr")
    if backup_bad:
        _issue(rep, "g5_secours", "info",
               f"Copie de secours abîmée pour {backup_bad} bloc(s) : elle sera réécrite à la prochaine sauvegarde.")
    if not rep["structure"]:
        _issue(rep, "g5_ok", "info", f"Les {len(blocks)} blocs de la sauvegarde sont valides.")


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

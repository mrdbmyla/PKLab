import hashlib
import os
import struct
import tempfile
import time
from collections import Counter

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


GEN3_KEYS = {"POKEMON FIRE": "FRLG", "POKEMON LEAF": "FRLG", "POKEMON RUBY": "RSE", "POKEMON SAPP": "RSE",
             "POKEMON EMER": "RSE"}


def key_family(key):
    if not isinstance(key, str):
        return None
    for gen, names in ((2, G2.FAMILY_BY_GAME), (3, GEN3_KEYS), (4, SE.GEN4_FAMILY), (5, SE.GEN5_FAMILY),
                       (6, G6.TITLES), (7, G7.TITLES)):
        for k, fam in names.items():
            if key == k or (gen == 3 and key.startswith(k)):
                return gen, fam
    return None


MIXED = "Applique d'abord les corrections de structure seules, puis relance le diagnostic pour les autres."


def is_individual(fid):
    return fid.startswith(("mon:", "party_count", "g2_party_count", "g2_box_count_"))


def diagnose_bytes(raw, game_key=None, table=None, pockets=None):
    raw = bytes(raw)
    rep = _new()
    try:
        _dispatch(rep, raw, game_key, table, pockets)
    except Exception as e:
        _refuse(rep, f"Analyse impossible : {e}")
    expected = key_family(game_key)
    if expected and rep["gen"] and rep["state"] != "non_pris_en_charge" and (
            expected[0] != rep["gen"] or (rep["family"] and expected[1] != rep["family"])):
        gen = rep["gen"]
        rep = _new()
        rep["gen"] = gen
        _refuse(rep, ROM_MISMATCH)
    if any(not is_individual(f["id"]) for f in rep["fixes"]):
        for f in rep["fixes"]:
            if is_individual(f["id"]):
                f["default"] = False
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
        return _ctr(rep, raw, game_key, table, pockets)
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
    fams = [f for f in ("C", "GS") if raw[0x2008] == 99 and raw[G2_CHECK2[f]] == 0x7F]
    if len(fams) > 1:
        fams = [f for f in fams if g2_main_ok(g2_shell(raw, f)) or g2_shell(raw, f)._backup_ok()]
    if len(fams) > 1:
        return _refuse(rep, "Sauvegarde 2G ambiguë : rien n'est modifié.")
    if not fams:
        rep["state"] = "vierge"
        return _issue(rep, "g2_inconnu", "info", G2_UNKNOWN)
    fam = fams[0]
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
    _scan_generic(rep, sv, table, pockets)
    if not main_ok:
        rep["fixes"] = [f for f in rep["fixes"] if f["id"] == "g2_restore_main"]


BOXES = {3: 14, 4: 18, 5: 24}


def _mon_key(where):
    return "mon:" + ".".join(map(str, where)) + ":"


def _bad_egg_flag(gen, raw):
    if gen == 3:
        return bool(raw[0x13] & 1)
    return bool(struct.unpack_from("<H", raw, 4)[0] & 4)


def _repacked(gen, raw):
    if gen == 3:
        head, sub, tail = SE.pk3_unpack(raw)
        return SE.decode_pk3(SE.pk3_pack(head, sub, tail))
    head, blk, extra = SE.pk45_unpack(raw)
    return SE.decode_pk45(SE.pk45_pack(head, blk, extra), gen)


def _hard_errors(gen, m, table, pockets):
    out = []
    proof = "error" if table else "warning"
    if (table and m["species"] not in table) or not table and not 1 <= m["species"] <= SE.DEX_MAX[gen]:
        out.append((proof, f"Espèce n° {m['species']} inexistante dans ce jeu."))
    if any(x > SE.MOVE_MAX[gen] for x in m["moves"]):
        out.append((proof, "Attaque inconnue (n° " + ", ".join(str(x) for x in m["moves"] if x > SE.MOVE_MAX[gen]) + ")."))
    if m["item"] and pockets is not None and m["item"] not in pockets:
        out.append(("error", f"Objet tenu inconnu (n° {m['item']})."))
    return out


def _max_pp(gen, m, k):
    mv = m["moves"][k]
    ups = (m["pp_ups"] >> (2 * k)) & 3 if gen == 3 else m["pp_ups"][k]
    base = SE._move_pp(gen, mv)
    return base + base * ups // 5 if base else None


def _scan_one(rep, sv, where, raw, table, pockets):
    gen = sv.gen
    m = SE.decode_pk3(raw) if gen == 3 else SE.decode_pk45(raw, gen)
    if m is None:
        return
    issues, key = [], _mon_key(where)

    def add(level, text):
        issues.append({"level": level, "text": text})

    def fx(kind, label, default=False, risk="attention"):
        rep["fixes"].append({"id": key + kind, "label": label, "default": default, "risk": risk, "where": list(where)})

    remove = "Retirer ce Pokémon (il reste dans la copie faite avant réparation)"
    if _bad_egg_flag(gen, raw):
        add("error", "Marqué « Mauvais Œuf » par le jeu : ses données ont été altérées.")
        fx("remove", remove, risk="destructif")
    elif m["bad"]:
        add("error", "Somme de contrôle fausse : le jeu l'affichera comme « Mauvais Œuf ».")
        fixed = _repacked(gen, raw)
        if fixed and not fixed["bad"] and not _hard_errors(gen, fixed, table, pockets):
            fx("checksum", "Recalculer sa somme de contrôle (données plausibles, mais non garanties)")
        fx("remove", remove, risk="destructif")
    else:
        hard = _hard_errors(gen, m, table, pockets)
        species_ok = not hard or not hard[0][1].startswith("Espèce")
        for level, text in hard:
            add(level, text)
        if not species_ok:
            fx("remove", remove, risk="destructif")
        else:
            good = [x for x in m["moves"] if x and x <= SE.MOVE_MAX[gen]]
            if any(x > SE.MOVE_MAX[gen] for x in m["moves"]):
                if good:
                    fx("moves", "Retirer les attaques inconnues")
            else:
                if not good and not m.get("egg"):
                    add("warning", "Aucune attaque.")
                if any(m["pp"][k] > (_max_pp(gen, m, k) or 255) for k in range(4) if m["moves"][k]):
                    add("warning", "PP au-delà du maximum.")
                    fx("pp", "Ramener les PP au maximum")
            if len(set(good)) != len(good):
                add("warning", "La même attaque deux fois.")
            if m["item"] and pockets is not None and m["item"] not in pockets:
                fx("item", "Retirer l'objet tenu inconnu", True, "sûr")
            if sum(m["evs"]) > 510:
                add("warning", f"EV : {sum(m['evs'])} au total (510 maximum).")
            if table and m["species"] in table and not m.get("egg"):
                growth = table[m["species"]][6]
                lv = SE.level_for_exp(growth, m["exp"])
                if m["exp"] > SE.exp_for_level(growth, 100):
                    add("warning", "Expérience au-delà du niveau 100.")
                    fx("exp", "Ramener l'expérience au maximum du niveau 100", True, "sûr")
                elif where[0] == "party" and m.get("level") and m["level"] != lv:
                    add("warning", f"Niveau {m['level']} mais expérience du niveau {lv}.")
                    fx("level", "Recalculer niveau et stats depuis l'expérience", True, "sûr")
    if issues:
        rep["mons"].append({"where": list(where), "species": m.get("species"), "name": m.get("nickname", ""),
                            "issues": issues})


def _scan_345(rep, sv, table, pockets):
    buf, off = SE._party_count_at(sv)
    n = struct.unpack_from("<I", buf, off)[0]
    if n > 6:
        keep = 0
        while keep < 6 and SE.read_mon(sv, ("party", keep))[:4] != b"\0\0\0\0":
            keep += 1
        _issue(rep, "equipe", "error", f"Équipe : {n} Pokémon annoncés (6 au maximum).")
        _fix(rep, "party_count", f"Équipe : ramener le nombre à {keep}")
    slots = [("party", i) for i in range(min(n, 6))]
    slots += [("box", b, i) for b in range(BOXES[sv.gen]) for i in range(30)]
    for where in slots:
        _scan_one(rep, sv, where, SE.read_mon(sv, where), table, pockets)


def _scan_generic(rep, sv, table, pockets):
    boxes = sv.pc()[0]
    slots = [(("party", i), m) for i, m in enumerate(sv.party())]
    slots += [(("box", b, i), m) for b, box in enumerate(boxes) for i, m in enumerate(box)]
    for where, m in slots:
        if not m:
            continue
        if m.get("bad"):
            issues = [{"level": "error", "text": "Données illisibles (somme de contrôle fausse)."}]
        else:
            issues = [{"level": "warning", "text": w[0].upper() + w[1:] + "."}
                      for w in SE.check_mon(sv.gen, m, table, pockets, sv.family)]
        if issues:
            rep["mons"].append({"where": list(where), "species": m.get("species"), "name": m.get("nickname", ""),
                                "issues": issues})


def _error_counter(rep, removed_party=()):
    out = Counter(("s", i["id"], i["text"]) for i in rep["structure"] if i["level"] == "error")
    for m in rep["mons"]:
        where = tuple(m["where"])
        if where[0] == "party":
            if where[1] in removed_party:
                continue
            where = ("party", where[1] - sum(1 for r in removed_party if r < where[1]))
        out.update(("m", where, i["text"]) for i in m["issues"] if i["level"] == "error")
    return out


def new_errors(before, after, removed_party=()):
    return +(_error_counter(after) - _error_counter(before, removed_party))


INTACT = "Réparation annulée : des données censées rester intactes auraient changé."


def _zones(raw, rep, chosen):
    gen, fam = rep["gen"], rep["family"]
    indiv = any(is_individual(f) for f in chosen)
    structure = [f for f in chosen if not is_individual(f)]
    z = []
    if gen == 3:
        for fid in structure:
            z += [(o + 0xFF6, o + 0xFF8) for o, _ in g3_slot(raw, int(fid[-1]))["sectors"]]
        if indiv:
            sv = SE.Gen3Save(raw[:0x20000])
            z += [(sv.sections[s][0], sv.sections[s][0] + 0x1000) for s in [1] + list(range(5, 14))]
    elif gen == 4:
        L = SE.GEN4_LAYOUT[fam]
        for fid in structure:
            _, _, name, copy = fid.split("_")
            start, size = L[name]
            o = int(copy) * 0x40000 + start
            z.append((o + size - 2, o + size))
        if indiv:
            sv = SE.Gen4Save(raw, fam)
            z += [(sv.blocks[n], sv.blocks[n] + L[n][1]) for n in ("general", "storage")]
    elif gen == 5:
        blocks = SE.gen5_blocks(fam)
        d = SE.GEN5_BLOCKS[fam]["backup"]
        t0, _, tchk, _ = blocks[-1]
        if structure:
            z.append((t0, tchk + 2))
        for fid in structure:
            if fid != "g5_table":
                o, _, chk, _ = blocks[int(fid.split("_")[-1])]
                z.append((o, chk + 2) if fid.startswith("g5_restore_") else (chk, chk + 2))
        if indiv:
            po, pln, pchk, _ = blocks[26]
            z += [(0x400, 0x18400), (po, pchk + 2), (t0, tchk + 2), (d, 2 * d)]
    elif gen == 2:
        sv = g2_shell(raw[:G2.SAVE_SIZE], fam)
        a, b, c = sv.L["main"]
        z += [(s, s + w1 - w0) for w0, w1, s in sv.L["blocks"]] + [(c, c + 2)]
        z += [(s, s + w1 - w0) for _, w0, w1, s in sv._backup_parts()]
        z.append((sv.L["backup_sum"], sv.L["backup_sum"] + 2))
        z += [(sv.box_base(int(f.split("_")[-1])), sv.box_base(int(f.split("_")[-1])) + 1)
              for f in chosen if f.startswith("g2_box_count_")]
    elif gen in (6, 7):
        z.append((len(raw) - 0x200, len(raw)))
    return z


def _outside(before, after, zones):
    if len(before) != len(after):
        return True
    for s in range(0, len(before), 4096):
        if before[s:s + 4096] != after[s:s + 4096]:
            for i in range(s, min(s + 4096, len(before))):
                if before[i] != after[i] and not any(a <= i < b for a, b in zones):
                    return True
    return False


def _open_345(raw, rep):
    if rep["gen"] == 3:
        return SE.Gen3Save(raw[:0x20000])
    return (SE.Gen4Save if rep["gen"] == 4 else SE.Gen5Save)(raw, rep["family"])


def _other_mons_intact(before, after, rep, chosen):
    if rep["gen"] not in (3, 4, 5) or not any(f.startswith("mon:") for f in chosen):
        return True
    targets = {_parse_where(f)[0] for f in chosen if f.startswith("mon:")}
    removed = {_parse_where(f)[0][1] for f in chosen if f.startswith("mon:party.") and f.endswith(":remove")}
    sv0, sv1 = _open_345(before, rep), _open_345(after, rep)
    buf, off = SE._party_count_at(sv0)
    n0 = min(struct.unpack_from("<I", buf, off)[0], 6)
    kept = [i for i in range(n0) if i not in removed]
    for k, i in enumerate(kept):
        if ("party", i) not in targets and SE.read_mon(sv0, ("party", i)) != SE.read_mon(sv1, ("party", k)):
            return False
    for b in range(BOXES[rep["gen"]]):
        for i in range(30):
            w = ("box", b, i)
            if w not in targets and SE.read_mon(sv0, w) != SE.read_mon(sv1, w):
                return False
    return True


def repair_bytes(raw, fix_ids, game_key=None, table=None, pockets=None):
    raw = bytes(raw)
    before = diagnose_bytes(raw, game_key, table, pockets)
    chosen = list(dict.fromkeys(fix_ids))
    if not chosen:
        return raw, before
    if before["state"] in ("vierge", "non_pris_en_charge"):
        raise ValueError("Rien à réparer dans cette sauvegarde.")
    avail = {f["id"] for f in before["fixes"]}
    unknown = [f for f in chosen if f not in avail]
    if unknown:
        raise ValueError("Correction inconnue ou plus proposée : " + ", ".join(unknown))
    if len({is_individual(f) for f in chosen}) > 1:
        raise ValueError(MIXED)
    out = _apply(raw, before, chosen, table)
    if _outside(raw, out, _zones(raw, before, chosen)) or not _other_mons_intact(raw, out, before, chosen):
        raise ValueError(INTACT)
    after = diagnose_bytes(out, game_key, table, pockets)
    removed = {_parse_where(f)[0][1] for f in chosen if f.startswith("mon:party.") and f.endswith(":remove")}
    if new_errors(before, after, removed):
        raise ValueError("Réparation annulée : elle ferait apparaître de nouvelles erreurs.")
    return out, after


def _sha(raw):
    return hashlib.sha256(raw).hexdigest()


def diagnose_file(path, game_key=None, table=None, pockets=None):
    with open(path, "rb") as f:
        raw = f.read()
    rep = diagnose_bytes(raw, game_key, table, pockets)
    rep["sha256"] = _sha(raw)
    return rep


def _write_backup(path, raw, now=None):
    base = f"{path}.avant_reparation-{time.strftime('%Y%m%d-%H%M%S', time.localtime(now))}"
    n = 1
    while True:
        cand = base if n == 1 else f"{base}-{n}"
        try:
            fd = os.open(cand, os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0))
        except FileExistsError:
            n += 1
            continue
        with os.fdopen(fd, "wb") as f:
            f.write(raw)
            f.flush()
            os.fsync(f.fileno())
        return cand


CHANGED = "La sauvegarde a changé pendant la réparation : rien n'a été écrit, relance le diagnostic."


def _replace_if_unchanged(path, out, sha256):
    fd, temporary = tempfile.mkstemp(prefix=".pklab-", dir=os.path.dirname(os.path.abspath(path)))
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(out)
            f.flush()
            os.fsync(f.fileno())
        with open(path, "rb") as f:
            if _sha(f.read()) != sha256:
                raise ValueError(CHANGED)
        os.replace(temporary, path)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def repair_file(path, sha256, fix_ids, game_key=None, table=None, pockets=None, now=None):
    with open(path, "rb") as f:
        raw = f.read()
    if _sha(raw) != sha256:
        raise ValueError("La sauvegarde a changé depuis le diagnostic : relance le diagnostic.")
    if not fix_ids:
        raise ValueError("Aucune correction choisie.")
    out, after = repair_bytes(raw, fix_ids, game_key, table, pockets)
    if out == raw:
        return {"changed": False, "backup": None, "sha256": _sha(raw), "report": after}
    backup = _write_backup(path, raw, now)
    if not os.path.exists(path + ".bak"):
        SE.atomic_write(path + ".bak", raw)
    _replace_if_unchanged(path, out, sha256)
    with open(path, "rb") as f:
        written = f.read()
    if written != out:
        raise OSError("Relecture de la sauvegarde réparée différente : copie d'avant réparation conservée.")
    report = diagnose_bytes(written, game_key, table, pockets)
    report["sha256"] = _sha(written)
    return {"changed": True, "backup": backup, "sha256": report["sha256"], "report": report}


def _apply(raw, rep, chosen, table):
    gen, fam = rep["gen"], rep["family"]
    structure = [f for f in chosen if not f.startswith("mon:") and f != "party_count"]
    mons = [f for f in chosen if f.startswith("mon:") or f == "party_count"]
    if gen == 3:
        buf = bytearray(raw)
        for fid in structure:
            slot = int(fid[-1])
            for o, sid in g3_slot(buf, slot)["sectors"]:
                size = SE.GEN3_SECTION_DATA.get(sid, 3968)
                struct.pack_into("<H", buf, o + 0xFF6, SE._g3_checksum(bytes(buf[o:o + size])))
        if mons:
            sv = SE.Gen3Save(bytes(buf[:0x20000]))
            _apply_mons(sv, mons, table)
            buf = bytearray(SE.save_bytes(sv, raw))
        return bytes(buf)
    if gen == 4:
        buf = bytearray(raw)
        for fid in structure:
            _, _, name, copy = fid.split("_")
            start, size = SE.GEN4_LAYOUT[fam][name]
            o = int(copy) * 0x40000 + start
            foot = SE.GEN4_LAYOUT[fam]["footer"]
            struct.pack_into("<H", buf, o + size - 2, SE._crc16_ccitt(bytes(buf[o:o + size - foot])))
        if mons:
            sv = SE.Gen4Save(bytes(buf), fam)
            _apply_mons(sv, mons, table)
            buf = bytearray(SE.save_bytes(sv, raw))
        return bytes(buf)
    if gen == 5:
        buf = bytearray(raw)
        blocks = SE.gen5_blocks(fam)
        d = SE.GEN5_BLOCKS[fam]["backup"]
        for fid in structure:
            if fid == "g5_table":
                continue
            o, ln, chk, mirror = blocks[int(fid.split("_")[-1])]
            if fid.startswith("g5_restore_"):
                buf[o:chk + 2] = buf[d + o:d + chk + 2]
            elif fid.startswith("g5_checksum_") and struct.unpack_from("<H", buf, mirror)[0] != SE._crc16_ccitt(
                    bytes(buf[o:o + ln])):
                raise ValueError("Correction non applicable à cette sauvegarde.")
            else:
                struct.pack_into("<H", buf, chk, SE._crc16_ccitt(bytes(buf[o:o + ln])))
            buf[mirror:mirror + 2] = buf[chk:chk + 2]
        if structure:
            for o, ln, chk, mirror in blocks[:-1]:
                if SE.gen5_block_ok(buf, 0, (o, ln, chk, mirror)):
                    buf[mirror:mirror + 2] = buf[chk:chk + 2]
            t0, tlen, tchk, _ = blocks[-1]
            struct.pack_into("<H", buf, tchk, SE._crc16_ccitt(bytes(buf[t0:t0 + tlen])))
        if mons:
            sv = SE.Gen5Save(bytes(buf), fam)
            _apply_mons(sv, mons, table)
            buf = bytearray(SE.save_bytes(sv, raw))
        return bytes(buf)
    if gen == 2:
        sv = g2_shell(raw[:G2.SAVE_SIZE], fam)
        for fid in structure:
            if fid == "g2_restore_main":
                sv._restore_from_backup()
            elif fid == "g2_party_count":
                p = sv.party_base()
                sv.raw[p] = g2_list_len(sv.raw, p, 6)
            elif fid.startswith("g2_box_count_"):
                base = sv.box_base(int(fid.split("_")[-1]))
                sv.raw[base] = g2_list_len(sv.raw, base, G2.BOX_SLOTS)
        return sv.finish() + raw[G2.SAVE_SIZE:]
    if gen in (6, 7) and structure == ["ctr_recalc"]:
        mod = G6 if gen == 6 else G7
        return bytes(mod.open_save(raw, None).finish())
    raise ValueError("Correction non applicable à cette sauvegarde.")


def _parse_where(fid):
    parts = fid.split(":")[1].split(".")
    return (parts[0], *map(int, parts[1:])), fid.split(":")[2]


def _apply_mons(sv, fids, table):
    gen = sv.gen
    if "party_count" in fids:
        buf, off = SE._party_count_at(sv)
        keep = 0
        while keep < 6 and SE.read_mon(sv, ("party", keep))[:4] != b"\0\0\0\0":
            keep += 1
        struct.pack_into("<I", buf, off, keep)
        if gen == 3:
            SE._gen3_fix_section(sv, 1)
        elif gen == 4:
            SE._gen4_fix_block(sv, "general")
        else:
            SE._gen5_fix(sv, *SE.GEN5_BLOCKS[sv.family]["party"])
    todo = [_parse_where(f) for f in fids if f != "party_count"]
    removes = sorted((w for w, k in todo if k == "remove"), key=lambda w: (w[0] != "party", w[1:]), reverse=True)
    for where, kind in todo:
        if kind != "remove":
            _apply_mon(sv, where, kind, table)
    for where in removes:
        SE.remove_mon(sv, where)


def _apply_mon(sv, where, kind, table):
    gen = sv.gen
    raw = bytearray(SE.read_mon(sv, where))
    if kind == "checksum":
        if gen == 3:
            SE.write_mon(sv, where, SE.pk3_pack(*SE.pk3_unpack(raw)))
        else:
            SE.write_mon(sv, where, SE.pk45_pack(*SE.pk45_unpack(raw)))
        return
    m = SE.decode_pk3(raw) if gen == 3 else SE.decode_pk45(raw, gen)
    if kind == "moves":
        good = [x for x in m["moves"] if x and x <= SE.MOVE_MAX[gen]]
        SE.edit_mon(sv, where, {"moves": good + [0] * (4 - len(good))}, table)
    elif kind == "item":
        SE.edit_mon(sv, where, {"item": 0}, table)
    elif kind == "exp":
        SE.edit_mon(sv, where, {"level": 100}, table)
    elif kind == "level":
        if gen == 3:
            raw[0x54] = 0
            SE.write_mon(sv, where, bytes(raw))
        else:
            head, blk, extra = SE.pk45_unpack(raw)
            extra[4] = 0
            SE.write_mon(sv, where, SE.pk45_pack(head, blk, extra))
        SE.edit_mon(sv, where, {"recalc": True}, table)
    elif kind == "pp":
        if gen == 3:
            head, sub, tail = SE.pk3_unpack(raw)
            pp = sub["A"]
        else:
            head, blk, tail = SE.pk45_unpack(raw)
            pp = blk["B"]
        for k in range(4):
            mx = _max_pp(gen, m, k) if m["moves"][k] else None
            if mx is not None and pp[8 + k] > mx:
                pp[8 + k] = mx
        SE.write_mon(sv, where, SE.pk3_pack(head, sub, tail) if gen == 3 else SE.pk45_pack(head, blk, tail))
    else:
        raise ValueError(f"Correction inconnue : {kind}")


def _ctr(rep, raw, game_key, table, pockets):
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
    if "équipe illisible" not in sv.problems:
        _scan_generic(rep, sv, table, pockets)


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


def _g4_raw_footer(raw, fam, name, copy):
    start, size = SE.GEN4_LAYOUT[fam][name]
    o = copy * 0x40000 + start
    if fam == "HGSS":
        count, fsize, magic, bid, _ = struct.unpack_from("<IIIHH", raw, o + size - 0x10)
        return count, 0, fsize == size and magic in SE.GEN4_MAGICS and bid == SE.GEN4_BLOCK_ID[name]
    count, block, fsize, magic, bid, _, _ = struct.unpack_from("<IIIIBBH", raw, o + size - 0x14)
    return count, block, fsize == size and magic in SE.GEN4_MAGICS and bid == SE.GEN4_BLOCK_ID[name]


def _g4_crc_only(raw, fam, name, copy):
    start = SE.GEN4_LAYOUT[fam][name][0]
    return not SE.gen4_block_ok(raw, fam, name, copy * 0x40000 + start) and _g4_raw_footer(raw, fam, name, copy)[2]


def _g4_order(raw, fam, name, a, b):
    ca, cb = _g4_raw_footer(raw, fam, name, a), _g4_raw_footer(raw, fam, name, b)
    return SE.counter_cmp(ca[0], cb[0]) or SE.counter_cmp(ca[1], cb[1])


def _g5_identified(raw, fam):
    blocks = SE.gen5_blocks(fam)
    d = SE.GEN5_BLOCKS[fam]["backup"]
    if not any(SE.gen5_block_ok(raw, base, blocks[-1]) for base in (0, d)):
        return False
    good = sum(1 for b in blocks[:-1] if SE.gen5_block_ok(raw, 0, b) or SE.gen5_block_ok(raw, d, b))
    return 2 * good >= len(blocks) - 1


def nds_identify(raw):
    found = [(4, f) for f in ("DP", "PT", "HGSS")
             if any(_g4_raw_footer(raw, f, n, c)[2] for n in ("general", "storage") for c in (0, 1))]
    found += [(5, f) for f in ("BW", "B2W2") if _g5_identified(raw, f)]
    return found[0] if len(found) == 1 else None


ROM_MISMATCH = "La sauvegarde ne correspond pas au jeu de la ROM associée : rien n'est modifié."


def _nds(rep, raw, game_key, table, pockets):
    if _blank(raw):
        rep["gen"] = 5 if game_key in SE.GEN5_FAMILY else 4
        return _set_blank(rep)
    found = nds_identify(raw)
    if found is None:
        return _refuse(rep, "Sauvegarde DS non reconnue.")
    gen, fam = found
    expected = SE.GEN4_FAMILY.get(game_key) or SE.GEN5_FAMILY.get(game_key)
    if game_key in SE.GEN4_FAMILY or game_key in SE.GEN5_FAMILY:
        if (gen, fam) != (4 if game_key in SE.GEN4_FAMILY else 5, expected):
            return _refuse(rep, ROM_MISMATCH)
    if gen == 4:
        return _gen4(rep, raw, fam, table, pockets)
    return _gen5(rep, raw, fam, table, pockets)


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
    table_ok = SE.gen5_block_ok(raw, 0, blocks[-1])
    for i, block in enumerate(blocks[:-1]):
        o, ln, chk, mirror = block
        c = SE._crc16_ccitt(raw[o:o + ln])
        name = g5_block_name(i)
        if c != struct.unpack_from("<H", raw, chk)[0]:
            if table_ok and struct.unpack_from("<H", raw, mirror)[0] == c:
                _issue(rep, f"g5_{i}", "error",
                       f"Bloc {name} : somme de contrôle abîmée, données intactes (confirmées par la table).")
                _fix(rep, f"g5_checksum_{i}", f"Bloc {name} : réécrire sa somme de contrôle", True, "sûr")
            elif SE.gen5_block_ok(raw, d, block):
                _issue(rep, f"g5_{i}", "error", f"Bloc {name} abîmé ; sa copie de secours est saine.")
                _fix(rep, f"g5_restore_{i}",
                     f"Bloc {name} : reprendre la copie de secours (la progression enregistrée depuis sera perdue)")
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
    _scan_345(rep, SE.Gen5Save(raw, fam), table, pockets)


def _gen4(rep, raw, fam, table, pockets):
    rep["gen"], rep["family"] = 4, fam
    if _blank(raw):
        return _set_blank(rep)
    if _g4_magic(raw, fam) == GEN4_MAGIC_KR:
        return _refuse(rep, "Sauvegarde coréenne : non prise en charge par le réparateur.")
    L = SE.GEN4_LAYOUT[fam]
    sel = SE.gen4_select(raw, fam)
    states = {}
    for name in ("general", "storage"):
        start, size = L[name]
        states[name] = ["ok" if sel["info"][name][c]["valid"] else
                        "vide" if _blank(raw[c * 0x40000 + start + size - 0x14:c * 0x40000 + start + size]) else "abime"
                        for c in (0, 1)]
    if sel["status"] in ("vide", "erreur"):
        if "abime" not in states["general"] and "ok" not in states["general"]:
            return _set_blank(rep)
        for name in ("general", "storage"):
            label = G4_NAMES[name]
            if "ok" in states[name]:
                continue
            if "abime" not in states[name]:
                _issue(rep, f"g4_{name}", "error", f"Bloc {label} absent.")
                continue
            _issue(rep, f"g4_{name}", "error",
                   f"Bloc {label} : aucune copie valide, le jeu annoncera une sauvegarde corrompue.")
            for copy in (0, 1):
                if _g4_crc_only(raw, fam, name, copy):
                    _fix(rep, f"g4_recalc_{name}_{copy}",
                         f"Bloc {label}, copie {copy + 1} : recalculer la somme de contrôle (données acceptées telles quelles)")
        if all("ok" in states[n] for n in states):
            _issue(rep, "g4_incoherent", "error", "Les blocs général et boîtes ne concordent pas : "
                                                  "le jeu annoncera une sauvegarde corrompue.")
        return
    warned = False
    for name in ("general", "storage"):
        label = G4_NAMES[name]
        active = sel[name]
        other = 1 - active
        _issue(rep, f"g4_{name}_actif", "info", f"Bloc {label} : copie {active + 1} valide, c'est celle que le jeu charge.")
        if states[name][other] != "abime":
            continue
        if _g4_order(raw, fam, name, other, active) > 0:
            warned = True
            rep["state"] = "secours"
            _issue(rep, f"g4_{name}_{other}", "warning",
                   f"Bloc {label} : la copie la plus récente ({other + 1}) est abîmée, le jeu chargera la précédente "
                   "et la progression enregistrée depuis sera perdue.")
            if _g4_crc_only(raw, fam, name, other):
                _fix(rep, f"g4_recalc_{name}_{other}",
                     f"Bloc {label}, copie {other + 1} : recalculer la somme de contrôle (données acceptées telles quelles)")
        else:
            _issue(rep, f"g4_{name}_{other}", "info",
                   f"Bloc {label} : ancienne copie {other + 1} abîmée, sans conséquence.")
    if not warned and any(sel[n] != sel["newest"][n] for n in ("general", "storage")):
        rep["state"] = "secours"
        _issue(rep, "g4_incoherent", "warning", "Les copies les plus récentes des blocs général et boîtes ne concordent "
                                                "pas : le jeu chargera la sauvegarde précédente.")
    sv = SE.Gen4Save(raw, fam)
    if not sv.problems:
        _scan_345(rep, sv, table, pockets)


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
    if any(raw[o + 6:o + 8] == b"\0\0" for s in slots for o, sid in s["sectors"] if sid == 0):
        return _refuse(rep, "Sauvegarde japonaise : non prise en charge par le réparateur.")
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
    _scan_345(rep, sv, table, pockets)

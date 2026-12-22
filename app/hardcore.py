import json

from paths import res
from pokedata import NATURES

CATS = ("Regular", "Important", "Boss")
AI_SMART = 7
SE, NVE, NONE = 2.0, 0.5, 0.0
CHART = {0: ((), (5, 8), (7,)), 1: ((0, 5, 8, 14, 16), (2, 3, 6, 13, 17), (7,)), 2: ((1, 6, 11), (5, 8, 12), ()),
         3: ((11, 17), (3, 4, 5, 7), (8,)), 4: ((3, 5, 8, 9, 12), (6, 11), (2,)), 5: ((2, 6, 9, 14), (1, 4, 8), ()),
         6: ((11, 13, 16), (1, 2, 3, 7, 8, 9, 17), ()), 7: ((7, 13), (16,), (0,)), 8: ((5, 14, 17), (8, 9, 10, 12), ()),
         9: ((6, 8, 11, 14), (5, 9, 10, 15), ()), 10: ((4, 5, 9), (10, 11, 15), ()),
         11: ((4, 5, 10), (2, 3, 6, 8, 9, 11, 15), ()), 12: ((2, 10), (11, 12, 15), (4,)), 13: ((1, 3), (8, 13), (16,)),
         14: ((2, 4, 11, 15), (8, 9, 10, 14), ()), 15: ((15,), (8,), (17,)), 16: ((7, 13), (1, 16, 17), ()),
         17: ((1, 15, 16), (3, 8, 9), ())}
BANNED = {12, 32, 90, 329, 49, 82, 104, 107, 165, 120, 153, 156, 214, 226, 164, 182, 197, 203, 264, 138, 173, 387, 562, 485,
          363, 374, 255, 237, 117, 118, 144, 160, 166, 18, 46, 100, 150, 194, 195, 262, 271, 415, 361, 461, 516, 217, 218, 68,
          243, 368, 99, 206, 283, 180, 288, 252, 432, 229, 511, 704}
FACTOR = {63: .5, 307: .5, 308: .5, 338: .5, 416: .5, 439: .5, 459: .5, 711: .5, 13: .45, 76: .45, 130: .45, 143: .45, 19: .65,
          91: .7, 291: .7, 340: .65, 467: .75, 553: .45, 554: .45, 669: .45, 566: .7, 37: .85, 80: .85, 200: .85, 205: .4, 301: .4,
          248: .45, 353: .45, 389: .85, 315: .8, 434: .8, 437: .8, 354: .8, 276: .9, 284: .85, 323: .85, 263: .8, 36: .8,
          38: .85, 66: .8, 394: .9, 413: .9, 344: .9, 452: .85, 457: .8, 528: .9, 543: .85, 26: .85, 136: .85, 120: 0, 720: .6,
          371: .8, 419: .85, 279: .8, 210: .6, 253: .7, 117: 0, 98: 1.15, 183: 1.15, 245: 1.2, 418: 1.15, 425: 1.15, 420: 1.15,
          453: 1.15, 410: 1.15, 167: 2, 3: 3, 4: 3, 31: 3, 42: 3, 131: 3, 140: 3, 154: 3, 198: 3, 292: 3, 331: 3, 333: 3, 350: 3,
          541: 3, 24: 2, 41: 2, 155: 2, 458: 2, 530: 2, 544: 2, 594: 3}
FIXED = {69: 60, 101: 60, 67: 60, 447: 60, 360: 55, 216: 90, 484: 65, 535: 65, 486: 60, 462: 60, 175: 0, 179: 0}
PHYS_BOOST = (504, 349, 508, 489, 14, 339, 468, 526, 336, 174)
SPEC_BOOST = (504, 294, 483, 417, 347, 526, 74)
SLEEP = (147, 464, 79, 142, 95, 47, 281, 320)
CRIPPLE = (261, 86, 92, 73, 78, 137, 109, 77, 186, 390)
RECOVER = (303, 105, 355, 135, 208, 456, 659, 236, 235, 234)
FIELD = (446, 191, 113, 115, 366, 213)
CHOICE = {186, 220, 297, 287}
ATTACK_ONLY = CHOICE | {640}
BAD_ITEMS = {272, 273}
ORB_ABILITIES = {62, 63, 90, 95, 98, 137, 138}
NEVER = {118, 144, 165, 166, 182, 197, 203, 214, 218, 226, 237, 264, 266, 270, 271, 361, 366, 415, 432, 461,
         469, 476, 501, 502, 505, 511, 516, 588, 596, 597, 661, 671}
ORDER = {"Boss": 2, "Important": 1, "Regular": 0}
_DATA = {}


def _load():
    if not _DATA:
        with open(res("data", "strat_sets.json"), encoding="utf-8") as f:
            _DATA.update(json.load(f))
    return _DATA


def effect(gen, attack, defend):
    if attack not in CHART or defend == 17 and gen < 6:
        return 1.0
    good, weak, none = CHART[attack]
    if defend in none:
        return NONE
    if defend in good:
        return SE
    if defend in weak or gen < 6 and attack in (7, 16) and defend == 8:
        return NVE
    return 1.0


def team_size(cat, count, level):
    if cat == "Boss":
        want = count if level < 10 else min(4, count + 1) if level < 22 else 5 if level < 36 else 6
    elif cat == "Important" and level >= 20:
        want = min(6, count + 1) if count < 5 else count
    else:
        want = count
    return max(count, min(6, want))


def trainer_iv(level):
    return max(0, min(31, round((level - 3) * 31 / 47)))


def iv_byte(iv):
    return -(-iv * 255 // 31)


def iv_byte6(old, iv):
    return max(old & 31, iv)


def class_dvs(old, level):
    dv = round(trainer_iv(level) * 15 / 31)
    atk, dfn, spe, spc = (max(dv, x) for x in (old[0] >> 4, old[0] & 15, old[1] >> 4, old[1] & 15))
    if dfn == spe == spc == 10 and atk & 2:
        dfn = 11
    return bytes([atk << 4 | dfn, spe << 4 | spc])


def level_caps(steps, level_of):
    out = []
    for step in steps:
        lv = max([level_of(t) or 0 for t in step] or [0])
        out.append(max(lv, out[-1] if out else 1))
    return out


def apply_cap(module, key, target, level_of, log):
    lines = []
    out = module.patch(target, key, level_caps(module.STEPS[key], level_of), lines)
    log.extend(x.replace("Level cap", "Niveau maximum") for x in lines)
    return out


def bosses(module, key):
    return {t for step in module.STEPS.get(key, ()) for t in step}


class Brain:
    def __init__(self, g, gen, tm_moves, opts, rng, max_species, max_move, pre, forms=None, vanilla_moves=True):
        data = _load()[str(gen)]
        self.g, self.gen, self.rng, self.max_species, self.max_move = g, gen, rng, max_species, max_move
        self.tm, self.pre, self.forms = dict(tm_moves or {}), pre, forms or (lambda s, f: s)
        self.sets, self.types0, self.items, self.boost = data["sets"], data["types"], data["items"], data["boost"]
        self.vanilla = vanilla_moves
        self.metronome = opts.get("learnsets") == "metronome"
        self.ntypes = 18 if gen >= 6 else 17
        self.kids = {}
        for child, parent in pre.items():
            self.kids.setdefault(parent, []).append(child)
        weak = set() if gen >= 4 else {216}
        self.banned = BANNED | set(getattr(g, "banned_moves", ())) | weak
        self.never = NEVER | weak
        self.cache, self._common = {}, None

    def move(self, m):
        if m not in self.cache:
            self.cache[m] = self.g.move(m)
        return self.cache[m]

    def types(self, idx):
        a, b = self.g.types(idx)
        return [a] if a == b else [a, b]

    def _line(self, s):
        out = [s]
        while out[-1] in self.pre and self.pre[out[-1]] not in out and len(out) < 4:
            out.append(self.pre[out[-1]])
        return out

    def strat_sets(self, s, form, idx):
        if not self.vanilla or s > len(self.types0):
            return []
        if not form and sorted(set(self.types(idx))) != sorted(set(self.types0[s - 1])):
            return []
        key, seen = f"{s}-{form}" if form else str(s), {s}
        if key in self.sets:
            return self.sets[key]
        if form:
            return []
        todo = list(self.kids.get(s, ()))
        while todo:
            x = todo.pop(0)
            if x not in seen:
                seen.add(x)
                if str(x) in self.sets:
                    same = set(self.types0[s - 1]) <= set(self.types0[x - 1]) if x <= len(self.types0) else False
                    if same:
                        return self.sets[str(x)]
                todo += self.kids.get(x, [])
        return []

    def legal(self, s, idx):
        pool = {m for m, _ in self.g.learnset(idx)}
        for x in self._line(s)[1:]:
            pool |= {m for m, _ in self.g.learnset(x)}
        bits = self.g.tm_bits(idx)
        pool |= {m for b, m in self.tm.items() if bits >> b & 1}
        return {m for m in pool if 0 < m <= self.max_move and m not in self.banned}

    def common(self):
        if self._common is None:
            count = {}
            for s in range(1, self.max_species + 1):
                for m in {m for m, _ in self.g.learnset(s)}:
                    count[m] = count.get(m, 0) + 1
            pool = {m for m, n in count.items() if n >= 5} | set(self.tm.values())
            self._common = {}
            for m in sorted(pool):
                if 0 < m <= self.max_move and m not in self.banned and self.move(m)["cat"]:
                    self._common.setdefault(self.move(m)["type"], []).append(m)
        return self._common

    def own_type_moves(self, legal, types, atk, spa):
        out = set()
        for t in types:
            if any(self.move(m)["type"] == t and self.damage(m, types, atk, spa) > 0 for m in legal):
                continue
            known = [m for m in self.common().get(t, ()) if self.raw_power(m) <= 100]
            best = max(known, key=lambda m: self.damage(m, types, atk, spa), default=None)
            if best:
                out.add(best)
        return out

    def damage(self, m, types, atk, spa):
        d = self.move(m)
        if d["cat"] == 0 and m not in FIXED:
            return 0.0
        power = d["power"] if d["power"] > 1 else FIXED.get(m, 0)
        acc = d["acc"] if 0 < d["acc"] <= 100 else 100
        stat = atk if d["cat"] == 1 else spa
        flat = m in (69, 101)
        return power * FACTOR.get(m, 1) * (1 if flat else 1.5 if d["type"] in types else 1) * (acc / 100) ** 1.5 \
            * (.9 if flat else stat / max(atk, spa, 1))

    def raw_power(self, m):
        d = self.move(m)
        return d["power"] * (FACTOR.get(m, 1) if FACTOR.get(m, 1) >= 2 else 1)

    def build(self, s, form, used_items=None):
        idx = self.forms(s, form)
        st = self.g.stats(idx)
        hp, atk, dfn, spe, spa, spd = st[0], st[1], st[2], st[3], st[4], st[5] if len(st) > 5 else st[4]
        types = self.types(idx)
        sets = self.strat_sets(s, form, idx)
        wanted, more, set_items, nature, ability, role = self.rng.choice(sets) if sets else ([], [], [], -1, 0, "")
        out = {"item": 0, "nature": max(nature, 0), "ability": None}
        if self.metronome:
            out["moves"] = [118, 0, 0, 0]
            return out
        moves = self.usable(wanted)
        if wanted:
            moves += [m for m in self.usable(more) if m not in moves][:4 - len(moves)]
        if len(moves) < 4:
            pool = set(self.usable(more))
            if not wanted and pool:
                moves += self.choose(pool, moves, role, types, atk, spa, dfn + spd + hp)
                moves += [m for m in self.usable(more) if m not in moves][:4 - len(moves)]
            if len(moves) < 4:
                legal = self.legal(s, idx)
                legal |= self.own_type_moves(legal, types, atk, spa)
                moves += self.choose(legal, moves, role, types, atk, spa, dfn + spd + hp)
            if len(moves) < 4:
                moves += [m for m in self.fallback(idx) if m not in moves][:4 - len(moves)]
        if nature < 0:
            kinds = [self.move(m)["cat"] for m in moves]
            physical, special = kinds.count(1), kinds.count(2)
            if physical == special:
                physical, special = atk, spa
            mixed = 1 in kinds and 2 in kinds
            out["nature"] = self.nature(role, physical > special, mixed, dfn, spd, spe)
        out["moves"] = (moves or [33]) + [0] * (4 - len(moves or [33]))
        slots = self.g.abilities(idx) if ability else []
        if ability in slots:
            out["ability"] = slots.index(ability)
        if used_items is not None:
            out["item"] = self.item(set_items, moves, types, st, s, used_items, ability if ability in slots else 0)
        return out

    def usable(self, moves):
        return [m for m in moves if 0 < m <= self.max_move and m not in self.never]

    def choose(self, legal, have, role, types, atk, spa, bulk):
        score = {m: self.damage(m, types, atk, spa) for m in legal}
        score = {m: v for m, v in score.items() if v > 0 and m not in have}
        room = 4 - len(have)
        calm = [m for m in have if self.move(m)["cat"] == 0]
        status = [] if calm else [m for m in self.status(legal, role, types, score, atk, spa, bulk) if m not in have][:room]
        attacks = self.attacks(score, types, room - len(status), have)
        if status and status[0] in PHYS_BOOST + SPEC_BOOST:
            kind = {self.move(m)["cat"] for m in have + attacks}
            if status[0] in PHYS_BOOST and status[0] not in SPEC_BOOST and 1 not in kind \
                    or status[0] in SPEC_BOOST and status[0] not in PHYS_BOOST and 2 not in kind:
                status = status[1:]
                attacks = self.attacks(score, types, room - len(status), have)
        out = attacks + status
        if len(out) < room:
            seen = {self.move(m)["type"] for m in have + out if self.move(m)["cat"]}
            top = max(score.values(), default=0)
            fresh = [m for m in score if self.move(m)["type"] not in seen and score[m] >= top * 0.4]
            out += sorted(fresh, key=lambda m: (-score[m], m))[:1]
            if len(out) < room:
                out += [m for m in self.status(legal, "Staller", types, score, atk, spa, bulk) if m not in have + out][:1]
        rest = sorted((m for m in score if m not in out), key=lambda m: (-score[m], m))
        return out + rest[:room - len(out)]

    def fallback(self, idx):
        seen = []
        for m, _ in self.g.learnset(idx):
            if m not in seen and 0 < m <= self.max_move:
                seen.append(m)
        return sorted(seen[::-1], key=lambda m: m in self.banned)

    def attacks(self, score, types, n, have=()):
        weak = {t: 1.0 for t in range(self.ntypes)}
        for t in weak:
            e = 1.0
            for mine in types:
                e *= effect(self.gen, t, mine)
            if e > 1:
                weak[t] = 2.2
        best, out, kinds = dict.fromkeys(weak, 0.0), [], set()
        top = max(score.values(), default=0)
        for m in have:
            d = self.move(m)
            if d["cat"]:
                kinds.add(d["type"])
                for x in best:
                    best[x] = max(best[x], top * effect(self.gen, d["type"], x))
        while len(out) < n:
            gain, pick = 0, None
            for m in sorted(score):
                t = self.move(m)["type"]
                if m in out or t in kinds:
                    continue
                stab = 1.25 if not out and not kinds and t in types else 1
                v = stab * sum(w * max(0.0, score[m] * effect(self.gen, t, d) - best[d]) for d, w in weak.items())
                if v > gain:
                    gain, pick = v, m
            if pick is None:
                break
            t = self.move(pick)["type"]
            out.append(pick)
            kinds.add(t)
            for d in best:
                best[d] = max(best[d], score[pick] * effect(self.gen, t, d))
        return out

    def status(self, legal, role, types, score, atk, spa, bulk):
        if not score or role in ("Staller", "Bulky Support", "Bulky Setup", "Fast Support"):
            slots = 2
        else:
            slots = 0 if role in ("Wallbreaker", "Fast Attacker", "AV Pivot") else 1
        boost = PHYS_BOOST if atk > spa else SPEC_BOOST
        if 7 in types:
            boost = tuple(m for m in boost if m != 174)
        tough = [RECOVER, CRIPPLE] if bulk >= 260 else [CRIPPLE, RECOVER]
        groups = [boost, SLEEP] + tough + [FIELD]
        if role in ("Staller", "Bulky Support", "Fast Support"):
            groups = tough + [FIELD, SLEEP, boost]
        out = []
        for g in groups:
            if len(out) < slots:
                pick = next((m for m in g if m in legal and self.move(m)["cat"] == 0), None)
                if pick:
                    out.append(pick)
        return out

    def nature(self, role, physical, mixed, dfn, spd, spe):
        if role in ("Staller", "Bulky Support"):
            if mixed:
                return 7 if dfn >= spd else 22
            return (8 if physical else 5) if dfn >= spd else (23 if physical else 20)
        fast = spe >= 85 and role not in ("Bulky Attacker", "Bulky Setup", "Wallbreaker", "AV Pivot")
        if mixed:
            return (14 if fast else 4) if physical else (11 if fast else 19)
        return (13 if fast else 3) if physical else (10 if fast else 15)

    def item(self, set_items, moves, types, st, s, used, ability):
        it = self.items
        attack = [m for m in moves if m and self.move(m)["cat"]]
        status = len(attack) < len(moves)
        cands = list(set_items)
        main = self.move(attack[0])["type"] if attack else None
        booster = self.boost[main] if main is not None and main < len(self.boost) else 0
        if self.gen >= 4 and len(attack) == 4:
            cands += [it.get("life-orb"), it.get("expert-belt")]
        bulky = st[0] + st[2] + (st[5] if len(st) > 5 else st[4]) >= 250
        cands += [it.get("leftovers"), booster] if bulky else [booster, it.get("leftovers")]
        cands += [it.get("lum-berry"), it.get("sitrus-berry")]
        ok = []
        for i in cands:
            if not i or i in ok:
                continue
            if i in ATTACK_ONLY and (status or len(attack) < 4 or self.gen == 3 and i == 186 and
                                     any(self.move(m)["cat"] != 1 for m in attack)):
                continue
            if self.gen >= 4 and (i == 220 and any(self.move(m)["cat"] != 1 for m in attack)
                                  or i == 297 and any(self.move(m)["cat"] != 2 for m in attack)
                                  or i == 281 and 3 not in types or i == 538 and s not in self.kids
                                  or i in BAD_ITEMS and ability not in ORB_ABILITIES):
                continue
            ok.append(i)
        pick = ok[0] if ok and ok[0] in set_items[:1] else next((i for i in ok if i not in used), ok[0] if ok else 0)
        used.add(pick)
        return pick


def theme_pool(pool, types_of, species):
    shared = None
    for s in species:
        t = set(types_of(s))
        shared = t if shared is None else shared & t
    if not shared or len(species) < 2:
        return pool
    same = [x for x in pool if shared & set(types_of(x))]
    return same if len(same) >= 8 else pool


def insert_at(count):
    return max(0, count - 1)


def summary(log, trainers, mons, items, added, skipped=0, notes=()):
    text = (f"Mode Hardcore : {trainers} dresseurs, {mons} Pokémon aux IV progressifs, sets de stratégie selon les types, "
            f"IA renforcée, {items} objets tenus, {added} Pokémon en plus")
    if skipped:
        text += f", {skipped} dresseurs sans attaques choisies faute de place"
    log.append(text + "".join(" ; " + n for n in notes))


def tm_map(g, labels, base):
    labels = dict(labels or {})
    if not labels:
        for sp in (base or {}).get("species", {}).values():
            for lab, mv in sp.get("tm", []):
                labels.setdefault(lab, mv)
    return {int(lab[2:]) - 1 + (0 if lab.startswith("CT") else g.tm_count): mv for lab, mv in labels.items()
            if lab[:2] in ("CT", "CS") and lab[2:].isdigit()}


def form_index(entry, limit):
    def index(s, form):
        if not form:
            return s
        b = entry(s)
        first = b[0x1C] | b[0x1D] << 8
        at = first + form - 1
        return at if first and form < b[0x20] and at < limit else s
    return index


class Hardcore:
    def __init__(self, g, gen, labels, base, opts, rng, max_species, max_move, pre, pool, bst, pick, forms=None):
        vanilla = not any(opts.get(k) for k in ("movePower", "moveTypes", "moveCategory"))
        self.brain = Brain(g, gen, tm_map(g, labels, base), opts, rng, max_species, max_move, pre, forms, vanilla)
        self.pool, self.bst, self.pick, self.rng, self.base = pool, bst, pick, rng, base or {}
        self.trainers = self.mons = self.items = self.added = self.skipped = 0
        self.lines, self.trailer = [], None

    def grow(self, cat, mons, make):
        top = max(m["lv"] for m in mons)
        want = team_size(cat, len(mons), top)
        species = [m["s"] for m in mons if 0 < m["s"] <= self.brain.max_species]
        if want <= len(mons) or not species:
            return
        pool = theme_pool(self.pool, self.brain.types, species)
        while len(mons) < want:
            old = self.rng.choice(species)
            s = self.pick(self.rng, pool, self.bst, old, True, {m["s"] for m in mons})
            mon = make(s, max(1, top - 1))
            mon.update(s=s, form=0, lv=max(1, top - 1))
            mons.insert(insert_at(len(mons)), mon)
            self.added += 1

    def equip(self, cat, mons, label=""):
        used, text = set(), []
        top = max((m["lv"] & 0xFF for m in mons), default=0)
        ace = max((i for i, m in enumerate(mons) if m["lv"] & 0xFF == top), default=0) if cat == "Boss" else -1
        for i, m in enumerate(mons):
            m["ivs"] = 31 if i == ace else trainer_iv(m["lv"] & 0xFF)
            if not 0 < m["s"] <= self.brain.max_species:
                m["moves"] = m.get("moves") or [33, 0, 0, 0]
                continue
            b = self.brain.build(m["s"], m.get("form", 0), used)
            m["moves"], m["nature"], m["ability"] = b["moves"], b["nature"], b["ability"]
            m["item"] = b["item"] or m.get("item") or 0
            self.items += bool(b["item"])
            self.mons += 1
            text.append(self.describe(m))
        self.trainers += 1
        if cat == "Boss" and label:
            self.lines.append(f"  {label}")
            self.lines += ["    " + x for x in text]

    def describe(self, m):
        name = self.base.get("species", {}).get(str(m["s"]), {}).get("name", f"#{m['s']}")
        moves = [(self.base.get("moves", {}).get(str(x)) or [f"#{x}"])[0] for x in m["moves"] if x]
        item = self.base.get("items", {}).get(str(m["item"]), f"objet {m['item']}") if m["item"] else ""
        extra = [f"IV {m['ivs']}", NATURES.get(m["nature"] + 1)] if self.brain.gen > 2 else []
        if m["ability"] is not None:
            ids = self.brain.g.abilities(self.brain.forms(m["s"], m.get("form", 0)))
            extra.append(_load()["abilities"].get(str(ids[m["ability"]])))
        extra = ", ".join(x for x in extra if x)
        return f"{name} Nv{m['lv']}" + (f" @ {item}" if item else "") + (f" ({extra})" if extra else "") + " : " + ", ".join(moves)

    def report(self, log, *notes):
        summary(log, self.trainers, self.mons, self.items, self.added, self.skipped, notes)
        return ["  Équipes du mode Hardcore"] + self.lines if self.lines else []

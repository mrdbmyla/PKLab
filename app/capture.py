import math
import os
import struct
import threading

from mon_weights import weight as mon_weight

GEN3_BALLS = set(range(1, 13))
GEN3_WATER, GEN3_BUG = 11, 6

_lock = threading.Lock()
_cache = {}


def _find_all(r, pat):
    out, i = [], r.find(pat)
    while i != -1:
        out.append(i)
        i = r.find(pat, i + 1)
    return out


def _gen3_table(rom_path):
    with open(rom_path, "rb") as f:
        r = f.read()
    hits = _find_all(r, bytes([45, 49, 49, 45, 65, 65, 12, 3, 45]))
    if len(hits) != 1:
        return None
    base = hits[0] - 28
    nd = _find_all(r, b"".join(struct.pack("<H", i) for i in range(1, 252)))
    if len(nd) != 1:
        return None
    int_of = {}
    for i in range(1, 412):
        n = struct.unpack_from("<H", r, nd[0] + 2 * (i - 1))[0]
        if 1 <= n <= 386:
            int_of[n] = i
    out = {}
    for n, i in int_of.items():
        o = base + 28 * i
        out[n] = (r[o + 8], r[o + 6], r[o + 7])
    return out


def gen3_species(rom_path, species):
    if not rom_path:
        return None
    key = os.path.normcase(os.path.abspath(rom_path))
    with _lock:
        if key not in _cache:
            try:
                _cache[key] = _gen3_table(rom_path)
            except (OSError, ValueError, struct.error):
                _cache[key] = None
        t = _cache[key]
    return t.get(species) if t else None


def _gen3_prob(rate, mult10, hp, hpmax, status):
    odds = rate * mult10 // 10 * (hpmax * 3 - hp * 2) // (3 * hpmax)
    if status & 0x27:
        odds *= 2
    elif status & 0xD8:
        odds = odds * 15 // 10
    if odds > 254:
        return 1.0
    if odds <= 0:
        return 0.0
    b = 1048560 // math.isqrt(math.isqrt(16711680 // odds))
    return min(1.0, (b / 65536) ** 4)


def gen3_status_name(status):
    if status & 0x7:
        return "slp"
    if status & 0x20:
        return "frz"
    if status & 0x88:
        return "psn"
    if status & 0x10:
        return "brn"
    if status & 0x40:
        return "par"
    return None


FISH = {"oldRod", "goodRod", "superRod", "fishing", "fishSpots"}


def where_met(species, level, encounters):
    cats = set()
    for cat, rows in (encounters or {}).items():
        for r in rows:
            if r.get("species") == species and (r.get("minLevel") or 0) <= level <= (r.get("maxLevel") or 100):
                cats.add("fish" if cat in FISH else "surf" if cat in ("water", "waterSpots") else "land")
    return cats


def is_night(gen, hour, month=1):
    if gen == 5:
        start, end = ((20, 5), (21, 4), (20, 6), (19, 7))[(month - 1) % 4]
    elif gen == 7:
        start, end = 18, 6
    else:
        start, end = 20, 4
    return hour >= start or hour < end


def pid_gender(pid, ratio):
    if pid is None or ratio is None or ratio == 255:
        return None
    if ratio in (0, 254):
        return "F" if ratio else "M"
    return "F" if pid & 0xFF < ratio else "M"


def _timer(gen, turns):
    return min(4.0, (10 + turns) / 10) if gen <= 4 else min(4.0, 1 + turns * 1229 / 4096)


def gen3_odds(rom_path, species, level, hp, hpmax, status, balls, owned, env=None):
    info = gen3_species(rom_path, species)
    if not info or not hpmax:
        return None
    rate, t1, t2 = info
    status = status or 0
    env = env or {}
    turns = env.get("turns")
    if env.get("safari"):
        balls, rate = [[5, 0]], rate * 100 // 1275 * 1275 // 100
    out = []
    for item, qty in balls or []:
        if item not in GEN3_BALLS or qty <= 0 and not env.get("safari"):
            continue
        note = why = None
        if item == 1:
            p = 1.0
        else:
            if item == 2:
                m = 20
            elif item in (3, 5):
                m = 15
            elif item == 6:
                m = 30 if GEN3_WATER in (t1, t2) or GEN3_BUG in (t1, t2) else 10
            elif item == 8:
                m = max(10, 40 - level) if level < 40 else 10
            elif item == 9:
                if owned is None:
                    m, note = 10, "unknown"
                else:
                    m = 30 if species in owned else 10
            elif item == 10:
                if turns is None:
                    m, note = 10, "turn1"
                else:
                    m, why = min(40, 10 + turns), "turn"
            elif item == 7:
                if env.get("underwater") is None:
                    m, note = 10, "dry"
                elif env["underwater"]:
                    m, why = 35, "under"
                else:
                    m = 10
            else:
                m = 10
            if item == 5 and env.get("safari"):
                note = "safari"
            p = _gen3_prob(rate, m, max(0, min(hp, hpmax)), hpmax, status)
        out.append({"item": item, "qty": qty, "pct": round(p * 100, 1), "note": note, "why": why})
    return {"gen": 3, "rate": rate, "status": gen3_status_name(status), "turn": None if turns is None else turns + 1, "balls": out}


GEN2_BALLS = {1, 2, 4, 5, 0x9D, 0x9F, 0xA0, 0xA1, 0xA4, 0xA5, 0xA6, 0xB1}


def _gen2_table(rom_path):
    import save_gen2
    with open(rom_path, "rb") as f:
        r = f.read()
    o = save_gen2.base_stats_offset(r)
    out = {}
    for n in range(1, 252):
        e = o + 32 * (n - 1)
        if r[e] != n:
            return None
        out[n] = (r[e + 9], r[e + 7], r[e + 8], r[e + 13])
    return out


def gen2_species(rom_path, species):
    if not rom_path:
        return None
    key = "g2:" + os.path.normcase(os.path.abspath(rom_path))
    with _lock:
        if key not in _cache:
            try:
                _cache[key] = _gen2_table(rom_path)
            except (OSError, ValueError, IndexError):
                _cache[key] = None
        t = _cache[key]
    return t.get(species) if t else None


def _gen2_final(rate, hp, hpmax, status):
    b, c = 3 * hpmax, 2 * hp
    if b > 0xFF:
        b, c = b >> 2, c >> 2
        if c & 0xFF == 0:
            c = 1
    e = b & 0xFF
    if e == 0:
        return None
    q = (rate * ((e - c) & 0xFF) // e) & 0xFF
    if q == 0:
        q = 1
    if status & 0x27:
        q = min(255, q + 10)
    return q


def gen2_status_name(status):
    if status & 0x7:
        return "slp"
    if status & 0x20:
        return "frz"
    return None


GEN2_FAST = {81, 88, 114}


def gen2_gender(rom_path, species, ivs):
    info = gen2_species(rom_path, species)
    if not info or not ivs or info[3] == 255:
        return None
    if info[3] in (0, 254):
        return "F" if info[3] else "M"
    return "F" if (ivs["atk"] << 4 | ivs["spe"]) <= info[3] else "M"


def _level_mult(level, lead, strict=True):
    if strict:
        return 8 if lead // 4 > level else 4 if lead // 2 > level else 2 if lead > level else 1
    return 8 if lead // 4 >= level else 4 if lead // 2 >= level else 2 if lead > level else 1


def gen2_odds(rom_path, species, hp, hpmax, status, balls, env=None):
    info = gen2_species(rom_path, species)
    if not info or not hpmax:
        return None
    rate = info[0]
    status = status or 0
    env = env or {}
    lead, level = env.get("lead"), env.get("level")
    if env.get("contest"):
        balls = [[0xB1, 0]]
    out = []
    for item, qty in balls or []:
        if item not in GEN2_BALLS or qty <= 0 and not env.get("contest"):
            continue
        note = why = None
        if item == 1:
            p = 1.0
        else:
            b = rate
            if item == 2:
                b = min(255, b * 2)
            elif item in (4, 0xB1):
                b = min(255, b + (b >> 1))
            elif item == 0xA0:
                if env.get("fish"):
                    b, why = min(255, b * 3), "fish"
                elif env.get("fish") is None:
                    note = "lure"
            elif item == 0x9D:
                w = mon_weight(species)
                hi = w >> 8
                b = max(1, b - 20) if hi < 4 else min(255, b + (0 if hi < 8 else 20 if hi < 12 else 30 if hi < 16 else 40))
                why = "weight"
            elif item == 0xA1:
                if species in GEN2_FAST:
                    b = min(255, b * 4)
            elif item == 0xA6:
                if lead is None:
                    note = "nobonus"
                elif lead["species"] == species and lead.get("gender") and lead["gender"] == env.get("gender"):
                    b, why = min(255, b * 8), "same"
            if item == 0x9F:
                if lead is None or not level:
                    note = "level"
                else:
                    b, why = min(255, b * _level_mult(level, lead["level"])), "lvl"
                f = b
            else:
                f = _gen2_final(b, max(0, min(hp, hpmax)), hpmax, status)
            if f is None:
                continue
            p = (f + 1) / 256
        out.append({"item": item, "qty": qty, "pct": round(p * 100, 1), "note": note, "why": why})
    return {"gen": 2, "rate": rate, "status": gen2_status_name(status), "balls": out}


MODERN_MAX = {4: 493, 5: 649, 6: 721}
WATER, BUG = 10, 6
MOON4 = {29, 30, 31, 32, 33, 34, 35, 36, 173, 39, 40, 174, 300, 301}
MOON7 = {30, 33, 35, 39, 300, 517}
ULTRA_BEASTS = {793, 794, 795, 796, 797, 798, 799, 803, 804, 805, 806}
BALLS4 = set(range(1, 17))
BALLS_HGSS = BALLS4 | set(range(492, 501))
BALLS5 = BALLS4 | {576}
BALLS67 = BALLS4 | set(range(492, 501)) | {576, 851}


def _modern_table(rom_path, game_key):
    if rom_path.lower().endswith(".nds"):
        import randomizer as R
        import randomizer_gen4 as R4
        if game_key in R4.PATHS4:
            path, top = R4.PATHS4[game_key]["personal"], 493
        elif game_key in R.GAME_FAMILY:
            path, top = R.PATHS[R.GAME_FAMILY[game_key]]["personal"], 649
        else:
            return None
        with open(rom_path, "rb") as f:
            rom = bytearray(f.read())
        spans = R.narc_spans(rom, path)
        return {n: (rom[spans[n][0] + 8], rom[spans[n][0] + 6], rom[spans[n][0] + 7], rom[spans[n][0] + 3],
                    rom[spans[n][0] + (16 if top == 493 else 18)])
                for n in range(1, top + 1) if n < len(spans) and spans[n][1] - spans[n][0] >= 19}
    import ctr_rom
    import randomizer_gen6 as G6R
    import randomizer_gen7 as G7R
    if game_key in G6R.FAMILY:
        ppath, psize = G6R.PERSONAL[G6R.FAMILY[game_key]]
        top = 721
    elif game_key in G7R.FAMILY:
        fam = G7R.FAMILY[game_key]
        ppath, psize, top = G7R.GARCS[fam]["personal"], 0x54, G7R.MAX[fam]
    else:
        return None
    fs = ctr_rom.RomFS(rom_path)
    try:
        blob = ctr_rom.garc(fs.read(ppath))[-1]
    finally:
        try:
            fs.f.close()
        except Exception:
            pass
    return {n: (blob[psize * n + 8], blob[psize * n + 6], blob[psize * n + 7], blob[psize * n + 3], blob[psize * n + 18])
            for n in range(1, top + 1) if psize * n + 19 <= len(blob)}


def modern_species(rom_path, game_key, species):
    if not rom_path or not game_key:
        return None
    key = "m:" + game_key + ":" + os.path.normcase(os.path.abspath(rom_path))
    with _lock:
        if key not in _cache:
            try:
                _cache[key] = _modern_table(rom_path, game_key)
            except Exception:
                _cache[key] = None
        t = _cache[key]
    return t.get(species) if t else None


def _q(x):
    return math.floor(x * 4096 + 0.5)


def _gen5_x(rate, b4096, hp, hpmax, s4096):
    m3 = 3 * hpmax
    v = (m3 - 2 * hp) * rate * b4096
    v = v // m3
    v = (v * s4096 + 2048) // 4096
    return v / 4096


def _crit_p(caught):
    if caught is None:
        return 0
    for lim, p in ((600, 2.5), (450, 2.0), (300, 1.5), (150, 1.0), (30, 0.5)):
        if caught > lim:
            return p
    return 0


def _modern_prob(gen, x, caught):
    if x >= 255:
        return 1.0
    if x <= 0:
        return 0.0
    if gen == 5:
        y = math.floor(65536 / (255 / x) ** 0.25)
        n = 3
    else:
        y = math.floor(65536 / (255 / x) ** (3 / 16))
        n = 4
    cc = math.floor(min(255, x) * _crit_p(caught) / 6)
    f = min(1.0, y / 65536)
    return min(1.0, cc / 256 * f + (1 - cc / 256) * f ** n)


def modern_status_name(status):
    return gen3_status_name(status or 0)


def modern_odds(gen, rom_path, game_key, species, level, hp, hpmax, status, balls, owned, env=None):
    info = modern_species(rom_path, game_key, species)
    if not info or not hpmax:
        return None
    rate, t1, t2, spe, _ = info
    env = env or {}
    turns, lead, met = env.get("turns"), env.get("lead"), env.get("met") or set()
    fish = None if not met or "fish" in met and len(met) > 1 else met == {"fish"}
    wet = None if not met or "land" in met and len(met) > 1 else "land" not in met
    dark, cave = env.get("night"), env.get("cave")
    status = status or 0
    hgss = game_key in ("POKEMON HG", "POKEMON SS")
    allowed = BALLS_HGSS if hgss else BALLS4 if gen == 4 else BALLS5 if gen == 5 else BALLS67
    hp = max(0, min(hp, hpmax))
    level = level or 1
    wt = 11 if gen == 4 else WATER
    water = wt in (t1, t2) or BUG in (t1, t2)
    is_ub = gen == 7 and species in ULTRA_BEASTS
    caught = len(owned) if owned is not None else None
    if gen == 4:
        smul = 2 if status & 0x27 else 1.5 if status & 0xD8 else 1
    else:
        smul = 2.5 if status & 0x27 else 1.5 if status & 0xD8 else 1
    out = []
    for item, qty in balls or []:
        if item not in allowed or qty <= 0:
            continue
        note, why, b, c, auto = None, None, 1.0, rate, False
        if item == 1:
            auto = True
        elif item == 2:
            b = 2
        elif item == 3:
            b = 1.5
        elif item == 5:
            if gen == 4:
                b = 1.5
            else:
                note = "unk"
        elif item == 6:
            b = (3.5 if gen == 7 else 3) if water else 1
        elif item == 7:
            if wet:
                b, why = 3.5, "wet"
            elif wet is None:
                note = "water"
        elif item == 8:
            if gen == 4:
                b = max(1, (40 - level) / 10)
            elif gen == 5:
                b = max(1, min(4, (41 - level) / 10))
            else:
                b = (41 - level) / 10 if level < 30 else 1
        elif item == 9:
            if owned is None:
                note = "unknown"
            elif species in owned:
                b = 3.5 if gen == 7 else 3
        elif item == 10:
            if turns is None:
                note = "turn1"
            else:
                b, why = _timer(gen, turns), "turn"
        elif item == 13:
            if cave or dark:
                b, why = (3 if gen == 7 else 3.5), ("cave" if cave else "night")
            elif cave is None:
                note = "dusk"
        elif item == 15:
            if turns is None:
                b, note = (4 if gen == 4 else 5), "quick"
            elif turns < 1:
                b, why = (4 if gen == 4 else 5), "quick"
        elif item == 499:
            if gen == 4:
                b = 1.5
            else:
                note = "unk"
        elif item == 500:
            if gen == 4:
                auto = True
            else:
                note = "unk"
        elif item == 492:
            if spe >= 100:
                if gen == 4:
                    c = rate * 4
                else:
                    b = 4
        elif item == 493:
            if lead and lead.get("level"):
                k = _level_mult(level, lead["level"], gen == 4)
                if gen == 4:
                    c = rate * k
                else:
                    b = k
                why = "lvl"
            else:
                note = "nobonus"
        elif item == 498:
            if species in (MOON4 if gen == 4 else MOON7):
                if gen == 4:
                    c = rate * 4
                else:
                    b = 4
        elif item == 494:
            if fish is None:
                note = "lure"
            elif fish:
                why = "fish"
                if gen == 4:
                    c = rate * 3
                else:
                    b = 5
        elif item == 495:
            w = mon_weight(species, env.get("form") or 0, gen)
            why = "weight"
            if gen == 4:
                c = rate + (40 if w >= 4096 else 30 if w >= 3072 else 20 if w >= 2048 else -20)
                c = 1 if c < 0 else c
            else:
                c = rate + (30 if w >= 3000 else 20 if w >= 2000 else 0 if w >= 1000 else -20)
                c = max(0 if game_key in ("POKEMON S", "POKEMON M") else 1, c)
        elif item == 496:
            if not lead:
                note = "nobonus"
            elif lead["species"] == species and {lead.get("gender"), env.get("gender")} == {"M", "F"}:
                why = "love"
                if gen == 4:
                    c = rate * 8
                else:
                    b = 8
        elif item == 851:
            b = 5 if is_ub else 410 / 4096
        if is_ub and item != 851 and not auto:
            b = 410 / 4096
        c = min(255, c)
        if auto:
            p = 1.0
        elif gen == 4:
            p = _gen3_prob(c, round(b * 10), hp, hpmax, status)
        elif gen == 5:
            x = _gen5_x(c, _q(b), hp, hpmax, _q(smul))
            p = _modern_prob(5, x, caught)
        else:
            x = (3 * hpmax - 2 * hp) * c * b / (3 * hpmax) * smul
            p = _modern_prob(gen, x, caught)
        out.append({"item": item, "qty": qty, "pct": round(p * 100, 1), "note": note, "why": why})
    return {"gen": gen, "rate": rate, "status": modern_status_name(status), "smul": smul,
            "turn": None if turns is None else turns + 1, "balls": out}

import ast
import hashlib
import json
import os
import random
import struct
import sys
import time
from types import SimpleNamespace

import gen_rom_tables as T

import capture as C
import mon_weights as W

CRATE = os.path.join(T.ROOT, "rust", "crates", "pklab-rom")
GOLDEN = os.path.join(CRATE, "tests", "golden", "capture.json")
GAMES = {2: ["CRYSTAL"], 3: ["EMERALD"], 4: ["POKEMON D", "POKEMON PL", "POKEMON HG", "POKEMON SS"], 5: ["POKEMON B", "POKEMON W2"],
         6: ["POKEMON X", "POKEMON AS"], 7: ["POKEMON S", "POKEMON M", "POKEMON US"]}
LAST = {2: 251, 3: 386, 4: 493, 5: 649, 6: 721, 7: 807}
BALLS = {2: sorted(C.GEN2_BALLS | {0, 3, 200}), 3: list(range(0, 15))}
MODERN = [0, *range(1, 18), *range(491, 502), 575, 576, 577, 850, 851, 852]
SPECIAL = sorted(C.GEN2_FAST | C.MOON4 | C.MOON7 | C.ULTRA_BEASTS | set(W.ALOLA) | {1, 25, 143, 150})
STATUS = [0, 1, 3, 7, 8, 0x10, 0x20, 0x40, 0x80, 0x88, 0x28, 0x48, 0x100]
CATEGORIES = ["land", "water", "oldRod", "superRod", "fishing", "waterSpots", "fishSpots", "cave", "rockSmash"]


def tables():
    def ids(name, values):
        return f"pub const {name}: &[u16] = {T.lit(values)};"
    pairs = "&[" + ", ".join(T.row(str(k), str(v)) for k, v in W.ALOLA.items()) + "]"
    rows = [ids("WEIGHTS", W.WEIGHTS), f"pub const ALOLA: &[(u16, u16)] = {pairs};"]
    rows += [ids(name, getattr(C, name)) for name in ("MOON4", "MOON7", "ULTRA_BEASTS")]
    path = os.path.join(CRATE, "src", "capture", "tables.rs")
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(rows) + "\n")


def bits(value):
    if isinstance(value, float):
        return "f" + struct.pack(">d", value).hex()
    if isinstance(value, dict):
        return {k: bits(v) for k, v in value.items()}
    return [bits(v) for v in value] if isinstance(value, list) else value


def short(value):
    text = json.dumps(value, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(text.encode()).hexdigest()


def glue(state):
    with open(os.path.join(T.ROOT, "app", "app.py"), encoding="utf-8") as f:
        tree = ast.parse(f.read())
    node = next(n for n in ast.walk(tree) if isinstance(n, ast.FunctionDef) and n.name == "_catch_odds")
    ns = {"capture": C, "time": time, "PRESSURE": "Pression", "CURRENT_ROM_PATH": "rom", "gen4_maps": None,
          "TRACKER": SimpleNamespace(fight=lambda *_: (state["turns"], None)), "tracker": None,
          "_game_hour": lambda: state["hour"], "_game_month": lambda: state["month"],
          "ctr_maps": SimpleNamespace(game_hour=lambda _: state["hour"])}
    exec(compile(ast.Module(body=[node], type_ignores=[]), "app.py", "exec"), ns)
    return ns["_catch_odds"]


def info(rng, gen):
    rate = rng.choice([0, 3, 12, 13, 25, 45, 100, 127, 190, 200, 235, 255, rng.randrange(256)])
    types = [rng.choice([0, 6, 10, 11, 13]), rng.choice([0, 6, 10, 11, 13])]
    ratio = rng.choice([0, 31, 63, 127, 191, 254, 255])
    return [rate, *types, rng.choice([20, 99, 100, 130, 255]) if gen > 3 else 0, ratio if gen != 3 else 255]


def fighter(rng, gen, species):
    level = rng.choice([None, 0, 1, 5, 11, 29, 30, 39, 40, 41, 100, 101, 200, 255, rng.randint(1, 100), rng.randint(1, 100)])
    return {"species": species, "level": level, "form": rng.choice([0, 0, 1, 2]), "pid": rng.choice([None, rng.randrange(1 << 32), rng.randrange(1 << 32)]),
            "dvs": rng.choice([None, [rng.randrange(16), rng.randrange(16)], [rng.randrange(16), rng.randrange(16)]]) if gen == 2 else None,
            "gender": rng.choice([None, "M", "F"]) if gen > 5 else None}


def meetings(rng, species):
    if rng.random() < 0.2:
        return None
    out = {}
    for name in rng.sample(CATEGORIES, rng.randint(0, 3)):
        out[name] = [{"species": rng.choice([species, species, 1]), "minLevel": rng.choice([None, 0, 1, 20]), "maxLevel": rng.choice([None, 0, 50, 100])}
                     for _ in range(rng.randint(0, 2))]
    return out


def case(rng, gen):
    pool = [n for n in SPECIAL if n <= LAST[gen]]
    species = rng.choice([rng.choice(pool), rng.randint(1, LAST[gen]), rng.choice(pool), 0 if rng.random() < 0.1 else rng.choice(pool)])
    known = {}
    if rng.random() < 0.97:
        known[species] = info(rng, gen)
    lead = None
    if rng.random() < 0.85:
        lead = fighter(rng, gen, rng.choice([species, rng.randint(1, LAST[gen])]))
        if rng.random() < 0.95:
            known.setdefault(lead["species"], info(rng, gen))
    most = rng.choice([0, 1, 10, 84, 85, 86, 170, 171, 255, 256, 341, 342, 714, 999, 65535, rng.randint(1, 400), rng.randint(1, 400)])
    items = BALLS.get(gen, MODERN)
    return {
        "gen": gen, "game": rng.choice(GAMES[gen]), "known": [[k, *v] for k, v in known.items()], "foe": fighter(rng, gen, species),
        "hp": rng.choice([0, 1, most, most // 2, most + 5 if most < 65000 else most, rng.randint(0, most)]), "hpMax": most, "lead": lead,
        "status": rng.choice(STATUS), "balls": None if rng.random() < 0.03 else [[i, rng.choice([1, 5, 99, 1, 0])] for i in items],
        "owned": None if rng.random() < 0.2 else [rng.choice([0, 30, 31, 150, 151, 300, 301, 450, 451, 600, 601]), rng.random() < 0.5],
        "turns": rng.choice([None, 0, 1, 9, 10, 29, 30, 31, 500, 4294967295]), "fishing": rng.choice([None, True, False]), "contest": gen == 2 and rng.random() < 0.1,
        "safari": gen == 3 and rng.random() < 0.15, "underwater": rng.choice([None, True, False]), "encounters": meetings(rng, species),
        "cave": rng.choice([None, True, False]), "hour": rng.choice([0, 3, 4, 5, 6, 7, 12, 17, 18, 19, 20, 21, 23]), "month": rng.randint(1, 12)}


def play(c, call, state):
    state.update(turns=c["turns"], hour=c["hour"], month=c["month"])
    gen, known = c["gen"], {k: tuple(v) for k, *v in c["known"]}
    C.gen2_species = lambda _, n: known.get(n) and (known[n][0], known[n][1], known[n][2], known[n][4])
    C.gen3_species = lambda _, n: known.get(n) and known[n][:3]
    C.modern_species = lambda _, key, n: known.get(n)

    def mon(m, **more):
        ivs = m["dvs"] and {"atk": m["dvs"][0], "spe": m["dvs"][1]}
        return {**{k: m[k] for k in ("species", "level", "form", "pid", "gender")}, "ivs": ivs, "ability": None, **more}
    ctx = {"gen": gen, "balls": c["balls"], "owned": c["owned"] and set(range(1000, 1000 + c["owned"][0])) | ({c["foe"]["species"]} if c["owned"][1] else set()), "fish": c["fishing"], "contest": c["contest"], "safari": c["safari"]}
    me = SimpleNamespace(minimap_bundle={"underwater": c["underwater"], "encounters": c["encounters"], "cave": c["cave"]})
    players = [{"mon": mon(c["lead"], hpCur=10)}] if c["lead"] else []
    try:
        return bits(call(me, ctx, c["game"], mon(c["foe"], hpCur=c["hp"], hpMax=c["hpMax"]), players, c["status"]))
    except TypeError:
        return "error"


def sweep():
    def total(values):
        return hashlib.sha256(b"".join(struct.pack("<d", v) for v in values)).hexdigest()
    def shown(chance):
        return round(chance * 100, 1)
    out = {"third": total(shown(C._gen3_prob(rate, tenths, hp, 300, status)) for rate in range(256) for tenths in (10, 15, 20, 30, 35, 40) for hp in (0, 1, 77, 150, 300) for status in (0, 1, 8))}
    for caught in (None, 0, 31, 151, 301, 451, 601):
        out[f"fifth {caught}"] = total(shown(C._modern_prob(5, x / 4096, caught)) for x in range(0, 255 * 4096 + 2, 1 if caught in (None, 601) else 7))
        rng = random.Random(7)
        out[f"sixth {caught}"] = total(shown(C._modern_prob(6, rng.random() * 256, caught)) for _ in range(300000))
    out["percent"] = total(round(p * 100, 1) for p in [n / 256 for n in range(257)] + [n / 1000 for n in range(1001)] + [n / 65536 for n in range(65537)])
    return out


def rom_tables():
    import importlib
    importlib.reload(C)
    import gen_rom_corpus as roms
    import gen_save_rom as G
    import randomizer as R
    out = []
    for name in [*roms.ROMS, *G.CTR_ROMS]:
        for kind in ("", "tout", "hardcore"):
            if kind and name in G.CTR_ROMS and kind == "hardcore":
                continue
            path = G.randomized(name, kind)
            vg = G.source(name)[1]
            gen = 2 if vg < 5 else 3 if vg < 8 else 4 if vg < 11 else 5 if vg < 15 else 6 if vg < 17 else 7
            with open(path, "rb") as f:
                title = f.read(12)
            key = {"Y": "POKEMON Y", "RO": "POKEMON OR", "S": "POKEMON S", "US": "POKEMON US"}.get(name) or ("" if gen < 4 else title.rstrip(b"\0 ").decode("ascii"))
            if gen == 2:
                C.gen2_species(path, 1)
                table = C._cache["g2:" + os.path.normcase(os.path.abspath(path))]
                rows = table and [[n, r, a, b, 0, g] for n, (r, a, b, g) in sorted(table.items())]
            elif gen == 3:
                C.gen3_species(path, 1)
                table = C._cache[os.path.normcase(os.path.abspath(path))]
                rows = table and [[n, *v, 0, 255] for n, v in sorted(table.items())]
            else:
                C.modern_species(path, key, 1)
                table = C._cache["m:" + key + ":" + os.path.normcase(os.path.abspath(path))]
                rows = table and [[n, *v] for n, v in sorted(table.items())]
            out.append({"rom": os.path.relpath(path, os.path.join(T.ROOT, "_3dstest")).replace("\\", "/"), "gen": gen, "game": key,
                        "count": rows and len(rows), "sha": rows and short(rows)})
            print(out[-1], flush=True)
    return out


def main():
    tables()
    if "tables" in sys.argv:
        return
    rng, state = random.Random(20261224), {}
    call = glue(state)
    cases = [case(rng, gen) for gen in GAMES for _ in range(250)]
    found = [play(c, call, state) for c in cases]
    if "plein" in sys.argv:
        with open(sys.argv[-1], "w", encoding="utf-8") as f:
            json.dump(found, f)
    out = {"cases": [dict(c, sha=short(r)) for c, r in zip(cases, found)], "sweep": sweep()}
    shown = [r for r in found if isinstance(r, dict)]
    print(len(cases), "cas,", len(shown), "affiches,", sum(len(r["balls"]) for r in shown), "Balls,", found.count("error"), "erreurs", found.count(None), "vides")
    out["roms"] = rom_tables() if "roms" in sys.argv else json.load(open(GOLDEN, encoding="utf-8"))["roms"] if os.path.exists(GOLDEN) else []
    with open(GOLDEN, "w", encoding="utf-8", newline="\n") as f:
        json.dump(out, f, separators=(",", ":"))


if __name__ == "__main__":
    main()
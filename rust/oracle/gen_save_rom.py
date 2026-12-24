import json
import multiprocessing
import os
import sys

import gen_rom_corpus as roms

import save_ops as O
from gen_save_editor import WORK
from gen_save_repair import real_cases
import save_gen6 as G6
import save_gen7 as G7
from save_ops import G2, SE

FOLDER = os.path.join(WORK, "roms")
CTR = os.path.join(roms.ROOT, "_3dstest", "exe2m", "ctr23")
CTR_ROMS = {"Y": (15, "00055e00"), "RO": (16, "0011c400"), "S": (17, "00164800"), "US": (18, "001b5000")}
CHOICES = {"": None, "tout": "tout1", "hardcore": "hardcore"}


def source(name):
    if name in CTR_ROMS:
        return os.path.join(CTR, "roms", name + ".3ds"), CTR_ROMS[name][0]
    return roms.ROMS[name]


def save_paths(name):
    if name in CTR_ROMS:
        zero = "0" * 32
        base = os.path.join(CTR, "azahar", "user", "sdmc", "Nintendo 3DS", zero, zero, "title", "00040000")
        low = CTR_ROMS[name][1]
        found = [os.path.join(base, tid, "data", "00000001", "main") for tid in (low, "8" + low[1:])]
    else:
        stem = os.path.splitext(source(name)[0])[0]
        folder = os.path.dirname(stem)
        found = [stem + ".sav", stem + ".sav.orig_trade", stem + ".sav.two"]
        found += [os.path.join(folder, x) for x in {"b2": ["rs_b2.sav", "conv_b2.sav"], "bw": ["bw_other.sav"]}.get(name, [])]
    return [p for p in found if os.path.isfile(p)]


def randomized(name, kind):
    src, vg = source(name)
    if not kind:
        return src
    import i18n
    import randomizer
    import randomizer_gen6
    import randomizer_gen7
    i18n.LANG = "fr"
    out = os.path.join(FOLDER, f"{name}_{kind}{os.path.splitext(src)[1]}")
    with open(os.path.join(roms.OUT, f"corpus_{name}.jsonl"), encoding="utf-8") as f:
        case = next(c for c in map(json.loads, f) if c["case"] == CHOICES[kind] and c["lang"] == "fr" and "error" not in c)
    with open(os.path.join(O.ROOT, "data", "fiche", f"vg_{vg}.json"), encoding="utf-8") as f:
        fiche = json.load(f)
    options = dict(case["options"], seed=case["seed"])
    if name in CTR_ROMS:
        module = randomizer_gen6 if vg < 17 else randomizer_gen7
        module.randomize(src, options, out, fiche, "Z:\\azahar")
    else:
        randomizer.randomize(src, options, out, fiche, os.path.join(O.ROOT, "data", "sprites"))
    return out


def attempt(call):
    try:
        return {"ok": call()}
    except Exception as error:
        return O.failure(error)


def rows(table):
    return None if table is None else [[k, list(v) if isinstance(v, (bytes, list)) else v] for k, v in sorted(table.items())]


def facts(path, gen, family):
    out = {}

    def keep(name, call, shape=rows):
        value = None
        try:
            value = call()
            out[name] = {"ok": O.brief(shape(value))}
        except Exception as error:
            out[name] = O.failure(error)
        return value
    table = keep("species_table", lambda: SE.species_table(path))
    pockets = keep("item_pockets", lambda: SE.item_pockets(path))
    names = keep("species_names_raw", lambda: SE.species_names_raw(path))
    rules = keep("trade_evolution_rules", lambda: SE.trade_evolution_rules(path, 0, gen, family))
    if gen > 5:
        module = G6 if gen == 6 else G7
        keep("rom_family", lambda: module.rom_family(path), str)
        keep("personal_rom", lambda: module.personal_rom(path))
    if gen == 2:
        with open(path, "rb") as f:
            rom = f.read()
        keep("base_stats_rom", lambda: G2.base_stats_rom(rom))
        keep("item_pockets_rom", lambda: G2.item_pockets_rom(rom))
        keep("species_names_rom", lambda: G2.species_names_rom(rom))
        keep("moves_offset", lambda: G2.moves_offset(rom), int)
        keep("rom_game_key", lambda: G2.rom_game_key(rom), str)
    return out, {"table": table or SE.base_table(gen), "pockets": pockets or SE.item_pockets_default(family), "names": names,
                 "rules": rules or {}}


def title(path):
    import randomizer
    import rom_finder
    with open(path, "rb") as f:
        head = f.read(0x200)
    if path.endswith(".gbc"):
        return G2.rom_game_key(head)
    if path.endswith(".gba"):
        return randomizer.R3.gba_title(path)
    return rom_finder.identify(path)[1]


def job(args):
    name, kind, count = args
    path = randomized(name, kind)
    key, out = title(path), []
    O.ROM.clear()
    saves = []
    for place in save_paths(name):
        with open(place, "rb") as f:
            raw = f.read()
        try:
            sv = SE.open_save_bytes(raw, key)
        except ValueError:
            continue
        saves.append((place, raw, sv.gen, sv.family))
    gen, family = saves[0][2:]
    told, tables = facts(path, gen, family)
    O.ROM.update(tables, key=key)
    for place, raw, gen, _ in saves:
        sha = O.digest(raw)
        out.append({"path": os.path.relpath(place, os.path.join(O.ROOT, "_3dstest")), "sha": sha,
                    "runs": [O.case(raw, key, f"{sha}:{kind}", count)], "cases": real_cases(raw, sha + kind, gen, count // 10)})
    O.ROM.clear()
    return {"rom": os.path.relpath(path, os.path.join(O.ROOT, "_3dstest")), "gen": gen, "family": family, "facts": told, "saves": out}


def main():
    os.makedirs(FOLDER, exist_ok=True)
    kinds = [(n, k, 200) for n in [*roms.ROMS, *CTR_ROMS] for k in CHOICES if n not in CTR_ROMS or k != "hardcore"]
    with multiprocessing.Pool(6, maxtasksperchild=1) as pool:
        done = []
        for one in pool.imap(job, kinds):
            done.append(one)
            print(one["rom"], len(one["saves"]), sum(len(r["out"]) for s in one["saves"] for r in s["runs"]),
                  sum(len(s["cases"]) for s in one["saves"]), [k for k, v in one["facts"].items() if "err" in v], flush=True)
    O.dump(os.path.join(WORK, "corpus_roms.json"), done)


if __name__ == "__main__":
    sys.exit(main())

import builtins
import hashlib
import io
import json
import multiprocessing
import os
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
GB = os.path.join(ROOT, "_3dstest", "statuts", "gb")
DS = os.path.join(ROOT, "_3dstest", "exe2m", "ds_walk")
OUT = os.path.join(ROOT, "_3dstest", "rust_proto", "rom")

ROMS = {
    "or": (os.path.join(GB, "or.gbc"), 3), "ag": (os.path.join(GB, "ag.gbc"), 3), "cr": (os.path.join(GB, "cr.gbc"), 4),
    "ru": (os.path.join(GB, "ru.gba"), 5), "sa": (os.path.join(GB, "sa.gba"), 5), "em": (os.path.join(GB, "em.gba"), 6),
    "rf": (os.path.join(GB, "rf.gba"), 7), "vf": (os.path.join(GB, "vf.gba"), 7),
    "dp": (os.path.join(DS, "dp.nds"), 8), "pt": (os.path.join(DS, "pt.nds"), 9), "ss": (os.path.join(DS, "ss.nds"), 10),
    "bw": (os.path.join(DS, "bw.nds"), 11), "b2": (os.path.join(DS, "b2.nds"), 14),
}
KEEP = ("noLegendaries", "wildSimilar", "wildWater", "trainerSimilar", "sameStage", "bossTheme", "rivalStarter",
        "banWonderGuard", "banNegative", "noGameBreaking", "evoSimilar", "starter3stage", "starterTypes", "starterText",
        "keepFieldTMs", "giftSimilar")
VALUES = {
    "wild": ["zone", "global", "random"], "wildLevels": [35, -20], "minCatchRate": [120],
    "trainers": ["random", "even", "theme"], "trainerLevels": [25, -15], "fullyEvolvedAt": [30],
    "types": ["random", "full"], "abilities": ["random", "full"], "stats": ["shuffle", "random", "full"],
    "expCurve": ["mediumfast", "slow"], "learnsets": ["random", "type", "metronome"], "goodDamaging": [],
    "tms": ["random", "type", "all"], "tutorMoves": ["random"], "tutorCompat": ["random", "type", "all"],
    "evolutions": ["random", "everyLevel"], "starters": ["random", "randomAny", "custom"], "tmMoves": ["random"],
    "extraBoss": [2], "extraImportant": [3], "extraRegular": [1], "trades": ["given", "both"],
    "statics": ["swap", "similar"], "gifts": ["random"], "fieldItems": ["shuffle", "random"], "fossils": ["random"],
    "eggs": ["random"], "shops": ["shuffle", "random"],
}
NEEDS = {
    "wildTheme": {"wild": "zone"}, "catchEmAll": {"wild": "random"}, "evolveByLevel": {"trainers": "random"},
    "betterMovesets": {"trainers": "random"}, "dualTypes": {"types": "random"}, "banTrapping": {"abilities": "random"},
    "twoAbilities": {"abilities": "random"}, "banUseless": {"abilities": "random"}, "evoSameType": {"evolutions": "random"},
    "e4Unique": {"trainers": "random"}, "itemsConsumable": {"itemsBoss": True, "itemsRegular": True},
    "itemsHighestOnly": {"itemsImportant": True, "itemsRegular": True}, "fossilSimilar": {"fossils": "random"},
}


def cases(defaults):
    off = {k: v if k in KEEP else "off" if isinstance(v, str) else False if isinstance(v, bool) else 0 if isinstance(v, int) else v
           for k, v in defaults.items() if k != "seed"}
    out = [("rien", 7, "fr", off)]
    out += [("defauts", s, l, {}) for s, l in ((1, "fr"), (20261224, "en"), (987654321, "es"))]
    on = {k: True for k, v in defaults.items() if isinstance(v, bool)}
    for i, lang in enumerate(("fr", "en", "es")):
        full = dict(on, **{k: v[i % len(v)] for k, v in VALUES.items() if v}, goodDamaging=40 * i, starterList=[25, "133", 7])
        out.append((f"tout{i + 1}", 4242 + i, lang, full))
        loose = dict(full, **{k: False for k in KEEP}, hardcore=i == 2, catchEmAll=False)
        out.append((f"tout{i + 1}_libre", 99 + i, lang, loose))
    out += [("hardcore", s, "fr", dict(off, hardcore=True, levelCap=True)) for s in (1, 2, 3)]
    for key, value in defaults.items():
        if key in ("seed", "starterList"):
            continue
        if isinstance(value, bool):
            if key in KEEP:
                group = {"noLegendaries": {"wild": "random"}, "wildSimilar": {"wild": "zone"}, "wildWater": {"wild": "zone"},
                         "trainerSimilar": {"trainers": "random"}, "sameStage": {"trainers": "random", "wild": "zone"},
                         "bossTheme": {"trainers": "random"}, "rivalStarter": {"trainers": "random", "starters": "random"},
                         "banWonderGuard": {"abilities": "random"}, "banNegative": {"abilities": "random"},
                         "noGameBreaking": {"learnsets": "random"}, "evoSimilar": {"evolutions": "random"},
                         "starter3stage": {"starters": "random"}, "starterTypes": {"starters": "random"},
                         "starterText": {"starters": "random"}, "keepFieldTMs": {"tmMoves": "random"},
                         "giftSimilar": {"gifts": "random"}}[key]
                out.append((f"{key}=non", 5, "fr", dict(off, **group, **{key: False})))
            else:
                out.append((key, 5, "fr", dict(off, **NEEDS.get(key, {}), **{key: True})))
        else:
            for v in VALUES[key]:
                out.append((f"{key}={v}", 5, "fr", dict(off, **{key: v}, starterList=[1, 4, 150])))
    out.append(("goodDamaging", 5, "fr", dict(off, goodDamaging=60, learnsets="type", tmMoves="random", tutorMoves="random")))
    out.append(("evolveByLevel_seul", 5, "fr", dict(off, evolveByLevel=True)))
    rival = dict(off, starters="custom", starterList=[4, 133, 1])
    out.append(("rival_starters", 5, "fr", rival))
    out.append(("rival_niveaux", 5, "es", dict(rival, evolveByLevel=True, trainerLevels=50)))
    out.append(("rival_origine", 5, "en", dict(off, evolveByLevel=True, trainerLevels=50)))
    out.append(("sans_fiche", 11, "fr", dict(on, wild="zone", tms="type", tmMoves="random", hardcore=True)))
    return out


class Sink(io.BytesIO):
    def __init__(self, sinks, path):
        super().__init__()
        self.sinks, self.path = sinks, path

    def close(self):
        if not self.closed:
            self.sinks[self.path] = hashlib.sha256(self.getbuffer()).hexdigest()
        super().close()


def run(job):
    rom, name, seed, lang, options = job
    import i18n
    import randomizer
    import randomizer_gen2
    path, vg = ROMS[rom]
    i18n.LANG = lang
    sinks = {}

    def fake(file, mode="r", *args, **kwargs):
        if isinstance(file, str) and file.startswith("Z:\\sortie"):
            sink = Sink(sinks, os.path.splitext(file)[1])
            return sink if "b" in mode else io.TextIOWrapper(sink, encoding="utf-8", newline="")
        return builtins.open(file, mode, *args, **kwargs)
    randomizer.open = randomizer_gen2.open = fake
    base = None
    if name != "sans_fiche":
        with open(os.path.join(ROOT, "data", "fiche", f"vg_{vg}.json"), encoding="utf-8") as f:
            base = json.load(f)
    start = time.perf_counter()
    out = {"rom": rom, "case": name, "seed": seed, "lang": lang, "options": options, "vg": vg if base else None}
    try:
        _, _, summary = randomizer.randomize(path, dict(options, seed=seed), "Z:\\sortie" + os.path.splitext(path)[1], base,
                                             os.path.join(ROOT, "data", "sprites"))
        out["summary"] = summary
    except Exception as error:
        out["error"] = f"{type(error).__name__}: {error}"
    out["seconds"] = round(time.perf_counter() - start, 3)
    out["sha256"] = {("rom" if k not in (".json", ".txt") else k[1:]): v for k, v in sorted(sinks.items())}
    return out


def main(roms, workers):
    import randomizer
    os.makedirs(OUT, exist_ok=True)
    for rom in roms:
        target = os.path.join(OUT, f"corpus_{rom}.jsonl")
        done = set()
        if os.path.isfile(target):
            with open(target, encoding="utf-8") as f:
                done = {(r["case"], r["seed"]) for r in map(json.loads, f)}
        jobs = [(rom, *c) for c in cases(randomizer.DEFAULTS) if (c[0], c[1]) not in done]
        with multiprocessing.Pool(workers, maxtasksperchild=8) as pool, open(target, "a", encoding="utf-8", newline="\n") as f:
            for r in pool.imap_unordered(run, jobs):
                f.write(json.dumps(r, ensure_ascii=False) + "\n")
                f.flush()
        print(rom, "termine", len(jobs), flush=True)


if __name__ == "__main__":
    main(sys.argv[2:] or list(ROMS), int(sys.argv[1]) if len(sys.argv) > 1 else 6)

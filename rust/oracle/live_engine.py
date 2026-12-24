import gzip
import hashlib
import json
import os
import random
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
OUT = os.path.join(ROOT, "rust", "crates", "pklab-live", "tests", "data", "live_engine.json.gz")

import engine
import gen3_engine
import mon_stats

LAST = 1100
CHARTS = {"classic": False, "modern": True, "gen6": engine.GEN6}
KEYS = ("hp", "atk", "def", "spa", "spd", "spe")


def digest(value):
    return hashlib.sha1(json.dumps(value, ensure_ascii=False).encode()).hexdigest()[:16]


def types(first, second, chart):
    return [list(part) for part in engine.compute_matchups(first, second, chart)]


def power(genes, fixed=False):
    found = mon_stats.hidden_power(genes, fixed_power=fixed)
    return found and [found["type"], found["power"]]


def main():
    out = {"species": {}, "types": {}, "abilities": [], "dvs": [], "ivs": [], "mons": []}
    for name, chart in CHARTS.items():
        out["species"][name] = [digest([engine.get_species_data(number, chart, form) for form in range(8)]) for number in range(LAST)]
        out["types"][name] = [[a, b, types(a, b, chart)] for a in range(1, 19) for b in [None, *range(1, 19)]]
    for number in range(LAST):
        out["abilities"].append(digest([gen3_engine._ability_and_nature(number, pid, slot) for pid in range(25) for slot in (0, 1, 2)]))
    for attack in range(16):
        for defence in range(16):
            row = []
            for speed in range(16):
                for special in range(16):
                    row.append(power({"hp": 0, "atk": attack, "def": defence, "spa": special, "spd": special, "spe": speed, "dv": True}))
            out["dvs"].append(digest(row))
    rng = random.Random(20261224)
    for _ in range(3000):
        genes = {key: rng.choice([rng.randrange(32), rng.randrange(32), 31, 32 if rng.random() < 0.1 else 0]) for key in KEYS}
        fixed = rng.random() < 0.3
        out["ivs"].append([list(genes.values()), fixed, power(genes, fixed)])
    for _ in range(1500):
        chart = rng.choice(list(CHARTS))
        overrides = {str(rng.randrange(1, 60)): [rng.randrange(1, 19), rng.choice([None, rng.randrange(1, 19)])] for _ in range(rng.choice([0, 20]))}
        engine.TYPE_OVERRIDE = {int(key): tuple(value) for key, value in overrides.items()}
        party = []
        for i in range(rng.randrange(7)):
            number, form = rng.randrange(1, 60 if overrides else len(engine.SPECIES) + 1), rng.choice([0, 0, 1, 2])
            name, first, second = engine.get_species_data(number, CHARTS[chart], form)
            party.append({"label": str(i + 1), "mon": {"species": number, "form": form}, "name": name, "t1": first, "t2": second})
        mon = {"species": rng.randrange(0, 60 if overrides else 1030), "form": rng.choice([0, 0, 1, 2]), "level": rng.choice([None, 5, 100]),
               "hpCur": rng.randrange(1000), "hpMax": rng.choice([None, 0, 999]), "ability": rng.choice([None, "Pression"]), "nature": rng.choice([None, "Hardi"]),
               "ivs": rng.choice([None, {key: rng.randrange(33) for key in KEYS}]), "evs": rng.choice([None, {key: rng.randrange(256) for key in KEYS}]),
               "pid": rng.choice([None, rng.getrandbits(32)]), "shiny": rng.random() < 0.3, "status": rng.choice([0, 1, 7, 8, 16, 32, 64, 128, 0x380, 0xFFFF]),
               "hpFixedPower": rng.random() < 0.3}
        shown = engine.serialize_mon("Été", mon, CHARTS[chart], party if party else None)
        rows = [[p["mon"]["species"], p["mon"]["form"]] for p in party]
        out["mons"].append([chart, overrides, mon, rows, shown and json.dumps(shown, ensure_ascii=False)])
    engine.TYPE_OVERRIDE = {}
    with open(OUT, "wb") as f:
        f.write(gzip.compress(json.dumps(out, ensure_ascii=False, separators=(",", ":")).encode("utf-8"), 9, mtime=0))
    print({key: len(value) for key, value in out.items()}, os.path.getsize(OUT), "octets")


if __name__ == "__main__":
    main()

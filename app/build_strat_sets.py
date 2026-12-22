import csv
import json
import os
import re
import sys

SKIP_ITEMS = re.compile(r"(?<!evi)(?<!whi)ite(-[xy])?$|-z$|-orb$|^red-orb|^blue-orb")
KEEP_ITEMS = {"life-orb", "eviolite", "white-herb", "griseous-orb", "lustrous-orb", "adamant-orb"}
FORMS = {"Alola": 1}
ROTOM = {"Heat": 1, "Wash": 2, "Frost": 3, "Fan": 4, "Mow": 5}
GENERIC = ["leftovers", "sitrus-berry", "oran-berry", "lum-berry", "life-orb", "choice-band", "choice-specs", "expert-belt",
           "focus-sash", "berry", "gold-berry", "miracle-berry"]
BOOSTERS = ["silk-scarf", "black-belt", "sharp-beak", "poison-barb", "soft-sand", "hard-stone", "silver-powder", "spell-tag",
            "metal-coat", "charcoal", "mystic-water", "miracle-seed", "magnet", "twisted-spoon", "never-melt-ice", "dragon-fang",
            "black-glasses", None]


def slug(name):
    return re.sub(r"[^a-z0-9]+", "-", name.lower().replace("'", "").replace("’", "").replace(".", "")).strip("-")


def main(csv_dir, sets_dir, out):
    def rows(name):
        with open(os.path.join(csv_dir, name + ".csv"), encoding="utf-8") as f:
            return list(csv.DictReader(f))
    moves = {r["identifier"].replace("-", ""): int(r["id"]) for r in rows("moves")}
    species = {r["identifier"].replace("-", ""): int(r["id"]) for r in rows("pokemon_species")}
    item_ids = {r["identifier"]: r["id"] for r in rows("items")}
    index = {}
    for r in rows("item_game_indices"):
        index.setdefault(int(r["generation_id"]), {}).setdefault(r["item_id"], int(r["game_index"]))
    types = {}
    for r in rows("pokemon_types"):
        types.setdefault(int(r["pokemon_id"]), {})[int(r["slot"])] = int(r["type_id"]) - 1
    past = {}
    for r in rows("pokemon_types_past"):
        past.setdefault(int(r["pokemon_id"]), {}).setdefault(int(r["generation_id"]), {})[int(r["slot"])] = int(r["type_id"]) - 1
    result, missing = {}, set()
    for gen in range(2, 8):
        def item(name, gen=gen):
            name = slug(name)
            for alias in (name, {"twisted-spoon": "twistedspoon", "never-melt-ice": "nevermeltice", "stick": "stick"}.get(name, name)):
                v = index.get(gen, {}).get(item_ids.get(alias))
                if v:
                    return v
            return None
        with open(os.path.join(sets_dir, f"gen{gen}.json"), encoding="utf-8") as f:
            raw = json.load(f)
        block = {}
        for name, data in raw.items():
            sid, form = species.get(slug(name).replace("-", "")), 0
            if sid is None and "-" in name:
                base, tail = name.split("-", 1)
                form = ROTOM.get(tail) if base == "Rotom" else FORMS.get(tail)
                sid = species.get(slug(base).replace("-", "")) if form else None
            if sid is None:
                continue
            sets = []
            for role, s in data["roles"].items():
                mv = []
                for m in s["moves"]:
                    m = "Hidden Power" if m.startswith("Hidden Power") else m
                    k = moves.get(slug(m).replace("-", ""))
                    if k is None:
                        missing.add(m)
                    elif k not in mv:
                        mv.append(k)
                its = []
                for it in s.get("items", data.get("items", [])):
                    if SKIP_ITEMS.search(slug(it)) and slug(it) not in KEEP_ITEMS:
                        continue
                    v = item(it)
                    if v is None:
                        missing.add(f"{gen}:{it}")
                    elif v not in its:
                        its.append(v)
                sets.append([role, mv, its])
            block[f"{sid}-{form}" if form else str(sid)] = sets
        base_types = {}
        limit = {2: 251, 3: 386, 4: 493, 5: 649, 6: 721, 7: 807}[gen]
        for s in range(1, limit + 1):
            t = dict(types[s])
            old = [g for g in past.get(s, {}) if g >= gen]
            if old:
                t = past[s][min(old)]
            base_types[s] = [t[k] for k in sorted(t)]
        result[str(gen)] = {"sets": block, "types": [base_types[s] for s in range(1, limit + 1)],
                            "items": {k: item(k) for k in GENERIC if item(k)},
                            "boost": [item(b) if b else (item("pixie-plate") or 0) for b in BOOSTERS]}
        print(gen, len(block), result[str(gen)]["items"], result[str(gen)]["boost"])
    print("introuvables", sorted(missing))
    result["source"] = "Pokemon Showdown random battle sets via data.pkmn.cc (MIT License)"
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        json.dump(result, f, separators=(",", ":"))
    print(os.path.getsize(out))


if __name__ == "__main__":
    main(*sys.argv[1:4])

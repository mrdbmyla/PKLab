import csv
import json
import os
import re
import sys

from hardcore import NEVER

SKIP_ITEMS = re.compile(r"(?<!evi)(?<!whi)ite(-[xy])?$|-z$|-orb$|^red-orb|^blue-orb")
KEEP_ITEMS = {"life-orb", "eviolite", "white-herb", "griseous-orb", "lustrous-orb", "adamant-orb"}
FORMS = {"Alola": 1, "Therian": 1, "Origin": 1, "Sky": 1, "Attack": 1, "Defense": 2, "Speed": 3, "White": 1, "Black": 2}
FORM_GEN = {"Alola": 7, "Therian": 5, "White": 5, "Black": 5}
NATURES = ["hardy", "lonely", "brave", "adamant", "naughty", "bold", "docile", "relaxed", "impish", "lax", "timid", "hasty", "serious",
           "jolly", "naive", "modest", "mild", "quiet", "bashful", "rash", "calm", "gentle", "sassy", "careful", "quirky"]
ROTOM = {"Heat": 1, "Wash": 2, "Frost": 3, "Fan": 4, "Mow": 5}
COSMETIC = re.compile(r"-(Mega(-[XY])?|Gmax|East|Resolute|Small|Large|Super|Douse|Shock|Burn|Chill|Blue-Striped|Ash|Bond)$")
GENERIC = ["leftovers", "sitrus-berry", "oran-berry", "lum-berry", "life-orb", "choice-band", "choice-specs", "expert-belt",
           "focus-sash", "berry", "gold-berry", "miracle-berry"]
MOVE_NAMES = {"hijumpkick": "highjumpkick", "faintattack": "feintattack", "smellingsalt": "smellingsalts"}
BOOSTERS = ["silk-scarf", "black-belt", "sharp-beak", "poison-barb", "soft-sand", "hard-stone", "silver-powder", "spell-tag",
            "metal-coat", "charcoal", "mystic-water", "miracle-seed", "magnet", "twisted-spoon", "never-melt-ice", "dragon-fang",
            "black-glasses", None]


def slug(name):
    return re.sub(r"[^a-z0-9]+", "-", name.lower().replace("'", "").replace("’", "").replace(".", "")).strip("-")


def flat(name):
    return re.sub(r"[^a-z0-9]", "", (name or "").lower())


def load(folder, name):
    with open(os.path.join(folder, name), encoding="utf-8") as f:
        return json.load(f)


def main(csv_dir, sets_dir, cc_dir, out):
    def rows(name):
        with open(os.path.join(csv_dir, name + ".csv"), encoding="utf-8") as f:
            return list(csv.DictReader(f))
    moves = {r["identifier"].replace("-", ""): int(r["id"]) for r in rows("moves")}
    species = {r["identifier"].replace("-", ""): int(r["id"]) for r in rows("pokemon_species")}
    item_ids = {r["identifier"]: r["id"] for r in rows("items")}
    ability_ids = {flat(r["name"]): int(r["ability_id"]) for r in rows("ability_names") if r["local_language_id"] == "9"}
    index = {}
    for r in rows("item_game_indices"):
        index.setdefault(int(r["generation_id"]), {}).setdefault(r["item_id"], int(r["game_index"]))
    types = {}
    for r in rows("pokemon_types"):
        types.setdefault(int(r["pokemon_id"]), {})[int(r["slot"])] = int(r["type_id"]) - 1
    past = {}
    for r in rows("pokemon_types_past"):
        past.setdefault(int(r["pokemon_id"]), {}).setdefault(int(r["generation_id"]), {})[int(r["slot"])] = int(r["type_id"]) - 1
    parents = {int(r["id"]): int(r["evolves_from_species_id"] or 0) for r in rows("pokemon_species")}
    owner = {r["id"]: int(r["species_id"]) for r in rows("pokemon")}
    group_gen = {r["id"]: int(r["generation_id"]) for r in rows("version_groups")}
    status = {int(r["id"]) for r in rows("moves") if r["damage_class_id"] == "1"}
    kind = {int(r["id"]): r["type_id"] for r in rows("moves") if r["damage_class_id"] != "1" and int(r["priority"] or 0) <= 0}

    def spread(names):
        first, later, seen = [], [], set()
        for m in names:
            (later if kind.get(m) in seen else first).append(m)
            if m in kind:
                seen.add(kind[m])
        out = first[:4] + later[:max(0, 4 - len(first))]
        return out, [m for m in names if m not in out]
    learn = {}
    for r in rows("pokemon_moves"):
        g = group_gen[r["version_group_id"]]
        if g < 8:
            learn.setdefault((owner[r["pokemon_id"]], int(r["move_id"])), set()).add(g)

    def learnable(sid, m, gen):
        first = 1 if gen == 2 else 3
        while sid:
            if any(first <= g <= gen for g in learn.get((sid, m), ())):
                return True
            sid = parents[sid]
        return False
    fiches = {g: load(cc_dir, f"usage{g}.json") for g in range(1, 10)}
    teams = {g: load(cc_dir, f"teams{g}.json") for g in range(2, 10) if os.path.exists(os.path.join(cc_dir, f"teams{g}.json"))}
    result, missing = {}, set()
    for gen in range(2, 8):
        def item(name, gen=gen):
            name = slug(name)
            for alias in (name, {"twisted-spoon": "twistedspoon", "never-melt-ice": "nevermeltice", "stick": "stick"}.get(name, name)):
                v = index.get(gen, {}).get(item_ids.get(alias))
                if v:
                    return v
            return None
        def key_of(name):
            sid, form = species.get(flat(name)), 0
            if sid is None and "-" in name:
                base, tail = name.split("-", 1)
                form = ROTOM.get(tail) if base == "Rotom" else FORMS.get(tail) if gen >= FORM_GEN.get(tail, 0) else None
                sid = species.get(flat(base)) if form else None
            return sid and (f"{sid}-{form}" if form else str(sid))

        def move_ids(names):
            out = []
            for m in names:
                m = "hiddenpower" if flat(m).startswith("hiddenpower") else flat(m)
                k = moves.get(MOVE_NAMES.get(m, m))
                if k is None and m:
                    missing.add(m)
                elif k and k not in out:
                    out.append(k)
            return out

        def item_list(names):
            out = []
            for it in names:
                if not it or SKIP_ITEMS.search(slug(it)) and slug(it) not in KEEP_ITEMS:
                    continue
                v = item(it)
                if v is None:
                    missing.add(f"{gen}:{it}")
                elif v not in out:
                    out.append(v)
            return out

        def mega(names):
            return any(it and SKIP_ITEMS.search(slug(it)) and slug(it) not in KEEP_ITEMS for it in names)

        def ability(name):
            return ability_ids.get(flat(name), 0) if gen > 2 else 0

        def nature(name):
            k = NATURES.index(flat(name)) if gen > 2 and flat(name) in NATURES else 0
            return k if k % 6 else -1

        def fiche(d, solo=False):
            def rank(u):
                return 2 if u["tier"].startswith("D") or u["tier"].endswith("Duo") else u["tier"].startswith("Champions")
            stats = [u for u in d["us"] if u["mv"] and not (solo and rank(u) == 2)]
            if not stats:
                return None
            u = min(stats, key=rank)
            by_nature = {}
            for n, pct in u["na"]:
                by_nature[n] = by_nature.get(n, 0) + pct
            mv = move_ids(m for m, _ in sorted(u["mv"], key=lambda x: -x[1]) if flat(m) not in ("nothing", "other"))
            best = max(by_nature, key=by_nature.get) if by_nature else ""
            return [*spread(mv), item_list(i for i, _ in sorted(u["it"], key=lambda x: -x[1])), nature(best),
                    ability(max(u["ab"], key=lambda x: x[1])[0]) if u["ab"] else 0, ""]

        def team_sets(g):
            out = {}
            for t in teams[g]:
                for m in t["mons"]:
                    key = key_of(m["sp"])
                    mv = move_ids(m["mv"])
                    if key and len(mv) >= 3 and not mega([m["it"]]):
                        entry = [mv, [], item_list([m["it"]]), nature(m["na"]), ability(m["ab"]), ""]
                        if entry not in out.setdefault(key, []):
                            out[key].append(entry)
            return out

        def adapt(key, entry, source):
            sid = int(key.split("-")[0])
            mv = [m for m in entry[0] + entry[1] if m not in NEVER and learnable(sid, m, gen)]
            head, more = spread(mv) if entry[1] else (mv, [])
            if len(mv) < 3 or all(m in status for m in head):
                return None
            split = (source < 4) != (gen < 4)
            return [head, more, entry[2], -1 if split else entry[3], entry[4], ""]

        limit = {2: 251, 3: 386, 4: 493, 5: 649, 6: 721, 7: 807}[gen]
        team, usage, show, other = team_sets(gen), {}, {}, {}
        for name, d in fiches[gen].items():
            key, entry = key_of(name), fiche(d)
            if key and entry:
                usage[key] = entry
        near = sorted((g for g in fiches if g != gen), key=lambda g: (abs(g - gen), -g))
        for plain, solo, g in [(p, s, g) for p in (True, False) for s in (True, False) for g in ([] if p else [gen]) + near]:
            for name, d in fiches[g].items():
                base = COSMETIC.sub("", name)
                key, entry = key_of(name if plain else base), fiche(d, solo)
                if not key or not entry or not plain and base == name or int(key.split("-")[0]) > limit:
                    continue
                if key not in usage and key not in team and key not in other:
                    entry = adapt(key, entry if plain else entry[:4] + [0, ""], g)
                    if entry:
                        other[key] = [entry]
        for g in (g for g in near if g in teams):
            for key, entries in team_sets(g).items():
                if key not in usage and key not in team and key not in other and int(key.split("-")[0]) <= limit:
                    entries = [e for e in (adapt(key, e, g) for e in entries) if e]
                    if entries:
                        other[key] = entries
        for name, d in load(sets_dir, f"gen{gen}.json").items():
            key = key_of(name)
            if key:
                show[key] = [[[], move_ids(s["moves"]), item_list(s.get("items", d.get("items", []))), -1,
                              ability((s.get("abilities") or d.get("abilities") or [""])[0]), role] for role, s in d["roles"].items()]
        block = {}
        for key in sorted({*team, *usage, *show, *other}, key=lambda k: [int(x) for x in k.split("-")]):
            block[key] = team.get(key, []) + ([usage[key]] if key in usage else []) or other.get(key) or show[key]
        print(gen, "fiches :", len(usage), "; équipes seules :", len({*team} - {*usage}), "; autre génération :", len(other),
              "; Showdown :", len(block) - len({*team, *usage, *other}))
        base_types = {}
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
    used = {s[4] for g in result.values() for sets in g["sets"].values() for s in sets}
    result["abilities"] = {r["ability_id"]: r["name"] for r in rows("ability_names")
                           if r["local_language_id"] == "5" and int(r["ability_id"]) in used}
    result["source"] = "Teams and usage from Coup Critique (coupcritique.fr); random battle sets from Pokemon Showdown via data.pkmn.cc (MIT License)"
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        json.dump(result, f, separators=(",", ":"))
    print(os.path.getsize(out))


if __name__ == "__main__":
    main(*sys.argv[1:5])

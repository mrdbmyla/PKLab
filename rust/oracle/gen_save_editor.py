import os
import sys

import save_ops as O
import save_samples

ROOT = O.ROOT
GOLDEN = os.path.join(ROOT, "rust", "crates", "pklab-save", "tests", "golden")
WORK = os.path.join(ROOT, "_3dstest", "rust_proto", "save")
TEXTS = O.NICKS + ["Farfetch'd", "ΌΣΟΣ", "ſ", "Straße", "Ꭰ", "ꭰ", "ŉ", "ᾳ", "Ǆ", "PORYGON2", "M. Mime", "Type:0"]


def small_functions():
    out = {"codes2": [O.G2.text(bytes([i])) for i in range(256)], "codes3": [O.SE.g3_text(bytes([i])) for i in range(256)],
           "national": [O.SE.gen3_species_to_national(i) for i in range(500)],
           "exp": [[O.SE.exp_for_level(g, n) for n in range(0, 102)] for g in range(8)],
           "casefold": [[t, t.casefold()] for t in map(O.clean, TEXTS)],
           "printable": [[a, b] for a, b in ranges(lambda c: chr(c).isprintable())], "names": [], "nicknames": [],
           "pockets": {f: O.brief(sorted(map(list, O.SE.item_pockets_default(f).items())))
                       for f in ("C", "GS", "FRLG", "RS", "E", "DP", "PT", "HGSS", "BW", "B2W2", "XY", "ORAS", "SM", "USUM")},
           "rules": []}
    for text in map(O.clean, TEXTS):
        for gen in (2, 3, 4, 5, 6):
            name = O.G2.encode(text) if gen == 2 else O.SE._encode_name(gen, text, 10 if gen == 3 else 11) if gen < 5 \
                else None
            if name is not None:
                out["names"].append([gen, text, name.hex()])
            try:
                got = O.SE._encode_nickname(gen, text).hex()
            except ValueError as e:
                got = {"msg": str(e)}
            out["nicknames"].append([gen, text, got])
    for gen, family in ((2, "C"), (3, "E"), (4, "PT"), (5, "BW"), (6, "XY"), (6, "ORAS"), (7, "SM"), (7, "USUM")):
        rules = O.SE.trade_evolution_rules(None, None, gen, family)
        out["rules"].append([gen, family, [[k, [list(r) for r in v]] for k, v in sorted(rules.items())]])
    return out


def ranges(test):
    out, start = [], None
    for c in range(0x10001):
        on = c < 0x10000 and test(c)
        if on and start is None:
            start = c
        elif not on and start is not None:
            out.append((start, c - 1))
            start = None
    return out


def main():
    os.makedirs(GOLDEN, exist_ok=True)
    cases = []
    for name, (raw, keys) in save_samples.samples().items():
        runs = [O.case(raw, key, f"{name}:{key}", 70 if k == 0 else 25) for k, key in enumerate(keys)]
        cases.append({"name": name, "raw": O.sparse(raw), "runs": runs})
        print(name, len(raw), [len(r["out"]) for r in runs], sum("err" in o for r in runs for o in r["out"]))
    O.dump(os.path.join(GOLDEN, "editor.json"), cases)
    O.dump(os.path.join(GOLDEN, "small.json"), small_functions())


def corpus_files():
    base = os.path.join(ROOT, "_3dstest")
    skip = {"rust_target", "motion_libs", "venv_build", "ctr23"}
    for folder, folders, files in os.walk(base):
        folders[:] = [f for f in folders if f not in skip and f != ".git"]
        if folder == WORK:
            folders[:] = []
        for name in files:
            if name.endswith(".sav") or name == "main":
                path = os.path.join(folder, name)
                if os.path.getsize(path) >= 0x8000:
                    yield path


def generation(raw):
    try:
        return O.SE.open_save_bytes(raw).gen
    except Exception:
        return None


def corpus(count):
    seen, cases = set(), []
    for path in corpus_files():
        with open(path, "rb") as f:
            raw = f.read()
        sha = O.digest(raw)
        if sha in seen:
            continue
        seen.add(sha)
        cases.append({"path": os.path.relpath(path, os.path.join(ROOT, "_3dstest")), "sha": sha, "gen": generation(raw),
                      "runs": [O.case(raw, None, sha, count)]})
    O.dump(os.path.join(WORK, "corpus_editor.json"), cases)
    print(len(cases), "sauvegardes")


if __name__ == "__main__":
    if sys.argv[1:2] == ["corpus"]:
        corpus(int(sys.argv[2]) if len(sys.argv) > 2 else 60)
    else:
        main()

import hashlib
import json
import os
import shutil
import sys
import time

import gen_rom_corpus as base_corpus

ROOT, OUT = base_corpus.ROOT, base_corpus.OUT
CTR = os.path.join(ROOT, "_3dstest", "exe2m", "ctr23", "roms")
CTR_VG = {"Y": 15, "RO": 16, "S": 17, "US": 18}
FAMILY = {"or": "GSC", "ag": "GSC", "cr": "GSC", "Y": "XY", "RO": "ORAS", "S": "SM", "US": "USUM"}
VALUES = ["always", "2", "3", "7", "64,5", " 100 ", "512", "1000", "4096", "8192", "20000", "65536", "1,5", "70000", "abc", "", "nan"]
WORK = os.path.join(OUT, "outils")
AZAHAR = "Z:\\azahar"


def sha(path):
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        while block := f.read(1 << 22):
            digest.update(block)
    return digest.hexdigest()


def attempt(call):
    try:
        return {"ok": call()}
    except Exception as error:
        return {"error": f"{type(error).__name__}: {error}"}


def clean():
    shutil.rmtree(WORK, ignore_errors=True)
    os.makedirs(WORK)


def outputs(stem):
    out = {}
    for folder, _, names in os.walk(WORK):
        for name in names:
            short = os.path.relpath(os.path.join(folder, name), WORK).replace("\\", "/")
            if short.startswith(stem):
                out[short] = sha(os.path.join(folder, name))
    return out


def rows(name, path, vg):
    import bw2_coop_rom
    import ctr_rom
    import randomizer
    import rom_finder
    import save_editor
    import shiny_patch
    ext = os.path.splitext(path)[1]
    ctr = name in CTR_VG
    engine, game = rom_finder.identify(path)
    yield "identify", None, {"ok": [engine, game]}
    text = lambda table: {str(k): list(v) if isinstance(v, (bytes, list)) else v for k, v in table.items()}
    yield "species", None, attempt(lambda: text(save_editor.species_table(path)))
    yield "pockets", None, attempt(lambda: text(save_editor.item_pockets(path)))
    yield "names", None, attempt(lambda: (lambda t: t and text(t))(save_editor.species_names_raw(path)))
    gen = {".gbc": 2, ".gba": 3, ".nds": 4 if vg < 11 else 5, ".3ds": 6 if vg < 17 else 7}[ext]
    rules = lambda: save_editor.trade_evolution_rules(path, 0, gen, FAMILY.get(name, ""))
    yield "trades", gen, attempt(lambda: {str(k): [list(x) for x in v] for k, v in rules().items()})
    if name == "b2" or name == "bw":
        yield "coop", None, attempt(lambda: (lambda r: r and [r.game, r.code.decode(), *r[2:]])(bw2_coop_rom.verified_bw2_rom(path)))
    clean()
    if ctr:
        code = ctr_rom.exefs_code(path)
        yield "code", None, {"ok": hashlib.sha256(code).hexdigest()}
        for value in VALUES:
            def patched():
                ips, p = shiny_patch.ctr_patch(code, value)
                return [hashlib.sha256(ips).hexdigest(), p["t"], p["label"]]
            yield "ctr_shiny", value, attempt(patched)
    if not ctr or name in ("Y", "S"):
        fiche_path = os.path.join(ROOT, "data", "fiche", f"vg_{vg}.json")
        for value in ["512"] if ctr else VALUES:
            for side in (False, True):
                src = os.path.join(WORK, "src" + ext)
                if not os.path.exists(src):
                    os.link(path, src) if False else shutil.copyfile(path, src)
                if side:
                    shutil.copyfile(fiche_path, os.path.join(WORK, "src.pklab.json"))
                result = attempt(lambda: shiny_patch.make_shiny_rom(src, os.path.join(WORK, "out" + ext), value, AZAHAR))
                yield "shiny", [value, side], dict(result, files=outputs("out"))
                for item in os.listdir(WORK):
                    if item.startswith("out") or item == "src.pklab.json":
                        full = os.path.join(WORK, item)
                        shutil.rmtree(full) if os.path.isdir(full) else os.remove(full)
        clean()
        with open(fiche_path, encoding="utf-8") as f:
            fiche = json.load(f)
        call = lambda: randomizer.make_trade_rom(path, os.path.join(WORK, "out" + ext), game, fiche, AZAHAR, set())
        yield "trade_rom", vg, dict(attempt(call), files=outputs("out"))
        clean()


def whole_files(name, path, vg):
    import i18n
    import randomizer_gen6
    import randomizer_gen7
    i18n.LANG = "en"
    module = randomizer_gen6 if vg < 17 else randomizer_gen7
    with open(os.path.join(OUT, f"corpus_{name}.jsonl"), encoding="utf-8") as f:
        cases = [json.loads(line) for line in f]
    for wanted in ("tout1", "hardcore"):
        case = next(c for c in cases if c["case"] == wanted and c["lang"] == "fr" and "error" not in c)
        with open(os.path.join(ROOT, "data", "fiche", f"vg_{vg}.json"), encoding="utf-8") as f:
            fiche = json.load(f)
        clean()
        options = dict(case["options"], seed=case["seed"])
        start = time.time()
        result = attempt(lambda: module.randomize(path, options, os.path.join(WORK, "out.3ds"), fiche, os.path.join(WORK, "out_azahar"))[2]["changes"])
        yield "ctr_random", options, dict(result, seconds=round(time.time() - start, 2), files=outputs("out"))
    clean()


def main():
    roms = [(n, p, v) for n, (p, v) in base_corpus.ROMS.items()]
    roms += [(n, os.path.join(CTR, n + ".3ds"), v) for n, v in CTR_VG.items()]
    whole = sys.argv[1:] == ["3ds"]
    make = whole_files if whole else rows
    roms = [r for r in roms if not whole or r[0] in CTR_VG]
    with open(os.path.join(OUT, "outils_3ds.jsonl" if whole else "outils.jsonl"), "w", encoding="utf-8", newline="\n") as f:
        for name, path, vg in roms:
            for kind, arg, result in make(name, path, vg):
                f.write(json.dumps({"rom": name, "kind": kind, "arg": arg, **result}, ensure_ascii=False) + "\n")
                f.flush()
            print(name, flush=True)
    shutil.rmtree(WORK, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())

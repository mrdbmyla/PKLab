import gzip
import hashlib
import json
import os
import shutil
import sys
import tempfile
import time
import urllib.error
from multiprocessing import Pool

from PIL import Image

Image.MAX_IMAGE_PIXELS = None

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
OUT = os.path.join(ROOT, "rust", "crates", "pklab-live", "tests", "data", "live_nds_maps.json.gz")
CACHE = os.path.join(ROOT, "map_cache")
FIRST = os.path.join(ROOT, "_3dstest", "exe2m", "ds_walk")
RANDOM = os.path.join(ROOT, "_3dstest", "rust_proto", "ds", "sortie", "roms")
KEYS = {"dp": "POKEMON D", "pt": "POKEMON PL", "ss": "POKEMON SS", "bw": "POKEMON W", "b2": "POKEMON B2"}
HOURS = [3, 8, 12, 18, 23]

import ds_water
import gen4_maps
import gen5_maps


def offline(request, timeout=None):
    raise urllib.error.URLError("hors ligne")


def picture(path):
    with Image.open(path) as image:
        return [*image.size, hashlib.sha1(image.convert("RGB").tobytes()).hexdigest()]


def log_shape(text):
    return text.split(" : ")[0] if "plan indisponible" in text else text


def zone(case, folder, number, month):
    logs = []
    key, scan = case["key"], ()
    try:
        if case["gen"] == 4:
            bundle = gen4_maps.get_zone_bundle(key, number, logs.append, scan)
        else:
            bundle = gen5_maps.get_zone_bundle(key, number, logs.append, scan, month)
    except Exception:
        bundle = "erreur"
    shown, wild = None, None
    if isinstance(bundle, dict):
        if bundle["image"]:
            shown = picture(os.path.join(folder, bundle["image"][1:]))
        if case["gen"] == 4:
            wild = []
            for hour in HOURS:
                try:
                    wild.append(gen4_maps.build_encounters(key, bundle["gen4Raw"], hour))
                except Exception:
                    wild.append("erreur")
    return [bundle, shown, wild, [log_shape(text) for text in logs]]


def water(path):
    known = ds_water.WaterMap(path)
    known._load()
    out, wet = [], 0
    for number in range(620):
        bits = "".join("1" if known.is_water(number, (37 * i + 13 * number) % 1100, (91 * i + 7 * number) % 1100) else "0" for i in range(300))
        wet += bits.count("1")
        out.append(bits)
    return [hashlib.sha1("".join(out).encode()).hexdigest(), wet]


def fighters(key):
    asks = [([[number, kind] for kind in range(256)], []) for number in range(840)]
    asks += [([[number % 840, kind] for number in range(7 * s, 7 * s + 40) for kind in range(256)], [s]) for s in range(1, 650)]
    out = []
    for candidates, species in asks:
        found = gen5_maps.trainer_lookup(key, candidates, species)
        out.append(found and [found["name"], found["cls"]])
    return out


def bare(pattern):
    return pattern.pattern.replace("\\", "")


def run(case):
    folder = tempfile.mkdtemp(prefix="pklab_nds_maps_")
    try:
        cache = os.path.join(folder, "map_cache")
        for repo in ("pokediamond", "pokeplatinum", "pokeheartgold"):
            if case["gen"] == 4:
                shutil.copytree(os.path.join(CACHE, repo), os.path.join(cache, repo), ignore=shutil.ignore_patterns("images"))
        gen4_maps._BASE_DIR = gen5_maps._BASE_DIR = folder
        gen4_maps.CACHE_DIR_ROOT, gen5_maps.CACHE_DIR = cache, os.path.join(cache, "gen5")
        gen4_maps.urllib.request.urlopen = offline
        gen4_maps._mem_cache.clear()
        for maps in (gen4_maps, gen5_maps):
            maps._rom_data.clear()
        maps = gen4_maps if case["gen"] == 4 else gen5_maps
        maps.set_rom_path(case["key"], case["rom"])
        start = time.time()
        wanted = [zone(case, folder, *ask) for ask in case["asks"]]
        case = dict(case, wanted=wanted)
        if case["extra"]:
            case["water"] = water(case["rom"])
            if case["gen"] == 5:
                case["trainers"] = fighters(case["key"])
                case["texts"] = [[bare(p) for p in kind] for kind in gen5_maps.battle_dialogue_patterns(case["key"])]
        return dict(case, seconds=round(time.time() - start))
    finally:
        shutil.rmtree(folder, ignore_errors=True)


def digest(value):
    return hashlib.sha1(json.dumps(value, ensure_ascii=False).encode()).hexdigest()[:12]


def main():
    args = dict(arg.split("=", 1) for arg in sys.argv[1:])
    step, slices = int(args.get("pas", 61)), int(args.get("parts", 1))
    kinds = args.get("roms", "origine").split(",")
    cases = []
    for short, key in KEYS.items():
        if args.get("jeux") and short not in args["jeux"].split(","):
            continue
        gen = 5 if short in ("bw", "b2") else 4
        for kind in kinds:
            rom = os.path.join(FIRST, short + ".nds") if kind == "origine" else os.path.join(args.get("dossier", RANDOM), f"{short}_{kind}.nds")
            count = 660 if gen == 4 else 640
            asks = [[z, z // step % 4 + 1] for z in range(int(args.get("debut", 30)), count, step)]
            for i in range(slices):
                cases.append({"gen": gen, "key": key, "rom": rom, "asks": asks[i::slices], "extra": i == 0})
    with Pool(int(args.get("taches", 4))) as pool:
        cases = pool.map(run, cases, 1)
    zones = [row for case in cases for row in case["wanted"]]
    for case in cases:
        print(case["key"], os.path.basename(case["rom"]), len(case["asks"]), "zones", case["seconds"], "s", "eau", case.get("water", ["", ""])[1],
              "dresseurs", sum(map(bool, case.get("trainers", []))), "textes", [len(kind) for kind in case.get("texts", [])],
              "erreurs", sum(row[0] == "erreur" for row in case["wanted"]), "absentes", sum(row[0] is None for row in case["wanted"]),
              "images", sum(row[1] is not None for row in case["wanted"]),
              "rencontres", sum(bool(isinstance(row[0], dict) and (row[0].get("encounters") or row[0].get("gen4Raw"))) for row in case["wanted"]))
    print({text[:40] for row in zones for text in row[3] if "indisponible" in text})
    if "plein" not in args:
        for case in cases:
            case["wanted"] = [digest(row) for row in case["wanted"]]
            for name in ("trainers", "texts"):
                if name in case:
                    case[name] = digest(case[name])
            case["rom"] = os.path.relpath(case["rom"], ROOT).replace(os.sep, "/")
            del case["seconds"]
    with open(args.get("out", OUT), "wb") as f:
        f.write(gzip.compress(json.dumps(cases, ensure_ascii=False, separators=(",", ":")).encode("utf-8"), 9, mtime=0))


if __name__ == "__main__":
    main()

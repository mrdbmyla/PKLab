import gzip
import hashlib
import json
import os
import random
import shutil
import struct
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
OUT = os.path.join(ROOT, "rust", "crates", "pklab-live", "tests", "data", "live_ctr_maps.json.gz")

import ctr_maps
import ctr_rom

ROMS = [("POKEMON Y", "_3dstest/exe2m/ctr23/roms/Y.3ds"), ("POKEMON OR", "_3dstest/exe2m/ctr23/roms/RO.3ds"),
        ("POKEMON S", "_3dstest/exe2m/ctr23/roms/S.3ds"), ("POKEMON US", "_3dstest/exe2m/ctr23/roms/US.3ds"),
        ("POKEMON X", "_3dstest/rust_proto/ctr/roms/Y_hardcore.3ds"), ("POKEMON AS", "_3dstest/rust_proto/ctr/roms/RO_rand.3ds"),
        ("POKEMON M", "_3dstest/rust_proto/ctr/roms/S_rand.3ds"), ("POKEMON UM", "_3dstest/rust_proto/ctr/roms/US_hc.3ds")]
NIGHT = [False]
FLAT = []
ASTRAY = []
GARC = ctr_rom.garc


def garc(data):
    if len(data) > 0x20 and data[:4] == b"CRAG":
        head, start = struct.unpack_from("<I", data, 4)[0], struct.unpack_from("<I", data, 16)[0]
        size, count = struct.unpack_from("<IH", data, head + 4)
        places = struct.unpack_from(f"<{count}I", data, head + 0xC)
        if any(head + size + 0xC + place + 16 > start for place in places):
            ASTRAY.append(count)
            raise ValueError("index hors de l'archive")
    return GARC(data)


ctr_rom.garc = garc


def digest(raw):
    return hashlib.sha1(raw).hexdigest()[:12]


def hours():
    kept, out = ctr_maps.time, {}
    try:
        for key in ctr_maps.GAMES:
            rows = []
            for shift in [None, *range(24)]:
                ctr_maps.clock_shift.clear()
                if shift is not None:
                    ctr_maps.clock_shift[key] = shift
                for hour in range(24):
                    ctr_maps.time = type("Clock", (), {"localtime": staticmethod(lambda h=hour: type("Now", (), {"tm_hour": h}))})
                    rows.append([shift, hour, ctr_maps.game_hour(key), ctr_maps.is_night(key)])
            out[key] = rows
    finally:
        ctr_maps.time = kept
        ctr_maps.clock_shift.clear()
    return out


def wound(path, key, rng):
    game, spots = ctr_maps.GAMES[key], []
    fs = ctr_rom.RomFS(path)
    names = [game["zones"], game["text"]] + [game[k] for k in ("worlds", "areas") if game.get(k)]
    names += [game["townmap"][k] for k in ("alola", "archive", "points") if game["townmap"].get(k)]
    weights = [6, 1, 3, 6, 1, 1][:len(names)]
    for _ in range(rng.choice([1, 3, 40, 400])):
        at, size = fs.files[rng.choices(names, weights)[0]]
        head = rng.random() < 0.002
        spots.append((at + rng.randrange(0x400 if head else 0x4000 if size > 0x8000 else size // 2, size if not head else 0x800), rng.randrange(256)))
    fs.close()
    return spots


def patch(path, spots):
    old = []
    with open(path, "r+b") as f:
        for at, value in spots:
            f.seek(at)
            old.append((at, f.read(1)[0]))
            f.seek(at)
            f.write(bytes([value]))
    return old[::-1]


def read(key, path, zones=None, step=1):
    folder = tempfile.mkdtemp(prefix="pklab_ctr_maps_")
    pictures = {}
    save = ctr_maps._save_png

    def saved(name, w, h, rows):
        if not w or not h:
            FLAT.append(name)
            raise ValueError("image sans surface")
        pictures[name] = [w, h, digest(b"".join(rows[y * (4 * w + 1) + 1:(y + 1) * (4 * w + 1)] for y in range(h)))]
        return save(name, w, h, rows)
    ctr_maps.BASE_DIR, ctr_maps._save_png = folder, saved
    ctr_maps.is_night = lambda _key: NIGHT[0]
    ctr_maps._ROMS.clear()
    ctr_maps.set_rom_path(key, path)
    start = time.time()
    try:
        try:
            count = ctr_maps._load(key)["count"]
        except Exception:
            return {"count": None, "rows": [], "pictures": {}}
        rows, notes = [], [0, 0, 0]
        for zone in zones or [*range(0, count, step), count, 65535]:
            row = [zone]
            for night in (False, True):
                NIGHT[0] = night
                try:
                    bundle = ctr_maps.get_zone_bundle(key, zone)
                except Exception:
                    row.append("erreur")
                    continue
                row.append(bundle and digest(json.dumps(bundle, ensure_ascii=False).encode("utf-8")))
                if bundle:
                    notes = [notes[0] + bool(bundle["encounters"]), notes[1] + bool(bundle["image"]), notes[2] + bundle["cave"]]
            rows.append(row)
        errors = sum(r.count("erreur") for r in rows)
        print(key, path[-24:], count, "zones", len(rows), "lues, rencontres", notes[0], "images", notes[1], "grottes", notes[2], "erreurs", errors,
              "cartes", len(pictures), round(time.time() - start), "s", flush=True)
        return {"count": count, "rows": rows, "pictures": pictures}
    finally:
        ctr_maps._save_png = save
        shutil.rmtree(folder, ignore_errors=True)


def main():
    args = dict(arg.split("=", 1) for arg in sys.argv[1:])
    is_night = ctr_maps.is_night
    cases, clock = [], hours()
    if args.get("abime"):
        rng = random.Random(int(args.get("seed", 5)))
        for spec in args["abime"].split(";"):
            key, path = spec.split("@")
            for _ in range(int(args.get("cas", 20))):
                spots = wound(path, key, rng)
                old = patch(path, spots)
                try:
                    cases.append({"key": key, "path": path, "wounds": spots, **read(key, path, None, int(args.get("pas", 7)))})
                finally:
                    patch(path, old)
    else:
        for key, path in ROMS:
            cases.append({"key": key, "path": path, "wounds": [], **read(key, os.path.join(ROOT, path))})
    ctr_maps.is_night = is_night
    with open(args.get("out", OUT), "wb") as f:
        f.write(gzip.compress(json.dumps({"hours": clock, "cases": cases}, separators=(",", ":")).encode("utf-8"), 9, mtime=0))
    print(len(cases), "cas", os.path.getsize(args.get("out", OUT)), "octets,", len(FLAT), "images sans surface et", len(ASTRAY), "index faux neutralisés")


if __name__ == "__main__":
    main()

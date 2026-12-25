import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORK = tempfile.TemporaryDirectory(prefix="pklab_catch_", ignore_cleanup_errors=True)
BASE = Path(WORK.name)
os.environ.update(PKLAB_TEST_DATA_DIR=str(BASE), PKLAB_PORT="8739", PKLAB_SOCIAL_CONFIG=str(BASE / "profil.json"),
                  PKLAB_SOCIAL_RELAY="http://127.0.0.1:9", APPDATA=str(BASE))
sys.path[:0] = [str(ROOT / "app"), str(ROOT / "rust")]

import app
import cargo
import gen4_maps

ROMS = ROOT / "_3dstest"
GAMES = [(2, "GOLD", "banc/roms/or.gbc"), (3, "EMERALD", "banc/roms/em.gba"), (3, "FIRERED", "banc/roms/rf.gba"),
         (3, "RUBY", "banc/roms/ru.gba"), (4, "POKEMON D", "exe2m/ds_walk/dp.nds"), (4, "POKEMON PL", "exe2m/ds_walk/pt.nds"),
         (4, "POKEMON SS", "exe2m/ds_walk/ss.nds"), (5, "POKEMON W", "exe2m/ds_walk/bw.nds"), (5, "POKEMON B2", "exe2m/ds_walk/b2.nds"),
         (6, "POKEMON Y", "exe2m/ctr23/roms/Y.3ds"), (6, "POKEMON OR", "exe2m/ctr23/roms/RO.3ds"),
         (7, "POKEMON S", "exe2m/ctr23/roms/S.3ds"), (7, "POKEMON US", "exe2m/ctr23/roms/US.3ds")]
LAST = {2: 251, 3: 386, 4: 493, 5: 649, 6: 721, 7: 807}
BALLS = {2: [1, 2, 4, 5, 157, 159, 160, 161, 164, 165, 166, 177], 3: range(1, 13), 4: [*range(1, 17), *range(492, 501)],
         5: [*range(1, 17), *range(492, 500), 576], 6: [*range(1, 17), *range(492, 500), 576], 7: [*range(1, 17), *range(492, 500), 576, 851]}
KINDS = ["land", "water", "oldRod", "goodRod", "superRod", "rockSmash", "darkGrass", "fishing", "fishSpots"]


def offline(request, timeout=None):
    raise urllib.error.URLError("hors ligne")


def rows(rng, gen, species):
    out = []
    for _ in range(rng.randrange(1, 6)):
        low = rng.randrange(1, 90)
        out.append({"species": species if rng.random() < .3 else rng.randrange(1, LAST[gen] + 1), "minLevel": low,
                    "maxLevel": low + rng.randrange(12), "rate": rng.randrange(1, 60)})
    return out


def wild(rng, gen, species):
    return {kind: rows(rng, gen, species) for kind in rng.sample(KINDS, rng.randrange(0, 4))}


def mon(rng, gen, species):
    top = rng.randrange(1, 400)
    out = {"species": species, "level": rng.choice([None, 0, *range(1, 101)]), "hpMax": rng.choice([None, 0, *[top] * 20]), "hpCur": rng.randrange(1, top + 1),
           "form": rng.choice([0, 0, 0, 1, 2]), "gender": rng.choice(["M", "F", None])}
    if gen == 2:
        out["ivs"] = {key: rng.randrange(16) for key in ("hp", "atk", "def", "spa", "spd", "spe")}
    elif gen > 2:
        out["pid"] = rng.choice([None, rng.randrange(1 << 32), rng.randrange(1 << 32)])
    return out


def raws(key, rom):
    gen4_maps.set_rom_path(key, str(rom))
    out = []
    for zone in range(600):
        header = gen4_maps.zone_header(key, zone)
        raw = header and gen4_maps._raw_encounters(key, zone, header, ())
        if raw:
            out.append(raw)
    return out


class Fake:
    def __init__(self, **fields):
        self.__dict__.update(fields)


def catch(rng, gen, game, wilds):
    species = rng.randrange(1, LAST[gen] + 1)
    foe = mon(rng, gen, species)
    lead = rng.choice([None, mon(rng, gen, rng.choice([species, rng.randrange(1, LAST[gen] + 1)]))])
    if lead:
        lead["level"] = rng.randrange(1, 101)
    bundle = {"cave": rng.choice([True, False, None])}
    if gen == 3:
        bundle["underwater"] = rng.choice([True, False, None])
    if wilds and rng.random() < .8:
        raw = rng.choice(wilds)
        bundle.update(gen4Game=game, gen4Raw=raw)
        known = [m for rows in (gen4_maps.build_encounters(game, raw, 12) or {}).values() for m in rows]
        if known and rng.random() < .7:
            met = rng.choice(known)
            foe.update(species=met["species"], level=met["minLevel"])
    elif rng.random() < .9:
        bundle["encounters"] = wild(rng, gen, species)
    balls = rng.choice([None, [], *[[[ball, rng.randrange(0, 9)] for ball in rng.sample(list(BALLS[gen]), 5)]] * 8])
    owned = rng.choice([None, sorted(rng.sample(range(1, LAST[gen] + 1), rng.randrange(1, LAST[gen])))])
    clock = [rng.randrange(1, 13), rng.randrange(24)] if gen in (4, 5) else None
    return {"foe": foe, "lead": lead, "balls": balls, "owned": owned, "bundle": bundle, "clock": clock,
            "status": rng.choice([0, 0, 1, 3, 8, 16, 32, 64, 128]), "turns": rng.choice([None, *range(40)]),
            "fish": rng.choice([None, True, False]) if gen == 2 else None, "contest": gen == 2 and rng.random() < .1,
            "safari": gen == 3 and rng.random() < .1}


def python_catch(case, gen, game):
    app.STATE = Fake(game_clock=case["clock"] and tuple(case["clock"]))
    app.TRACKER = Fake(fight=lambda *_: (case["turns"], None))
    lead = case["lead"]
    players = [{"mon": lead}] if lead else []
    context = {"gen": gen, "balls": case["balls"], "owned": case["owned"] and set(case["owned"]), "fish": case["fish"],
               "contest": case["contest"], "safari": case["safari"]}
    return app.State._catch_odds(Fake(minimap_bundle=case["bundle"]), context, game, case["foe"], players, case["status"])


def chart(rng, gen, game, wilds):
    bundle = {"name": f"Zone_{rng.randrange(99)}", "displayName": "Zone", "width": 320, "height": 640, "image": "/map_cache/x.png"}
    if rng.random() < .3:
        bundle["pending"] = True
    if rng.random() < .5:
        bundle.update(originX=rng.randrange(-64, 64), originY=rng.randrange(-64, 64))
    if rng.random() < .3:
        bundle.update(dotX=rng.choice([None, 12, 3.5]), dotY=rng.choice([None, 7, 9.25]))
    if wilds:
        bundle.update(gen4Game=game, gen4Raw=rng.choice([None, *rng.sample(wilds, 9)]), soulArea=rng.choice([None, 4]))
    else:
        bundle["encounters"] = rng.choice([None, wild(rng, gen, 1), wild(rng, gen, 25)])
    return {"bundle": bundle, "x": rng.randrange(900), "y": rng.randrange(900), "hour": rng.randrange(24),
            "owned": rng.choice([None, [], sorted(rng.sample(range(1, LAST[gen] + 1), LAST[gen] // 2))])}


def python_map(case):
    owned = case["owned"]
    app.STATE = Fake(minimap_bundle=case["bundle"], minimap_pos={"x": case["x"], "y": case["y"]}, hack_mode=False, nds_game_key=None,
                     game_clock=(5, case["hour"]), catch_ctx={"t": time.time(), "owned": None if owned is None else set(owned)})
    call, sent = object.__new__(app.Handler), []
    call.path, call._send_json = "/api/minimap", sent.append
    call._get()
    return sent[0]


def main(count):
    urllib.request.urlopen = offline
    for name in ("pokediamond", "pokeplatinum", "pokeheartgold"):
        shutil.copytree(ROOT / "map_cache" / name, BASE / "map_cache" / name, ignore=shutil.ignore_patterns("images"), dirs_exist_ok=True)
    gen4_maps.CACHE_DIR_ROOT = str(BASE / "map_cache")
    app.CURRENT_ENGINE_KEY = "melonds"
    rng, groups = random.Random("PKLab chances"), []
    for gen, game, rom in GAMES:
        rom = ROMS / rom
        if not rom.exists():
            print("sans ROM :", game)
            continue
        app.CURRENT_ROM_PATH = str(rom)
        wilds = raws(game, rom) if gen == 4 else []
        catches = [catch(rng, gen, game, wilds) for _ in range(count)]
        maps = [chart(rng, gen, game, wilds) for _ in range(count // 4)]
        for case in catches:
            case["want"] = python_catch(case, gen, game)
        for case in maps:
            case["want"] = python_map(case)
        shown = sum(bool(case["want"] and case["want"]["balls"]) for case in catches)
        print(f"{game} : {len(wilds)} zones, {shown} chances affichées sur {count}, {sum(bool(c['want'].get('encounters')) for c in maps)} cartes peuplées", flush=True)
        groups.append({"gen": gen, "game": game, "rom": str(rom), "catches": catches, "maps": maps})
    out = BASE / "catch.json"
    out.write_text(json.dumps({"base": str(BASE), "groups": groups}), encoding="utf-8")
    env = dict(cargo.environment(), PKLAB_CATCH=str(out))
    os.environ["PATH"] = env["PATH"]
    command = ["cargo", "test", "-j", "4", "-p", "pklab-play", "--test", "catch", "--", "--ignored", "--nocapture"]
    return subprocess.run(command, cwd=ROOT / "rust", env=env).returncode


if __name__ == "__main__":
    sys.exit(main(int(sys.argv[1]) if len(sys.argv) > 1 else 400))

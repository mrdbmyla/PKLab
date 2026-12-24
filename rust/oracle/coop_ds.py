import ast
import hashlib
import json
import os
import random
import struct
import sys
import tempfile

sys.dont_write_bytecode = True
ROOT = os.environ.get("PKLAB_ROOT", r"C:\pkmn")
sys.path.insert(0, os.path.join(ROOT, "app"))

import numpy
from PIL import Image

import coop_any
import coop_collision
import coop_ds_walk as walk
import coop_maps
import coop_overlay_any
import coop_talk
import gen4_maps
import gen5_maps
import melon_depth

ROMS = os.path.join(ROOT, "_3dstest", "exe2m", "ds_walk")
KEYS = {"dp": "POKEMON D", "pt": "POKEMON PL", "ss": "POKEMON SS", "bw": "POKEMON B", "b2": "POKEMON B2"}
SEED = 20261224
SCALE = int(sys.argv[2]) if len(sys.argv) > 2 else 1


def sha(data):
    return hashlib.sha256(data).hexdigest()


def bits(value):
    return struct.pack("<d", float(value)).hex()


def sheets(name, folder):
    path = os.path.join(ROMS, name + ".nds")
    gen, sheet = walk.ds_sheet(path, folder)
    frames, surf = walk.load_frames(sheet), walk.load_surf(sheet)
    out = [[[sha(image.tobytes()) for image in variant[facing]] for facing in walk.FACINGS] for variant in frames]
    ride = surf and [[sha(row[facing].tobytes()) for facing in walk.FACINGS] for row in surf]
    return {"gen": gen, "walk": out, "ride": ride}, frames, surf


def zones(name, rng):
    path, key = os.path.join(ROMS, name + ".nds"), None
    with open(path, "rb") as file:
        key = file.read(12).split(b"\0")[0].decode().rstrip()
    gen4_maps._ROM_PATHS[key] = path
    gen5_maps._ROM_PATHS[key] = path
    found = [[x, y, coop_maps._ds_cell_zone(key, x, y)] for x in range(-32, 1400, 64) for y in range(-32, 1400, 64)]
    more = [[x, y, coop_maps._ds_cell_zone(key, x, y)] for x, y in
            ((rng.randint(-2000, 3000), rng.randint(-2000, 3000)) for _ in range(50 * SCALE))]
    more += [[2 ** 31 - 1, -2 ** 31, coop_maps._ds_cell_zone(key, 2 ** 31 - 1, -2 ** 31)]]
    return {"key": key, "cells": found + more}


def scattered(seed):
    values = noise(seed, 4 * 32 * 32)
    return bytearray((0, 255, value // 3 % 256)[value % 3] for value in values)


def composites():
    out = []
    for run in range(66):
        empty, under, over = run % 33, scattered(run), scattered(1000 + run)
        for line in range(empty, 32):
            over[line * 128 + 3:line * 128 + 128:4] = bytes(32)
        base = Image.frombytes("RGBA", (32, 32), bytes(under))
        top = Image.frombytes("RGBA", (32, 32), bytes(over))
        base.alpha_composite(top)
        out.append([run, empty, sha(base.tobytes()), sha(walk._with_shadow(top).tobytes())])
    return out


def walkers(rng):
    runs = []
    for _ in range(3 * SCALE):
        x, y, now = rng.randrange(1000), rng.randrange(1000), rng.random() * 1e5
        walker, steps, start = walk.Walker(x, y), [], [x, y]
        gait = rng.randrange(3)
        for _ in range(400):
            if rng.random() < 0.08:
                gait = rng.randrange(3)
            if rng.random() < 0.12:
                reach = 40 if rng.random() < 0.05 else 1 + gait
                x, y = x + rng.randint(-reach, reach), y + rng.randint(-reach, reach)
            dt = rng.choice((1 / 60, 1 / 30, 0.1, 0.0, rng.random() / 20))
            now += dt
            moving = walker.step(dt, x, y, gait, now)
            steps.append([bits(dt), bits(now), x, y, gait, moving, walk.FACINGS.index(walker.facing), walker.frame(moving),
                          bits(walker.x), bits(walker.y), bits(walker.travel),
                          None if walker.rate is None else bits(walker.rate)])
        runs.append([start, steps])
    return runs


def cameras(rng):
    runs = []
    for _ in range(3 * SCALE):
        x, y, now, zone = rng.randrange(1000), rng.randrange(1000), rng.random() * 1e5, 7
        camera, steps = walk.Camera(), []
        for _ in range(300):
            if rng.random() < 0.15:
                step = rng.choice(((1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (30, -4)))
                x, y = x + step[0], y + step[1]
            if rng.random() < 0.01:
                zone += 1
            now += rng.choice((1 / 60, 1 / 30, rng.random() / 5))
            steps.append([bits(now), x, y, zone, *map(bits, camera.follow(now, x, y, zone))])
        runs.append(steps)
    return runs


class Ram:
    def __init__(self, size):
        self.data = bytearray(size)
        self.pm = self

    def host(self, address):
        return address - walk.NDS_RAM

    def read_bytes(self, address, size):
        if address < 0 or address + size > len(self.data) and size < 0x1000:
            raise ValueError(address)
        return bytes(self.data[address:address + size])


def trackers(rng):
    runs = []
    for _ in range(3 * SCALE):
        size = 0x1000
        ram, tracker, steps = Ram(size), walk.FineTracker(), []
        x, y, now = rng.randrange(900), rng.randrange(900), rng.random() * 100
        places = [4 * rng.randrange(size // 4 - 3) for _ in range(rng.choice((1, 3, 5, 20)))]
        for _ in range(200):
            now += rng.choice((1 / 60, 1 / 60, 1 / 30, 0.3))
            if rng.random() < 0.1:
                x += rng.choice((-1, 1))
            if rng.random() < 0.03:
                places = [4 * rng.randrange(size // 4 - 3) for _ in places]
            writes = []
            for place in places:
                part = rng.choice((0, 0, 0, rng.randrange(-65536, 65536), rng.randrange(-90000, 90000)))
                raw = struct.pack("<iIi", (x * 16 + 8) * 4096 + part, 0, (y * 16 + 8) * 4096)
                ram.data[place:place + 12] = raw
                writes.append([place, raw.hex()])
            found = tracker.read(now, ram, x, y)
            steps.append([bits(now), x, y, writes, None if found is None else list(map(bits, found))])
        runs.append(steps)
    return runs


def places(rng):
    out = []
    for _ in range(150 * SCALE):
        gen, spread = rng.choice((4, 5)), rng.choice((3, 12, 60, 1e6))
        camera = rng.random() * 1000, rng.random() * 1000
        walker = tuple(value + (rng.random() - 0.5) * 2 * spread for value in camera)
        out.append([gen, *map(bits, walker + camera), *map(bits, walk.place_scaled(gen, *walker, *camera))])
    return out


def projects(rng):
    out = []
    for _ in range(100 * SCALE):
        gen, dx, dy = rng.choice((4, 5)), rng.randint(-12, 12), rng.randint(-12, 12)
        found = coop_overlay_any.project("melonds", gen, dx, dy)
        out.append([gen, dx, dy, found and [bits(found[0] * 256), bits(found[1] * 192)]])
    return out


def noise(seed, count):
    out, state = [], seed
    for _ in range(count):
        state = (state * 1103515245 + 12345) & 0x7FFFFFFF
        out.append(state >> 8)
    return out


def scene(seed):
    values = noise(seed, 256 * 192)
    slope, base = -2000 - seed % 3000, 9_000_000 + seed % 1_000_000
    left, top = 40 + seed % 90, 20 + seed % 60
    rows = numpy.array(values, dtype=numpy.int64).reshape(192, 256) % 400
    rows += base + slope * numpy.arange(192)[:, None]
    rows[top:top + 70, left:left + 60] = base + slope * (top + 70)
    return rows


class Fixed(melon_depth.MelonDepth):
    def __init__(self, rows):
        super().__init__()
        padded = numpy.zeros((193, 258), dtype=numpy.uint32)
        padded[:192, :256] = rows
        self.words = padded.reshape(-1)
        melon_depth._words = lambda *args: self.words

    def _ready(self, reader, grab):
        return 0


def masks(rng, frames):
    out = []
    for run in range(2 * SCALE):
        seed = 1000 + run
        rows = scene(seed)
        depth = Fixed(rows)
        ground = depth.ground(None, None)
        steps = []
        for step in range(12):
            variant, facing, frame = rng.randrange(6), rng.randrange(4), rng.randrange(3)
            image = frames[variant][walk.FACINGS[facing]][frame]
            size = rng.choice((1.0, 0.8 + rng.random() * 0.6))
            x, y = rng.random() * 280 - 30, rng.random() * 220 - 30
            foot = x + 16 * size, y + 28 * size
            hidden = numpy.asarray(depth.mask(image, x, y, size, *foot, ground, None))[..., 3] == 0
            feet = depth._feet(rows, *foot, ground[0], ground[1])
            steady = numpy.asarray(depth.mask(image, x, y, size, *foot, ground, ("peer", facing, False)))
            steps.append([variant, facing, frame, *map(bits, (x, y, size, *foot, feet)),
                          sha(numpy.packbits(hidden).tobytes()), sha(numpy.packbits(steady[..., 3] == 0).tobytes())])
        out.append({"seed": seed, "slope": bits(ground[0]), "intercept": bits(ground[1]), "steps": steps})
    return out


def screens(rng, frames):
    out = []
    for run in range(3 * SCALE):
        seed = 500 + run
        gains = [rng.choice((1.0, 0.9, 0.7, 0.55, 0.5)) for _ in range(3)]
        x, y = rng.random() * 230 - 5, rng.random() * 170 - 5
        variant, facing = rng.choice((0, 3)), rng.randrange(4)
        shift = rng.randint(-3, 3), rng.randint(-3, 3)
        screen = numpy.array(noise(seed, 256 * 192 * 3)).reshape(192, 256, 3) % 256
        look = numpy.asarray(frames[variant][walk.FACINGS[facing]][0]).astype(float)
        left, top = int(round(x)) + shift[0], int(round(y)) + shift[1]
        for v in range(32):
            for u in range(32):
                if look[v, u, 3] == 255 and 0 <= left + u < 256 and 0 <= top + v < 192:
                    screen[top + v, left + u] = (look[v, u, :3] * gains).astype(int)
        tint = walk.Tint(frames)
        tint.measure(1.0, screen.astype(numpy.int32), (x, y))
        probe = Image.frombytes("RGBA", (256, 1), b"".join(bytes((i, 255 - i, i ^ 85, i)) for i in range(256)))
        out.append([seed, gains, bits(x), bits(y), variant, facing, *shift, sha(screen.astype(numpy.uint8).tobytes()),
                    tint.error, None if tint.gain is None else [float(value) for value in tint.gain],
                    sha(tint.apply(probe).tobytes())])
    return out


def crops(rng, frames):
    out = []
    for _ in range(20 * SCALE):
        variant, facing, frame = rng.randrange(6), rng.randrange(4), rng.randrange(3)
        image = frames[variant][walk.FACINGS[facing]][frame]
        size = rng.choice((1.0, 0.6 + rng.random() * 1.5))
        sx, sy = rng.random() * 320 - 48, rng.random() * 250 - 48
        x0, y0 = max(0.0, sx), max(0.0, sy)
        x1, y1 = min(256.0, sx + 32 * size), min(192.0, sy + 32 * size)
        if x1 - x0 < 4 or y1 - y0 < 4:
            out.append([variant, facing, frame, bits(sx), bits(sy), bits(size), None])
            continue
        box = tuple(round(v) for v in ((x0 - sx) / size, (y0 - sy) / size, (x1 - sx) / size, (y1 - sy) / size))
        shape = max(1, round(x1 - x0)), max(1, round(y1 - y0))
        pixels = walk.numpy.asarray(image.crop(box).resize(shape, Image.NEAREST)).astype(int)
        screen = numpy.full((192, 256, 3), 77)
        left, top = round(x0), round(y0)
        part = screen[top:top + shape[1], left:left + shape[0]]
        pixels = pixels[:part.shape[0], :part.shape[1]]
        alpha = pixels[..., 3:]
        part[:] = (pixels[..., :3] * alpha + part * (255 - alpha) + 127) // 255
        out.append([variant, facing, frame, bits(sx), bits(sy), bits(size), [left, top, *shape],
                    sha(screen.astype(numpy.uint8).tobytes())])
    return out


def touches(rng):
    out = []
    for _ in range(150 * SCALE):
        local = rng.randint(0, 9), rng.randint(0, 9)
        partners = [{"peer": str(i), "here": rng.random() < 0.8, "battle": rng.random() < 0.2,
                     "x": rng.randint(0, 9), "y": rng.randint(0, 9)} for i in range(rng.randrange(5))]
        face = rng.choice((None, (0, 1), (0, -1), (-1, 0), (1, 0)))
        reach, close = rng.choice(((1.6, 1.05), (3.0, 0.0), (5.5, 1.05)))
        found = coop_talk.facing_partner(local, face, partners, reach, close)
        taken = sorted(coop_collision.blocked(local, partners))
        out.append([local, [[p["here"], p["battle"], p["x"], p["y"]] for p in partners], face, reach, close, found, taken])
    return out


def look_method():
    with open(os.path.join(ROOT, "app", "app.py"), encoding="utf-8") as file:
        tree = ast.parse(file.read())
    found = next(node for node in ast.walk(tree) if isinstance(node, ast.FunctionDef) and node.name == "_ds_look")
    space = {}
    exec(compile(ast.Module([found], []), "app.py", "exec"), space)
    return space["_ds_look"]


class Someone:
    gender = None

    def player_gender(self, _):
        return self.gender


def looks(rng):
    look, out = look_method(), []
    for _ in range(30 * SCALE):
        me = type("Me", (), {})()
        me.nds = Someone()
        now, zone, x, y, pace, run = 100.0 + rng.random(), 5, 40, 40, 0.25, []
        for _ in range(60):
            now += rng.choice((1 / 60, 0.05, 0.1, pace, pace, 0.45, 0.7))
            if rng.random() < 0.1:
                pace = rng.choice((0.25, 0.125, 0.07))
            kind = rng.random()
            if kind < 0.75:
                step = rng.choice((1, 1, 1, 2)) * rng.choice((-1, 1))
                x, y = (x + step, y) if rng.random() < 0.7 else (x, y + step)
            elif kind < 0.8:
                x, y = x + rng.randint(-9, 9), y + rng.randint(-9, 9)
            elif kind < 0.84:
                zone = rng.randint(5, 7)
            me.nds.gender = rng.choice((None, 0, 1))
            found = look(me, {"zone": zone, "x": x, "y": y}, 0, now)
            run.append([bits(now), zone, x, y, me.nds.gender, *found])
        out.append(run)
    return out


def codes():
    keys = [None, 0, 3, 317, 418, 65535]
    return [[game, zone, coop_any.map_code(game, ("matrix", 0) if zone is None else ("zone", zone))]
            for game in KEYS.values() for zone in keys]


def main():
    rng, out = random.Random(SEED), {"sheets": {}, "zones": {}}
    known = None
    with tempfile.TemporaryDirectory() as folder:
        for name in KEYS:
            if not os.path.isfile(os.path.join(ROMS, name + ".nds")):
                print("absent", name)
                continue
            out["sheets"][name], frames, _ = sheets(name, folder)
            out["zones"][name] = zones(name, rng)
            known = known or frames
    out["masks"], out["screens"], out["crops"] = masks(rng, known), screens(rng, known), crops(rng, known)
    out["composites"], out["touches"] = composites(), touches(rng)
    out["walkers"], out["cameras"], out["trackers"] = walkers(rng), cameras(rng), trackers(rng)
    out["places"], out["projects"] = places(rng), projects(rng)
    out["looks"], out["codes"] = looks(rng), codes()
    with open(sys.argv[1], "w", encoding="utf-8", newline="\n") as file:
        json.dump(out, file, separators=(",", ":"))


if __name__ == "__main__":
    main()

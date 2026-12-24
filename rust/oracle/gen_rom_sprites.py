import hashlib
import json
import os
import random
import shutil
import sys

import numpy as np
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SPRITES = os.path.join(ROOT, "data", "sprites")
GOLDEN = os.path.join(ROOT, "rust", "crates", "pklab-rom", "tests", "golden", "quantize.json")


def reduced(pixels, side, most):
    raw = np.array(pixels, np.uint8).reshape(side, side, 3)
    image = Image.fromarray(raw).quantize(most, method=Image.MEDIANCUT, dither=Image.NONE)
    index = np.array(image)
    return {"palette": image.getpalette()[:3 * (int(index.max()) + 1)], "index": hashlib.sha256(index.tobytes()).hexdigest()}


def drawn(rng, side, kind):
    if kind == 0:
        return [[rng.randrange(256) for _ in range(3)] for _ in range(side * side)]
    if kind == 1:
        base = [[rng.randrange(256) for _ in range(3)] for _ in range(rng.randint(2, 40))]
        return [rng.choice(base) for _ in range(side * side)]
    if kind == 2:
        return [[x * 255 // side, y * 255 // side, (x + y) * 127 // side] for y in range(side) for x in range(side)]
    return [[rng.randrange(4) * 60, 128, rng.randrange(3)] for _ in range(side * side)]


def main():
    rng, cases = random.Random(666), []
    for n in range(48):
        side, most = rng.choice([4, 9, 16, 24]), rng.choice([2, 3, 15, 15, 16, 40, 256])
        pixels = drawn(rng, side, n % 4)
        cases.append({"side": side, "most": most, "pixels": bytes(v for p in pixels for v in p).hex(), **reduced(pixels, side, most)})
    sprites = []
    for name in sorted(os.listdir(SPRITES)):
        if not name.endswith(".png"):
            continue
        image = Image.open(os.path.join(SPRITES, name)).convert("RGBA")
        if image.size != (96, 96):
            image = image.resize((96, 96), Image.NEAREST)
        raw = np.array(image)
        if len({tuple(c) for c in raw[raw[:, :, 3] >= 128][:, :3]}) > 15 or name in ("1.png", "495.png", "649.png"):
            sprites.append({"name": name, **reduced(raw[:, :, :3].reshape(-1, 3), 96, 15)})
    with open(GOLDEN, "w", encoding="utf-8", newline="\n") as f:
        json.dump({"cases": cases, "sprites": sprites}, f, separators=(",", ":"))
        f.write("\n")
    print(len(cases), [s["name"] for s in sprites], os.path.getsize(GOLDEN))


def rom(folder):
    sys.path.insert(0, os.path.join(ROOT, "app"))
    import i18n
    import randomizer
    i18n.LANG = "fr"
    os.makedirs(os.path.join(folder, "data", "sprites"), exist_ok=True)
    chosen = [495, 498, 501]
    for species, image in zip(chosen, (666, 680, 666)):
        shutil.copyfile(os.path.join(SPRITES, f"{image}.png"), os.path.join(folder, "data", "sprites", f"{species}.png"))
    for name in ("bw", "b2"):
        src = os.path.join(ROOT, "_3dstest", "exe2m", "ds_walk", name + ".nds")
        with open(os.path.join(ROOT, "data", "fiche", f"vg_{11 if name == 'bw' else 14}.json"), encoding="utf-8") as f:
            fiche = json.load(f)
        options = {"seed": 7, "starters": "custom", "starterList": chosen}
        out = os.path.join(folder, name + "_python.nds")
        randomizer.randomize(src, options, out, fiche, os.path.join(folder, "data", "sprites"))
        with open(out, "rb") as f:
            print(name, hashlib.sha256(f.read()).hexdigest())


if __name__ == "__main__":
    main() if len(sys.argv) < 2 else rom(sys.argv[1])
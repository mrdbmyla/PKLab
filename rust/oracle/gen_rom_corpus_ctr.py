import builtins
import hashlib
import io
import json
import multiprocessing
import os
import sys
import time
from collections import namedtuple

import gen_rom_corpus as base_corpus

ROOT, OUT = base_corpus.ROOT, base_corpus.OUT
CTR = os.path.join(ROOT, "_3dstest", "exe2m", "ctr23", "roms")
ROMS = {"Y": 15, "RO": 16, "S": 17, "US": 18}
PAGE = 0x1000
FAKE = "Z:\\sortie"


class Overlay:
    def __init__(self, path):
        self.f = builtins.open(path, "rb")
        self.pages = {}

    def page(self, i):
        self.f.seek(i * PAGE)
        return self.f.read(PAGE)

    def digest(self):
        h = hashlib.sha256()
        for i in sorted(self.pages):
            if bytes(self.pages[i]) != self.page(i):
                h.update(i.to_bytes(8, "little") + self.pages[i])
        return h.hexdigest()


class View:
    def __init__(self, over):
        self.over, self.at = over, 0

    def __enter__(self):
        return self

    def __exit__(self, *_):
        pass

    def close(self):
        pass

    def seek(self, at):
        self.at = at

    def read(self, size):
        out = bytearray()
        while len(out) < size:
            i, k = divmod(self.at, PAGE)
            page = self.over.pages.get(i)
            part = bytes(page if page is not None else self.over.page(i))[k:k + size - len(out)]
            if not part:
                break
            out += part
            self.at += len(part)
        return bytes(out)

    def write(self, data):
        data = memoryview(bytes(data))
        while data:
            i, k = divmod(self.at, PAGE)
            if i not in self.over.pages:
                self.over.pages[i] = bytearray(self.over.page(i))
            n = min(len(data), PAGE - k)
            self.over.pages[i][k:k + n] = data[:n]
            self.at += n
            data = data[n:]


def run(job):
    rom, name, seed, lang, options = job
    import ctr_rom
    import i18n
    import osdep
    import randomizer_ctr
    import randomizer_gen6
    import randomizer_gen7
    import shutil
    src = os.path.join(CTR, rom + ".3ds")
    i18n.LANG = lang
    sinks, over = {}, Overlay(src)

    def fake(file, mode="r", *args, **kwargs):
        if isinstance(file, str) and file.startswith(FAKE):
            if file == FAKE + ".3ds":
                return View(over)
            sink = base_corpus.Sink(sinks, os.path.splitext(file)[1])
            return sink if "b" in mode else io.TextIOWrapper(sink, encoding="utf-8", newline="")
        return builtins.open(file, mode, *args, **kwargs)
    for module in (ctr_rom, randomizer_ctr, randomizer_gen6, randomizer_gen7):
        module.open = fake
    osdep.copy_file = lambda a, b: None
    shutil.disk_usage = lambda path: namedtuple("Usage", "free")(1 << 50)
    makedirs = os.makedirs
    os.makedirs = lambda path, **kw: None if path.startswith(FAKE) else makedirs(path, **kw)
    vg = ROMS[rom]
    fiche = None
    if name != "sans_fiche":
        with open(os.path.join(ROOT, "data", "fiche", f"vg_{vg}.json"), encoding="utf-8") as f:
            fiche = json.load(f)
    module = randomizer_gen6 if vg < 17 else randomizer_gen7
    out = {"rom": rom, "case": name, "seed": seed, "lang": lang, "options": options, "vg": vg if fiche else None}
    start = time.perf_counter()
    try:
        _, _, summary = module.randomize(src, dict(options, seed=seed), FAKE + ".3ds", fiche, "Z:\\azahar")
        out["summary"] = summary
        sinks["rom"] = over.digest()
    except Exception as error:
        out["error"] = f"{type(error).__name__}: {error}"
    out["seconds"] = round(time.perf_counter() - start, 3)
    out["sha256"] = {k.lstrip("."): v for k, v in sorted(sinks.items())}
    return out


def main(roms, workers):
    import randomizer
    for rom in roms:
        target = os.path.join(OUT, f"corpus_{rom}.jsonl")
        done = set()
        if os.path.isfile(target):
            with open(target, encoding="utf-8") as f:
                done = {(r["case"], r["seed"]) for r in map(json.loads, f)}
        jobs = [(rom, *c) for c in base_corpus.cases(randomizer.DEFAULTS) if (c[0], c[1]) not in done]
        with multiprocessing.Pool(workers, maxtasksperchild=1) as pool, open(target, "a", encoding="utf-8", newline="\n") as f:
            for r in pool.imap_unordered(run, jobs):
                f.write(json.dumps(r, ensure_ascii=False) + "\n")
                f.flush()
        print(rom, "termine", len(jobs), flush=True)


if __name__ == "__main__":
    main(sys.argv[2:] or list(ROMS), int(sys.argv[1]) if len(sys.argv) > 1 else 5)

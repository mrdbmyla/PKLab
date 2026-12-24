import hashlib
import importlib
import json
import os
import random
import struct
import sys
import unittest

import numpy

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path[:0] = [os.path.join(ROOT, "app"), os.path.join(ROOT, "tests")]
GOLDEN = os.path.join(ROOT, "rust", "crates", "pklab-rom", "tests", "golden")
SUITES = ("test_level_cap_ds", "test_level_cap_gb", "test_level_cap_ctr", "test_nature_ds", "test_nature_gb",
          "test_nature_ctr", "test_gen4_doubles", "test_nds_rebuild_limit", "test_bw2_coop_level_cap")
FAMILIES = ("XY", "ORAS", "SM", "USUM")
BYTES = (bytes, bytearray)
SPEC = {
    "level_cap_ds": {"patch": "rom key caps log", "original_overlay": "rom key", "_find_meta": None},
    "level_cap_gb": {"patch": "rom key caps log"},
    "level_cap_ctr": {"patch": "rom family caps log", "branch": "int int op", "branch_target": "int int"},
    "nature_ds": {"patch": "rom key log", "write": "rom int key opt opt", "original_arm9": "rom int filler",
                  "_store": "rom blob int edits"},
    "nature_gb": {"patch": "rom key log", "mark": "opt opt"},
    "nature_ctr": {"patch": "rom family log", "write6": "rom int opt opt", "write7": "rom int opt opt", "read6": "rom int"},
    "nds_rebuild": {"replace_file": "rom key blob", "overlay_write_compressed": "rom int blob", "arm9_read": "rom",
                    "arm9_write": "rom blob int", "overlay_read": "rom int", "blz_compress": "blob int", "blz_decompress": "blob",
                    "_content_end": "rom"},
    "randomizer_gen4": {"_doubles_edits": "blob int"},
    "bw2_coop_rom": {"_layout_digest": "rom int int"},
}


def sha(data):
    return hashlib.sha256(bytes(data)).hexdigest()


class Blobs:
    def __init__(self):
        self.rows, self.known, self.arrays = [], {}, []

    def add(self, data):
        data = bytes(data)
        key = sha(data)
        if key in self.known:
            return self.known[key]
        now = numpy.frombuffer(data, dtype=numpy.uint8)
        best, spots = None, None
        for i in range(len(self.arrays) - 1, max(-1, len(self.arrays) - 60), -1):
            if len(self.arrays[i]) == len(now):
                found = numpy.flatnonzero(self.arrays[i] != now)
                if spots is None or len(found) < len(spots):
                    best, spots = i, found
        if spots is None:
            spots = numpy.flatnonzero(now)
        self.known[key] = len(self.rows)
        self.arrays.append(now)
        self.rows.append({"len": len(data), "sha": key, "base": best, "parts": self.parts(data, spots.tolist())})
        return self.known[key]

    @staticmethod
    def parts(data, spots):
        zones = []
        for at in spots:
            if zones and at - zones[-1][1] < 8:
                zones[-1][1] = at + 1
            else:
                zones.append([at, at + 1])
        out = []
        for start, end in zones:
            at = kept = start
            while at < end:
                stop = at
                while stop < end and data[stop] == data[at]:
                    stop += 1
                if stop - at >= 16:
                    if kept < at:
                        out.append([kept, 1, data[kept:at].hex()])
                    out.append([at, stop - at, data[at:at + 1].hex()])
                    kept = stop
                at = stop
            if kept < end:
                out.append([kept, 1, data[kept:end].hex()])
        return out


class Recorder:
    def __init__(self):
        self.blobs, self.calls, self.seen, self.skipped, self.depth = Blobs(), [], set(), {}, 0

    def argument(self, kind, value):
        if kind in ("rom", "blob"):
            return self.blobs.add(value) if isinstance(value, BYTES) else NotImplemented
        if kind == "log":
            return None
        if kind == "key":
            return value if isinstance(value, str) else NotImplemented
        if kind == "filler":
            found = importlib.import_module("nature_ds").COOP_FILLER.get(bytes(value))
            return None if found is None else self.blobs.add(found)
        if kind == "op":
            return importlib.import_module("level_cap_ctr").COND[value]
        if kind == "family":
            return value if value in FAMILIES else NotImplemented
        if kind == "edits":
            return [[at, bytes(data).hex()] for at, data in value]
        if kind == "caps":
            small = isinstance(value, (list, tuple, bytes)) and all(type(c) is int and 0 <= c < 256 for c in value)
            return list(value) if small else NotImplemented
        if kind == "opt" and value is None:
            return None
        limit = 256 if kind == "opt" else 1 << 40
        return value if type(value) is int and 0 <= value < limit else NotImplemented

    def result(self, value):
        if isinstance(value, BYTES):
            return sha(value)
        if isinstance(value, dict):
            return {k: self.result(v) for k, v in value.items()}
        if isinstance(value, (list, tuple)):
            return [self.result(v) for v in value]
        return value

    def wrap(self, module, name, kinds):
        real = getattr(module, name)
        kinds = kinds.split()
        label = f"{module.__name__}.{name}"

        def call(*args, **more):
            if self.depth:
                return real(*args, **more)
            args += tuple(more.values()) or (("b",) if name == "branch" and len(args) == 2 else ())
            shown = [self.argument(k, v) for k, v in zip(kinds, args)]
            log = next((v for k, v in zip(kinds, args) if k == "log"), None)
            old = len(log) if log is not None else 0
            row = {"call": label, "args": shown}
            self.depth += 1
            try:
                value = real(*args)
                row["ok"] = self.result(value)
                return value
            except Exception as error:
                row["error"] = str(error) if type(error).__name__ in ("ValueError", "CapError") else ""
                raise
            finally:
                self.depth -= 1
                if log is not None:
                    row["log"] = log[old:]
                if kinds[0] == "rom" and isinstance(args[0], bytearray):
                    row["after"] = sha(args[0])
                self.keep(row, any(x is NotImplemented for x in shown))
        setattr(module, name, call)

    def keep(self, row, foreign):
        if foreign:
            self.skipped[row["call"]] = self.skipped.get(row["call"], 0) + 1
            return
        key = json.dumps(row, sort_keys=True)
        if key not in self.seen:
            self.seen.add(key)
            self.calls.append(row)


def record():
    rec = Recorder()
    for name, functions in SPEC.items():
        module = importlib.import_module(name)
        for function, kinds in functions.items():
            if kinds:
                rec.wrap(module, function, kinds)
    suite = unittest.defaultTestLoader.loadTestsFromNames(SUITES)
    result = unittest.TextTestRunner(verbosity=0).run(suite)
    if not result.wasSuccessful():
        raise SystemExit("suite Python en échec")
    used = {}
    for row in rec.calls:
        used[row["call"]] = used.get(row["call"], 0) + 1
    print("appels", used, "ignorés", rec.skipped, "entrées", len(rec.blobs.rows))
    return {"blobs": rec.blobs.rows, "skipped": rec.skipped, "calls": rec.calls}


def brains():
    import hardcore as H
    import test_hardcore as T
    sets = [None, [], [[[57, 89, 14, 85], [53], [234], 13, 66, ""]], [[[57, 237, 226, 999], [89, 53], [], 3, 94, ""]],
            [[[57, 89, 85, 53], [], [273], 3, 62, ""]], [[[57, 89, 85, 14], [], [287, 234], 3, 66, ""]]]
    sets += [[[[], [57, 89, 85, 53, 14, 200], [234], -1, 66, role]]
             for role in ("Staller", "Bulky Support", "Wallbreaker", "Fast Attacker", "Setup Sweeper", "Tank")]
    rows = []
    for gen in range(2, 8):
        for types in ((9, 2), (10, 10), (16, 16), (13, 8)):
            for number, chosen in enumerate(sets):
                for seed in range(4):
                    b = T.brain(types=types, gen=gen, seed=seed * 7 + number, vanilla=seed != 3)
                    if chosen is not None:
                        b.sets = {"6": chosen}
                    used, out = set(), []
                    for species in (6, 6, 12, 9):
                        built = b.build(species, 0, used)
                        out.append([built["moves"], built["item"], built["nature"], built["ability"]])
                    rows.append({"gen": gen, "types": types, "sets": chosen, "seed": seed * 7 + number, "vanilla": seed != 3, "out": out})
    pure = {
        "trainer_iv": [H.trainer_iv(lv) for lv in range(256)],
        "iv_byte": [H.iv_byte(v) for v in range(32)],
        "iv_byte6": [[H.iv_byte6(old, v) for v in range(32)] for old in range(256)],
        "class_dvs": sha(b"".join(H.class_dvs(bytes([a, b]), lv) for a in range(256) for b in range(256) for lv in (1, 9, 25, 40, 60, 100))),
        "team_size": {cat: [[H.team_size(cat, n, lv) for lv in range(101)] for n in range(1, 7)] for cat in H.CATS},
        "effect": [[[H.effect(gen, a, d) for d in range(18)] for a in range(18)] for gen in range(2, 8)],
    }
    return {"brains": rows, "pure": pure}


def images():
    import ctr_rom as C
    rng = random.Random(5)
    rows = []

    def keep(kind, data, value):
        rows.append({"kind": kind, "data": bytes(data).hex(), "ok": value})

    def plain(image):
        w, h, lines = image
        stride = 4 * w + 1
        return [w, h, sha(b"".join(lines[y * stride + 1:(y + 1) * stride] for y in range(h)))]

    sizes = {0: 1, 1: 1, 2: 1, 3: 2, 5: 2, 6: 3, 7: 2, 8: 2, 9: 4, 10: .5, 11: 1}
    for fmt, size in sizes.items():
        for w, h, pw, ph in ((8, 8, 8, 8), (5, 13, 8, 16), (24, 9, 32, 16)):
            raw = rng.randbytes(int(pw * ph * size))
            data = raw + b"CLIM" + bytes(16) + b"imag" + struct.pack("<IHHI", 16, w, h, fmt)
            keep("bclim", data, plain(C.bclim(data)))
            for swizzle in (0, 4, 8):
                a, b = (h, w) if swizzle == 8 else (w, h)
                data = raw + b"FLIM" + bytes(16) + b"imag" + struct.pack("<IHHHBB", 16, a, b, 128, fmt, swizzle)
                image = C.bflim(data)
                if len(image[2]) == image[1] * (4 * image[0] + 1):
                    keep("bflim", data, plain(image))
    names = ["", ".", "anim", "a.bclim", "é.bin", "blyt", "vide", "z.bclyt"]
    text, spots = b"", []
    for name in names:
        spots.append(len(text))
        text += name.encode("utf-16-le") + bytes(2)
    count = len(names)
    start = 0x1C + 12 * count + len(text)
    folders = {0: count, 1: count, 2: 5, 5: count}
    table, body = b"", b""
    for i in range(count):
        if i in folders:
            table += struct.pack("<3I", 1 << 24 | spots[i], 0, folders[i])
        else:
            item = rng.randbytes(7 * i % 20 if i != 6 else 0)
            table += struct.pack("<3I", spots[i], start + len(body), len(item))
            body += item
    data = b"xx" + b"darc" + struct.pack("<HHIII", 0xFEFF, 0x1C, 0, 0, 0x1C) + bytes(8) + table + text + body
    files = lambda pack: [[k, sha(v)] for k, v in pack.items()]
    keep("darc", data, files(C.darc(data)))
    names = ["timg/un.bflim", "blyt/deux.bflyt", "trois"]
    text, spots, nodes, body = b"", [], b"", b""
    for name in names:
        spots.append(len(text) // 4)
        text += name.encode() + bytes(4 - len(name) % 4)
    for i, name in enumerate(names):
        item = rng.randbytes(9 + i)
        nodes += struct.pack("<4I", i, 0x01000000 | spots[i], len(body), len(body) + len(item))
        body += item
    head = 0x14 + 0xC + len(nodes) + 8 + len(text)
    data = (b"abc" + b"SARC" + struct.pack("<HHIIHH", 0x14, 0xFEFF, 0, head, 0x100, 0) + b"SFAT" + struct.pack("<HHI", 0xC, 3, 0x65)
            + nodes + b"SFNT" + struct.pack("<HH", 8, 0) + text + body)
    keep("sarc", data, files(C.sarc(data)))

    def pane(magic, name):
        values = [round(rng.uniform(-200, 200), 2) for _ in range(4)]
        body = name.encode("latin1").ljust(16, b"\0") + bytes(8) + struct.pack("<2f", *values[:2]) + bytes(24) + struct.pack("<2f", *values[2:])
        return magic + struct.pack("<II", 12 + len(body), 0) + body

    end = lambda magic: magic + struct.pack("<I", 8)
    parts = [pane(b"pan1", "racine"), end(b"pas1"), pane(b"pic1", "image"), pane(b"txt1", "é"), end(b"pas1"), pane(b"wnd1", "fond"),
             end(b"pae1"), end(b"grp1"), pane(b"bnd1", "image"), end(b"pae1"), end(b"pae1"), pane(b"prt1", "part")]
    data = b"CLYT" + struct.pack("<HHIIHH", 0xFEFF, 0x14, 0, 0, len(parts) + 2, 0) + b"".join(parts)
    keep("layout", data, [[k, [struct.pack(">d", x).hex() for x in v]] for k, v in C.layout_panes(data).items()])
    for raw in (b"", b"a", bytes(5000), bytes(range(256)) * 20, rng.randbytes(300) * 3, bytes(rng.choice(b"abc") for _ in range(4000))):
        packed = C.lz11_pack(raw)
        assert not raw or C.lz11(packed) == raw
        keep("lz11", raw, sha(packed))
    return rows


def index():
    import shutil
    import tempfile
    import rom_finder as F
    from unittest import mock
    size = F.MIN_SIZE
    nds = [0, "POKEMON B2".encode().hex()]
    gba = [0xA0, b"POKEMON EMER".hex()]
    files = [["q1/deux.nds", size, *nds], ["q1/petit.nds", size - 1, *nds], ["q1/autre.txt", size, *nds], ["q1/inconnu.nds", size, 0, ""],
             ["q1/a/b/c/d/loin.gba", size, *gba], ["q1/a/b/c/d/e/trop.gba", size, *gba], ["q2/Émeraude.GBA", size, *gba],
             ["q2/modif.nds", size, *nds], ["q2/modif.pklab.json", 2, 0, ""], ["disque/jeux/x.nds", size, *nds],
             ["disque/Windows/cache.nds", size, *nds], ["disque/$Recycle/cache.nds", size, *nds], ["disque/y.nds", size, *nds]]
    root = os.path.realpath(tempfile.mkdtemp())
    try:
        for name, length, at, data in files:
            path = os.path.join(root, *name.split("/"))
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "wb") as f:
                f.truncate(length)
                f.seek(at)
                f.write(bytes.fromhex(data))
        short = lambda path: os.path.relpath(path, root).replace("\\", "/")
        cache = os.path.join(root, "cache.json")
        found = F.RomIndex(cache, [os.path.join(root, "q1"), os.path.join(root, "q2")])

        def state():
            return {"roms": {str(e): [[short(r["path"]), r["engine"], r["game"], r["modified"]] for r in found.roms(e)]
                             for e in (None, "nds", "gba")}, "dirs": [short(d) for d in found.dirs()]}
        quick = state()
        with mock.patch.object(F, "_drives", lambda: [os.path.join(root, "disque")]):
            found._full_scan()
        full = state()
        with open(cache, encoding="utf-8") as f:
            saved = json.load(f)
        os.remove(os.path.join(root, "q1", "deux.nds"))
        after = state()
    finally:
        shutil.rmtree(root)
    return {"files": files, "quick": quick, "full": full, "after": after, "exts": saved["exts"], "ctr": saved["ctr"],
            "saved": sorted([short(r["path"]), r["engine"], r["game"]] for r in saved["roms"])}


def save(name, value):
    os.makedirs(GOLDEN, exist_ok=True)
    path = os.path.join(GOLDEN, name)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(value, f, ensure_ascii=False, separators=(",", ":"))
        f.write("\n")
    print(name, os.path.getsize(path))


if __name__ == "__main__":
    random.seed(1)
    save("hardcore.json", brains())
    save("images.json", images())
    save("index.json", index())
    save("patches.json", record())
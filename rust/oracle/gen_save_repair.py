import json
import os
import random
import struct
import sys
import unittest

import save_ops as O
import save_samples
from gen_save_editor import GOLDEN, ROOT, WORK, corpus_files, generation
from save_ops import SE

import save_convert as V
import save_copies as C
import save_fixtures as F
import save_repair as R

REAL = {name: getattr(R, name) for name in ("diagnose_bytes", "repair_bytes", "_apply")}
REAL_ANALYSE, REAL_LIST = V.analyse, C.list_copies
BIG = 60000


class Store:
    def __init__(self):
        self.specs, self.raws, self.index = [], [], {}

    def add(self, raw, spec):
        self.index[raw] = len(self.specs)
        self.specs.append(spec)
        self.raws.append(raw)
        return len(self.specs) - 1

    def put(self, raw):
        raw = bytes(raw)
        if raw in self.index:
            return self.index[raw]
        for i, base in enumerate(self.raws):
            if "base" in self.specs[i] or len(base) < 1000 or not 0 <= abs(len(raw) - len(base)) <= 0x100000:
                continue
            spec = delta(base, raw, i)
            if spec:
                return self.add(raw, spec)
        spec = O.sparse(raw)
        return None if len(json.dumps(spec)) > BIG else self.add(raw, spec)


def delta(base, raw, i):
    for at in (0, 0xA4, 0x430, 500):
        body = raw[at:]
        n = min(len(base), len(body))
        if n < 0x6000 or (at and body[:4096] != base[:4096]):
            continue
        runs = []
        for s in range(0, n, 1024):
            a, b = base[s:min(s + 1024, n)], body[s:min(s + 1024, n)]
            if a != b:
                runs += [[s + k, b[k:k + 1].hex()] for k in range(len(b)) if a[k] != b[k]]
                if len(runs) > 400:
                    break
        if len(runs) > 400:
            continue
        rest = body[n:]
        tail = O.sparse(rest) if rest else None
        if tail and len(json.dumps(tail)) > 2000:
            continue
        return {"base": i, "head": raw[:at].hex(), "len": n, "patch": runs, "tail": tail}
    return None


def table_of(spec):
    if spec == "rom":
        return O.ROM["table"]
    if spec is None or isinstance(spec, dict):
        return {int(k): v for k, v in spec.items()} if spec else spec
    return SE.base_table(spec) if spec > 0 else O.odd_table(-spec)


def pockets_of(spec):
    if spec == "rom":
        return O.ROM["pockets"]
    if spec == "odd":
        return O.odd_pockets()
    if isinstance(spec, str):
        return SE.item_pockets_default(spec)
    return {int(k): v for k, v in spec.items()} if spec else spec


def table_spec(table):
    for gen in range(2, 8):
        if table is not None and table == SE.base_table(gen):
            return gen
    return table and {str(k): list(v) for k, v in table.items()}


def analysed(res):
    out = res.pop("out")
    return {**res, "out": None if out is None else [O.digest(out), len(out)]}


def repaired(pair):
    return [O.digest(pair[0]), O.brief(pair[1])]


def result(call):
    try:
        return {"ok": call()}
    except Exception as e:
        return O.failure(e)


def without_dates(listed):
    rows = [{k: v for k, v in sorted(row.items()) if k != "date"} for row in listed["copies"]]
    return {**listed, "copies": sorted(rows, key=lambda r: r["name"])}


def play(op, raw, key, table, pockets, ids=()):
    if op == "diagnose":
        return result(lambda: O.brief(R.diagnose_bytes(raw, key, table, pockets)))
    if op == "repair":
        return result(lambda: repaired(R.repair_bytes(raw, ids, key, table, pockets)))
    return result(lambda: O.brief(analysed(V.analyse(raw, key, table, pockets))))


class Recorder:
    def __init__(self, store):
        self.store, self.cases, self.busy, self.skipped = store, [], False, 0

    def wrap(self, op, real):
        def call(raw, *args, **kw):
            if self.busy:
                return real(raw, *args, **kw)
            self.busy = True
            try:
                names = ["ids"] if op == "repair" else []
                given = dict(zip(names + ["key", "table", "pockets"], args))
                given.update({"key" if k == "game_key" else k: v for k, v in kw.items()})
                if R._apply is REAL["_apply"]:
                    self.add(op, raw, given.get("key"), table_spec(given.get("table")), given.get("pockets"),
                             list(given.get("ids", ())))
                return real(raw, *args, **kw)
            finally:
                self.busy = False
        return call

    def add(self, op, raw, key=None, table=None, pockets=None, ids=()):
        at = self.store.put(raw)
        if at is None:
            self.skipped += 1
            return None
        if isinstance(pockets, dict):
            pockets = {str(k): v for k, v in pockets.items()}
        case = {"op": op, "raw": at, "key": key, "table": table, "pockets": pockets}
        if op == "repair":
            case["ids"] = list(ids)
        case["out"] = play(op, bytes(raw), key, table_of(table), pockets_of(pockets), ids)
        if case not in self.cases:
            self.cases.append(case)
        return case["out"]

    def listing(self, path, key=None, table=None, pockets=None):
        folder = os.path.dirname(os.path.abspath(path))
        files = {}
        for name in sorted(os.listdir(folder)):
            full = os.path.join(folder, name)
            if os.path.isfile(full):
                with open(full, "rb") as f:
                    files[name] = self.store.put(f.read())
        out = REAL_LIST(path, key, table, pockets)
        if None not in files.values():
            self.cases.append({"op": "copies", "save": os.path.basename(path), "files": files, "key": key,
                               "out": O.brief(without_dates(out))})
        return out


def record_python_tests(rec):
    import test_save_convert
    import test_save_copies
    import test_save_repair
    R.diagnose_bytes, R.repair_bytes = (rec.wrap(op, REAL[f"{op}_bytes"]) for op in ("diagnose", "repair"))
    V.analyse, C.list_copies = rec.wrap("analyse", REAL_ANALYSE), rec.listing
    loader, suite = unittest.defaultTestLoader, unittest.TestSuite()
    suite.addTests(loader.loadTestsFromModule(test_save_repair))
    for case in (test_save_convert.AnalyseTests, test_save_copies.ListTests, test_save_copies.RubyOrEmeraldCopyTests,
                 test_save_copies.ClockTests):
        suite.addTests(loader.loadTestsFromTestCase(case))
    done = unittest.TextTestRunner(verbosity=0).run(suite)
    R.diagnose_bytes, R.repair_bytes, V.analyse, C.list_copies = (REAL["diagnose_bytes"], REAL["repair_bytes"],
                                                                  REAL_ANALYSE, REAL_LIST)
    assert done.wasSuccessful()
    print(done.testsRun, "tests Python enregistres,", len(rec.cases), "appels,", rec.skipped, "ecartes")


KEYS = {2: ("CRYSTAL", "GOLD"), 3: ("POKEMON FIREBPRF01", "POKEMON RUBYAXVF01", "POKEMON EMERBPEF01"),
        4: ("POKEMON D", "POKEMON PL", "POKEMON HG"), 5: ("POKEMON B", "POKEMON W2"), 6: ("POKEMON X", "POKEMON OR"),
        7: ("POKEMON S", "POKEMON UM")}


def damaged_mon(rng, gen, raw):
    if gen == 3:
        head, blk, tail = SE.pk3_unpack(raw)
        moves, info = blk["A"], blk["G"]
    else:
        head, blk, tail = SE.pk45_unpack(raw)
        moves, info = blk["B"], blk["A"]
    tail = bytearray(tail)
    kind = rng.randrange(10)
    if kind == 0:
        struct.pack_into("<H", info, 0, rng.choice([0, 412, 500, 700, 2000]))
    elif kind == 1:
        struct.pack_into("<H", info, 2, rng.choice([900, 380, 639, 60000]))
    elif kind == 2:
        struct.pack_into("<H", moves, 2 * rng.randrange(4), rng.choice([355, 468, 560, 9999]))
    elif kind == 3:
        moves[8 + rng.randrange(4)] = 200
    elif kind == 4:
        struct.pack_into("<I", info, 4 if gen == 3 else 8, 9999999)
    elif kind == 5 and len(tail) > 4:
        tail[4] = rng.randrange(256)
    elif kind == 6:
        moves[0:8] = bytes(8)
    elif kind == 7:
        moves[2:4] = moves[0:2]
    elif kind == 8:
        at = 0 if gen == 3 else 16
        blk["E" if gen == 3 else "A"][at:at + 6] = b"\xFF" * 6
    raw = bytearray(SE.pk3_pack(head, blk, bytes(tail)) if gen == 3 else SE.pk45_pack(head, blk, bytes(tail)))
    if kind == 9 or rng.random() < 0.15:
        raw[(0x13 if gen == 3 else 4) if rng.random() < 0.3 else rng.randrange(0x20, 80 if gen == 3 else 136)] ^= 1 << rng.randrange(3)
    return bytes(raw)


def damage(rng, raw, gen):
    raw = bytearray(raw)
    if gen in (3, 4, 5) and rng.random() < 0.75:
        try:
            sv = SE.open_save_bytes(bytes(raw))
            boxes = sv.pc()[0]
            filled = [("party", i) for i in range(len(sv.party()))]
            filled += [("box", b, i) for b, box in enumerate(boxes) for i, m in enumerate(box) if m]
            for w in rng.sample(filled, min(len(filled), rng.randrange(1, 5))):
                SE.write_mon(sv, w, damaged_mon(rng, gen, SE.read_mon(sv, w)))
            if rng.random() < 0.1:
                buf, off = SE._party_count_at(sv)
                struct.pack_into("<I", buf, off, rng.choice([0, 7, 9, 99999]))
                SE.write_mon(sv, ("party", 0), SE.read_mon(sv, ("party", 0)))
            sv.read_only = None
            raw = bytearray(SE.save_bytes(sv, bytes(raw)))
        except ValueError:
            pass
    k = rng.random()
    spots = {2: [0x2009, 0x1209, 0x0C6B, 0x2865, 0x4000, 0x4450, 0x6000, 0x2D10],
             3: [s * 0xE000 + i * 0x1000 + o for s in (0, 1) for i in range(14) for o in (0x100, 0xFF4, 0xFF6, 0xFF8, 0xFFC)],
             4: [c + o for c in (0, 0x40000) for o in (0x80, 0xC0EC, 0xC0FE, 0xCF18, 0xCF2A, 0xF618, 0xF626, 0x10000, 0x1E2DE,
                                                       0x1F10E, 0x21A0E)],
             5: [d + o for d in (0, 0x24000, 0x26000) for o in (0x500, 0x13F2, 0x18E08, 0x19336, 0x23F02, 0x23F9A, 0x25F04,
                                                                0x25FA2)]}.get(gen, [0x10, 0x200, 0x65410, len(raw) - 0x1E6])
    for _ in range(0 if k < 0.45 else 1 if k < 0.8 else 4):
        at = min(len(raw) - 1, rng.choice(spots) + rng.randrange(3))
        raw[at] ^= 1 << rng.randrange(8)
    return bytes(raw)


def explore(rec, rng, raw, gen, add):
    raw = damage(rng, raw, gen) if rng.random() < 0.9 else raw
    family = R.diagnose_bytes(raw)["family"]
    key = rng.choice((None, None) + KEYS.get(gen, ()) + ("POKEMON B2",) if rng.random() < 0.5 else (None,))
    table = rng.choice([None, gen, gen, -gen]) if gen else None
    items = {"RSE": "E"}.get(family, family)
    pockets = rng.choice([None, "odd", items, items])
    if O.ROM:
        key, table, pockets = O.ROM["key"], "rom", "rom"
    if add("diagnose", raw, key, table, pockets) is None:
        return
    rep = R.diagnose_bytes(raw, key, table_of(table), pockets_of(pockets))
    ids = [f["id"] for f in rep["fixes"]]
    groups = [[i for i in ids if R.is_individual(i)], [i for i in ids if not R.is_individual(i)]]
    for group in groups:
        for _ in range(min(3, len(group))):
            add("repair", raw, key, table, pockets, rng.sample(group, rng.randrange(1, len(group) + 1)))
    if ids and rng.random() < 0.1:
        add("repair", raw, key, table, pockets, ids + ["mon:box.0.0:x"])
    if rng.random() < 0.35:
        k = rng.random()
        if k < 0.4:
            raw = raw[:rng.randrange(len(raw) // 5, len(raw))]
        elif k < 0.7:
            raw += rng.choice([b"\0", b"\xFF"]) * rng.choice([1, 16, 44, 48, 99, 5000])
        elif k < 0.8:
            raw += bytes(range(1, 60))
        add("analyse", raw, key, table, pockets)


def main():
    store = Store()
    rng = random.Random("PKLab repair")
    samples = {k: raw for k, (raw, _) in save_samples.samples().items()}
    for name, raw in samples.items():
        store.add(raw, {"sample": name})
    rec = Recorder(store)
    record_python_tests(rec)
    for name, raw in samples.items():
        gen = int(name[1]) if name[0] == "g" else 0
        for _ in range(28 if gen in (3, 4, 5) else 14):
            explore(rec, rng, raw, gen, rec.add)
    named = {"gen5_BW": F.make_gen5("BW"), "gen5_B2W2": F.make_gen5("B2W2"), "gen4_PT": F.make_gen4("PT"),
             "gen5_BW_party": F.make_gen5("BW", party=[F.make_pk45(5)]),
             "gen5_B2W2_party": F.make_gen5("B2W2", party=[F.make_pk45(5)]), "gen3": F.make_gen3(),
             "gen2_GS": F.make_gen2("GS"), "gen2_C": F.make_gen2("C")}
    for major, general, storage in (("PT", ((1, 3), (1, 2)), ((1, 1), None)), ("DP", ((1, 2), (1, 3)), ((1, 1), None)),
                                    ("PT", ((2, 0), (1, 9)), ((2, 1), None)), ("PT", ((2, 2), (3, 3)), ((2, 2), None)),
                                    ("HGSS", ((5,), (4,)), (None, (4,))), ("HGSS", ((5,), None), (None, (5,))),
                                    ("HGSS", ((0,), (1,)), ((0,), (1,))),
                                    ("PT", ((0xFFFFFFFF, 1), (4, 1)), ((0xFFFFFFFF, 1), (4, 1))),
                                    *((f, ((1, 3), (1, 2)), ((1, 1), (1, 1))) for f in ("PT", "DP", "HGSS"))):
        named[f"gen4_{major}_{general}_{storage}"] = F.make_gen4(major, general, storage)
    for a, b in ((1, 2), (5, 6), (0xFFFFFFFF, 0), (0xFFFFFFFF, 4)):
        named[f"gen3_{a}_{b}"] = F.make_gen3((a, b))
    for emerald in (False, True):
        for word, money in ((0, 3000), (0x00120034, 3000), (0x89ABCDEF, 3000), (5, 3000), (5, 999999), (5, 1000000)):
            named[f"rse_{emerald}_{word:x}_{money}"] = F.make_gen3_rse(emerald, word, money)
    named.update({"gen6": F.make_gen6(), "gen7_SM": F.make_gen7("SM"), "gen7_USUM": F.make_gen7("USUM"),
                  "sample_gen2": samples["g2_GS"], "sample_gen6": samples["g6_ORAS"], "sample_gen7": samples["g7_USUM"]})
    named["rse_hack"] = F.make_gen3_rse(False, 0x5A17B0C1, 3000 ^ 0x5A17B0C1)
    import test_save_blocks
    import test_save_copies
    named["emerald_key_one"] = test_save_blocks.emerald_with_key_one()
    named["gen5_other_box"] = test_save_copies.gen5(box=2, hours=20)
    named["gen5_ash"] = test_save_copies.gen5(box=1)
    fixtures = {name: store.put(raw) for name, raw in named.items()}
    assert None not in fixtures.values()
    print(len(rec.cases), "cas,", len(store.specs), "fichiers,", rec.skipped, "ecartes,",
          sum("err" in c["out"] for c in rec.cases if "ok" in c["out"] or "err" in c["out"]), "refus")
    O.dump(os.path.join(GOLDEN, "repair.json"), {"raws": store.specs, "fixtures": fixtures, "cases": rec.cases})


def real_cases(raw, seed, gen, count):
    runs, rng = [], random.Random(seed)

    def add(op, data, key=None, table=None, pockets=None, ids=()):
        data = bytes(data)
        n = min(len(raw), len(data))
        patch = [] if data[:n] == raw[:n] else [[k, data[k:k + 1].hex()] for k in range(n) if raw[k] != data[k]]
        tail = O.sparse(data[n:]) if data[n:] else None
        case = {"op": op, "len": n, "patch": patch, "tail": tail, "key": key, "table": table, "pockets": pockets}
        if op == "repair":
            case["ids"] = list(ids)
        case["out"] = play(op, data, key, table_of(table), pockets_of(pockets), ids)
        runs.append(case)
        return case["out"]

    if O.ROM:
        add("diagnose", raw, O.ROM["key"], "rom", "rom")
        add("analyse", raw, O.ROM["key"], "rom", "rom")
    else:
        add("diagnose", raw)
        add("analyse", raw)
    for _ in range(count if gen else 2):
        explore(None, rng, raw, gen or 0, add)
    return runs


def corpus(count):
    seen, cases = set(), []
    for path in corpus_files():
        with open(path, "rb") as f:
            raw = f.read()
        sha = O.digest(raw)
        if sha in seen:
            continue
        seen.add(sha)
        gen = generation(raw)
        runs = real_cases(raw, sha, gen, count)
        cases.append({"path": os.path.relpath(path, os.path.join(ROOT, "_3dstest")), "sha": sha, "gen": gen, "cases": runs})
    O.dump(os.path.join(WORK, "corpus_repair.json"), cases)
    print(len(cases), "sauvegardes,", sum(len(c["cases"]) for c in cases), "cas")


if __name__ == "__main__":
    if sys.argv[1:2] == ["corpus"]:
        corpus(int(sys.argv[2]) if len(sys.argv) > 2 else 20)
    else:
        main()

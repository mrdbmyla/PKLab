import binascii
import copy
import datetime
import hashlib
import json
import os
import random
import re
import struct
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
sys.path.insert(0, os.path.join(ROOT, "tests"))

import save_editor as SE
import save_gen2 as G2


class FixedDate(datetime.date):
    @classmethod
    def today(cls):
        return cls(2026, 12, 24)


SEED = [0]
ROM = {}
for sample in (b"", b"\x00", b"123456789", bytes(range(256)) * 5):
    assert SE._crc16_ccitt(sample) == binascii.crc_hqx(sample, 0xFFFF)
SE._crc16_ccitt = lambda data: binascii.crc_hqx(bytes(data), 0xFFFF)
random.SystemRandom = lambda: random.Random(SEED[0])
datetime.date = FixedDate

KINDS = ((struct.error, "Struct"), (IndexError, "Index"), (KeyError, "Key"), (TypeError, "Type"), (ValueError, "Value"))


def clean(value):
    if isinstance(value, str):
        return value.encode("utf-16-le", "surrogatepass").decode("utf-16-le", "replace")
    if isinstance(value, (bytes, bytearray)):
        return bytes(value).hex()
    if isinstance(value, dict):
        return {str(k): clean(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [clean(v) for v in value]
    return value


def digest(raw):
    return hashlib.sha256(bytes(raw)).hexdigest()[:24]


def brief(value):
    value = clean(value)
    text = json.dumps(value)
    return value if len(text) <= 160 else {"sha": digest(text.encode()), "len": len(text)}


def failure(error):
    kind = next((name for cls, name in KINDS if isinstance(error, cls)), None)
    if kind is None:
        raise error
    return {"err": kind, "msg": None if kind in ("Struct", "Index", "Type") else str(error)}


def odd_table(gen):
    out = {}
    for nat, row in SE.base_table(gen).items():
        if nat % 17:
            out[nat] = [(row[0] + nat) % 256] + row[1:6] + [(row[6] + nat) % 6, (row[7] * 3) % 256, nat % 256,
                                                            row[9], nat % 77, row[11]]
    return out


def odd_pockets():
    return {i: i % 5 for i in range(1, 900) if i % 3}


def odd_names(gen):
    if gen in (6, 7):
        return None
    out = {}
    for nat in range(1, SE.DEX_MAX[gen] + 1):
        if nat % 13:
            a, b = nat % 26, nat // 26
            out[nat] = {2: lambda: bytes([0x80 + a, 0x80 + b]), 3: lambda: bytes([0xBB + a, 0xBB + b]),
                        4: lambda: [0x12B + a, 0x12B + b], 5: lambda: [65 + a, 65 + b]}[gen]()
    return out


def table_for(sv, flag):
    return ROM["table"] if flag == "rom" else odd_table(sv.gen) if flag else None


def names_for(sv, flag):
    return ROM["names"] if flag == "rom" else odd_names(sv.gen) if flag else None


def rules_for(gen, family):
    return ROM["rules"] if ROM else SE.trade_evolution_rules(None, None, gen, family)


def summary(sv):
    return {"gen": sv.gen, "family": sv.family, "items": SE.save_family(sv), "problems": sv.problems,
            "readOnly": sv.read_only}


def check_all(sv, table, pockets):
    boxes = sv.pc()[0]
    return [SE.check_mon(sv.gen, m, table, pockets, sv.family) for m in sv.party() + [m for b in boxes for m in b]]


def apply(sv, op, old):
    name, args = op[0], op[1:]
    if name == "summary":
        return summary(sv)
    if name == "trainer":
        return sv.trainer()
    if name == "party":
        return sv.party()
    if name == "pc":
        return sv.pc()
    if name == "bag":
        return SE.bag(sv)
    if name == "dex":
        return SE.dex(sv)
    if name == "check":
        odd = args[0]
        return check_all(sv, table_for(sv, odd) or SE.base_table(sv.gen),
                         ROM["pockets"] if odd == "rom" else odd_pockets() if odd else SE.item_pockets_default(SE.save_family(sv)))
    if name == "check_plain":
        return check_all(sv, None, None)
    if name == "export":
        return SE.export_mon(sv, tuple(args[0]))
    if name == "badges":
        return sv.badge_mask()
    if name == "save":
        out = SE.save_bytes(sv, old)
        again = SE.open_save_bytes(out, args[0])
        return [digest(out), len(out), summary(again)]
    if name == "threshold":
        sv.shiny_threshold = args[0]
    elif name == "money":
        SE.set_money(sv, args[0])
    elif name == "edit":
        SE.edit_mon(sv, tuple(args[0]), args[1], table_for(sv, args[2]))
    elif name == "set_bag":
        SE.set_bag(sv, args[0])
    elif name == "set_dex":
        SE.set_dex(sv, args[0], args[1], table_for(sv, args[2]))
    elif name == "remove":
        SE.remove_mon(sv, tuple(args[0]))
    elif name == "import":
        SE.import_mon(sv, tuple(args[0]), bytes.fromhex(args[1]), table_for(sv, args[2]))
    elif name == "create":
        where, species, level, nature, shiny, moves, ivs, seed, odd = args
        SEED[0] = seed
        SE.create_mon(sv, tuple(where), species, level, nature, shiny, moves, table_for(sv, odd), ivs, names_for(sv, odd))
    elif name == "trade":
        where, source, target, changes, odd = args
        rules = rules_for(sv.gen, sv.family)
        table = table_for(sv, odd) or SE.base_table(sv.gen)
        SE.trade_evolve(sv, tuple(where), source, target, changes, rules, table, names_for(sv, odd))
    else:
        raise AssertionError(name)
    return digest(sv.raw)


def outside(sv, op):
    if op[0] not in ("edit", "remove", "import", "create", "trade"):
        return False
    where = op[1]
    if where[0] == "party":
        return where[1] >= 6
    boxes, slots = box_shape(sv.gen)
    return where[1] >= boxes or where[2] >= slots


def run(raw, key, ops):
    raw = bytes(raw)
    try:
        sv = SE.open_save_bytes(raw, key)
    except Exception as e:
        return [failure(e)]
    out = []
    for op in ops:
        kept = copy.deepcopy(sv)
        try:
            done = {"ok": brief(apply(sv, op, raw))}
            if outside(kept, op):
                raise ValueError("Emplacement du Pokémon invalide")
            out.append(done)
        except Exception as e:
            out.append(failure(e))
            sv = kept
        if op[0] == "save":
            sv = kept
    return out


NICKS = ["PIKA", "Évoli", "  Zed ", "a", "ABCDEFGHIJ", "ABCDEFGHIJK", "ABCDEFGHIJKLM", "", "   ", "Nidoran♀", "Mr. Mime", "é!?-/",
         "Ho-Oh", "\u00a0x\u00a0", "日本", "ｚｅｄ", "😀", "a\u0301b", "x\u200by", "\ue000", "\x1cA\x1f", "PK", "É(1)&+", "ǅ", "ŒUF",
         "…“”‘’", "{A}", "ß", "İ", "ﬁ", "A\tB"]
READS = [["summary"], ["trainer"], ["party"], ["pc"], ["bag"], ["dex"], ["check", False], ["check", True], ["check_plain"]]


def box_shape(gen):
    return {2: (14, 20), 3: (14, 30), 4: (18, 30), 5: (24, 30), 6: (31, 30), 7: (32, 30)}[gen]


def random_ops(rng, sv, key, count):
    gen = sv.gen
    boxes, slots = box_shape(gen)
    filled = [("box", b, i) for b, box in enumerate(sv.pc()[0]) for i, m in enumerate(box) if m]
    party = [("party", i) for i in range(len(sv.party()))]
    species = [m["species"] for m in sv.party() if m and not m["bad"]] or [1]
    bag = SE.bag(sv)
    pool = []

    def where():
        k = rng.random()
        if k < 0.42 and party:
            return rng.choice(party)
        if k < 0.75 and filled:
            return rng.choice(filled)
        if k < 0.82:
            return "party", rng.randrange(8)
        if k < 0.84:
            return "box", rng.randrange(boxes, boxes + 6), rng.randrange(slots)
        return "box", rng.randrange(boxes), rng.randrange(slots)

    def odd():
        return "rom" if ROM else rng.random() < 0.3

    def number(low, high):
        return rng.randrange(low, high) if rng.random() < 0.96 else rng.choice([-1, 256, 65535, 65536, 70000, -40000])

    def changes():
        out = {}
        dex = 807 if gen == 7 else SE.DEX_MAX[gen]
        fields = {
            "species": lambda: number(1, dex + 1),
            "item": lambda: number(0, 250 if gen == 2 else 400),
            "friendship": lambda: number(0, 256),
            "moves": lambda: [number(0, 252 if gen == 2 else 355) for _ in range(4 if rng.random() < 0.95 else 3)],
            "ivs": lambda: [rng.randrange(-2, 40) for _ in range(6 if gen > 2 or rng.random() < 0.3 else 4)],
            "evs": lambda: [number(0, 65536 if gen == 2 else 253) for _ in range(6 if gen > 2 else 5)],
            "level": lambda: rng.randrange(-3, 110),
            "nature": lambda: rng.randrange(-3, 30),
            "shiny": lambda: rng.random() < 0.5,
            "nickname": lambda: rng.choice(NICKS),
        }
        for name in rng.sample(sorted(fields), rng.choice([1, 1, 1, 2, 3, 6])):
            out[name] = fields[name]()
        return out

    def new_bag():
        out = {}
        for p in rng.sample(bag, rng.randrange(1, len(bag) + 1)):
            items = [list(x) for x in p["items"]]
            rng.shuffle(items)
            items = items[:rng.randrange(len(items) + 1)]
            top = {2: 250, 3: 377, 4: 537, 5: 639}.get(gen, 960)
            if gen == 2 and p["key"] == "tm" and rng.random() < 0.8:
                items += [[rng.choice(G2.TM_ITEMS), number(0, 120)] for _ in range(rng.randrange(6))]
            else:
                items += [[number(0, top), number(-1, 1100)] for _ in range(rng.randrange(6))]
            if rng.random() < 0.05:
                items += [[1 + k, 1] for k in range(p["size"] + 1)]
            out[p["key"]] = items
        return out

    def dex_numbers():
        top = 807 if gen == 7 else SE.DEX_MAX[gen]
        return [rng.randrange(-2, top + 5) for _ in range(rng.choice([0, 3, 40, 300]))]

    def source():
        if filled + party:
            data = SE.export_mon(sv, rng.choice(filled + party))
            if data:
                pool.append(data)
        k = rng.random()
        if k < 0.1 or not pool:
            return bytes(rng.randrange(256) for _ in range(rng.choice([0, 32, 48, 73, 80, 100, 136, 220, 232, 236, 260])))
        data = bytearray(rng.choice(pool))
        if k < 0.25:
            data[rng.randrange(len(data))] ^= 1 << rng.randrange(8)
        elif k < 0.4 and gen > 2 and filled:
            w = rng.choice(filled)
            data = bytearray(sv.read(w) if gen > 5 else SE.read_mon(sv, w))
        elif k < 0.5 and gen > 2:
            data += bytes({3: 100, 4: 236, 5: 220, 6: 260, 7: 260}[gen] - len(data))
        return bytes(data)

    def create():
        top = 807 if gen == 7 else SE.DEX_MAX[gen]
        moves = [number(0, 252 if gen == 2 else 355) for _ in range(rng.choice([0, 2, 4, 5]))]
        ivs = None if rng.random() < 0.6 else [rng.randrange(-1, 40) for _ in range(6)]
        return ["create", where(), rng.randrange(0 if rng.random() < 0.1 else 1, top + 2), rng.randrange(-2, 105),
                rng.randrange(-2, 28), rng.random() < 0.4, moves, ivs, rng.getrandbits(48), odd()]

    def trade():
        rules = rules_for(gen, sv.family)
        start = rng.choice(species + sorted(rules))
        target, item = rng.choice(rules.get(start) or [(rng.randrange(1, 200), 0)])
        extra = rng.choice([{}, {"item": item}, {"level": 40}, {"nickname": "Troc"}])
        if rng.random() < 0.8:
            w = where()
            name = SE._species_name(sv, start)
            setup = {"species": start, "item": item}
            if gen != 3 and rng.random() < 0.3:
                setup["nickname"] = name[:10]
            return [["edit", w, setup, False], ["trade", w, start, target, extra, odd()]]
        return [["trade", where(), start, target, extra, odd()]]

    ops = [list(op) for op in READS] + [["save", key]]
    if ROM:
        ops += [["check", "rom"]] + [op for _ in range(12) for op in trade()]
    if gen == 5:
        ops.append(["badges"])
    makers = [
        (10, lambda: [["edit", where(), changes(), odd()]]),
        (3, lambda: [create()]),
        (2, lambda: [["remove", where()]]),
        (3, lambda: [["import", where(), source().hex(), odd()]]),
        (2, trade),
        (2, lambda: [["set_bag", new_bag()]]),
        (1, lambda: [["set_dex", dex_numbers(), dex_numbers(), odd()]]),
        (1, lambda: [["money", rng.choice([0, 1, 12345, 999999, 9999999, 10 ** 9, -5])]]),
        (1, lambda: [["export", where()]]),
        (0.3, lambda: [["threshold", rng.choice([1, 8, 16, 128, 4096, 0x10000])]]),
        (1.5, lambda: [["save", key]]),
        (1.5, lambda: [list(rng.choice(READS))]),
    ]
    while len(ops) < count:
        ops += rng.choices([m for _, m in makers], weights=[w for w, _ in makers])[0]()
    return ops + [list(op) for op in READS] + [["save", key]]


def case(raw, key, seed, count):
    raw = bytes(raw)
    try:
        ops = random_ops(random.Random(seed), SE.open_save_bytes(raw, key), key, count)
    except (ValueError, struct.error, TypeError):
        ops = [list(op) for op in READS]
    return {"key": key, "ops": clean(ops), "out": run(raw, key, clean(ops))}


REPEATED = re.compile(rb"(.)\1{11,}", re.DOTALL)


def sparse(raw):
    raw = bytes(raw)
    fill = max((0, 255), key=raw.count)
    runs, at = [], 0
    for m in REPEATED.finditer(raw):
        if m.start() > at:
            runs.append([at, raw[at:m.start()].hex()])
        if m[1][0] != fill:
            runs.append([m.start(), m[1].hex(), len(m[0])])
        at = m.end()
    if at < len(raw):
        runs.append([at, raw[at:].hex()])
    return {"len": len(raw), "fill": fill, "runs": runs}


def dump(path, value):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(value, f, ensure_ascii=True, separators=(",", ":"))
    print(os.path.basename(path), os.path.getsize(path))

import json
import os
import random
import sys
from types import SimpleNamespace

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path[:0] = [os.path.join(HERE, "relay_site"), os.path.join(ROOT, "app")]
import garde
import coop_any

assert garde.watch
OUT = os.path.join(ROOT, "rust", "crates", "pklab-coop", "tests", "golden", "coop_place.json")
FIELDS = "zone", "x", "height", "z"


def flat(pose):
    return pose and [pose[k] for k in FIELDS]


def main():
    draw = random.Random(20261224)
    keys = [(draw.randrange(27), draw.randrange(120)) for _ in range(12)] + [("matrix", 0)] + [("zone", draw.randrange(650)) for _ in range(6)]
    codes = [[game, repr(key), coop_any.map_code(game, key)] for game in coop_any.GENS for key in keys]
    cases = []
    for _ in range(600):
        ours, others = draw.choice(codes)[2], [draw.choice(codes)[2] for _ in range(3)]
        place = None if draw.random() < 0.08 else [ours, draw.choice([-1, 0, 8191, 8192, draw.randrange(400)]),
                                                   draw.choice([-1, 0, 8191, 8192, draw.randrange(400)]),
                                                   [draw.randrange(65536), draw.randrange(8), draw.randrange(8)]]
        links = {coop_any.code_key(code): (draw.randrange(-90, 90), draw.randrange(-90, 90)) for code in others[:2]}

        def pose():
            if draw.random() < 0.2:
                return None
            return coop_any.encode_pose(draw.choice([ours, *others]), draw.randrange(8192), draw.randrange(8192),
                                        draw.randrange(65536), draw.randrange(8), draw.randrange(8))

        rows = [{"peer": f"p{i}", "nickname": f"Ami {i}", "battle": draw.random() < 0.3} for i in range(draw.randrange(4))]
        shown, raw = {r["peer"]: pose() for r in rows}, {r["peer"]: pose() for r in rows}
        members = {r["peer"]: {"nameColor": draw.choice([None, "#ff8800"])} for r in rows}
        sent = []

        def exchange(_, pose, **__):
            sent.append(pose)
            return shown

        direct = SimpleNamespace(exchange=exchange, raw_peers=lambda: raw, live_players=lambda: rows)
        coop = coop_any.GenericCoop(None, "", {"members": members}, direct, lambda: place, lambda: False, links=lambda _: links)
        coop.next_state = 1e9
        coop.step(0.0)
        players = [[r["peer"], r["nickname"], r["battle"], members[r["peer"]]["nameColor"], flat(shown[r["peer"]]), flat(raw[r["peer"]])]
                   for r in rows]
        seen = [[p["here"], p["x"], p["y"], p["look"], p["face"], p["gait"]] for p in coop.snapshot()]
        cases.append([place, [[*k, *v] for k, v in links.items()], players, flat(sent[0]), seen])
    with open(OUT, "w", encoding="utf-8", newline="\n") as out:
        json.dump({"codes": codes, "cases": cases}, out, separators=(",", ":"))
    seen = [s for c in cases for s in c[4]]
    print(len(codes), "codes", len(cases), "cas", len(seen), "amis", sum(s[0] for s in seen), "visibles", os.path.getsize(OUT))


main()
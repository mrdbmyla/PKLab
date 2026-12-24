import copy
import glob
import gzip
import json
import os
import random
import shutil
import sys
import tempfile
import types

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
DATA = os.path.join(ROOT, "rust", "crates", "pklab-live", "tests", "data")
OUT = os.path.join(DATA, "live_decode.json.gz")
REAL = os.path.join(ROOT, "_3dstest", "rust_proto", "live", "mgba")

import app
import capture
import engine
import gen2_maps
import gen3_maps
import tracker

CLOCK = [0.0]
fake_time = types.SimpleNamespace(time=lambda: CLOCK[0], localtime=app.time.localtime, strftime=app.time.strftime,
                                  sleep=lambda _s: None, monotonic=lambda: CLOCK[0])


def fake_map(group, number):
    if number % 11 == 0:
        raise ValueError("carte")
    if number % 7 == 0:
        return None
    out = {"name": f"{group}:{number}", "displayName": "" if number % 5 == 0 else f"Zone {group % 3}-{number % 6}",
           "width": 40 if number % 2 else None, "height": 30, "soulArea": number}
    if number % 3 == 0:
        out["originX"] = 5
    if number % 4 == 0:
        out["underwater"] = True
    return out


def echo(rom, species, level, hp, hpmax, status, balls, owned, env):
    if species % 17 == 0:
        raise ValueError("x")
    if species % 13 == 0:
        return None
    lead = env["lead"] and [env["lead"]["species"], env["lead"]["level"]]
    return {"balls": [b for b in balls or [] if b[1] % 2],
            "args": [species, level, hp, hpmax, status, None if owned is None else sorted(owned), env["turns"], env["form"], lead,
                     env.get("fish"), env.get("contest", False), env.get("underwater"), env.get("safari", False)]}


def install(folder):
    app.time = tracker.time = fake_time
    app.TRACKER = tracker.Tracker(folder, app.TRACKER.name_of)
    app.GEN3_RAW_PATH = os.path.join(folder, "raw.json")
    app._bridge_file = lambda path: path
    app.CURRENT_ENGINE_KEY = "mgba"
    app.ROM_SIDE_PATH = None
    app.gen2_rom_for = lambda key: key
    app.rom_scan_dirs = lambda: ()
    gen2_maps.get_map_bundle = lambda _rom, group, number, _time, _names: fake_map(group, number)
    gen3_maps.get_map_bundle = lambda _game, group, number, **_k: fake_map(group, number)
    capture.gen2_gender = lambda *_a: None
    capture.gen2_odds = lambda rom, species, hp, hpmax, status, balls, env: echo(
        rom, species, env["level"], hp, hpmax, status, balls, None, env)
    capture.gen3_odds = echo


def run(case):
    folder = tempfile.mkdtemp(prefix="pklab_live_")
    try:
        install(folder)
        state = app.State()
        logs = []
        state.log = logs.append
        engine.SHINY_THRESHOLD = case["shiny"]
        engine.TYPE_OVERRIDE = {int(k): tuple(v) for k, v in case["types"].items()}
        state.hack_mode = case["modern"]
        wanted = []
        for step in case["steps"]:
            kind = step[0]
            if kind == "rom":
                app.CURRENT_ROM_PATH = step[1]
                app.ROM_SIDE_PATH = step[2]
            elif kind == "forget":
                state.request_redetect()
            elif kind == "edit":
                wanted.append(app.TRACKER.edit(*step[1:]))
            elif kind == "clear":
                wanted.append(app.TRACKER.clear_battles(step[1]))
            elif kind == "journal":
                rom = step[1]
                path = app.TRACKER.path(rom)
                disk = json.load(open(path, encoding="utf-8")) if os.path.exists(path) else None
                wanted.append(copy.deepcopy([app.TRACKER.get(rom), app.TRACKER.battles(rom), disk]))
            else:
                CLOCK[0] = step[1]
                raw = json.loads(step[2])
                state.last_output_json, logs[:] = None, []
                (state.tick_once_gen2 if case["gen"] == 2 else state.tick_once_gen3_lua)(raw)
                out = state.last_output_json
                pos = state.minimap_pos
                wanted.append([out and out.decode("utf-8"), list(logs), pos and [pos["x"], pos["y"], pos["mapGroup"], pos["mapNum"]]])
        return dict(case, wanted=json.loads(json.dumps(wanted)))
    finally:
        shutil.rmtree(folder, ignore_errors=True)


class Game:
    def __init__(self, rng, gen):
        self.rng, self.gen = rng, gen
        self.code = rng.choice(["GEN2:CRYSTAL", "GEN2:GOLD", "GEN2:SILVER"] if gen == 2 else ["BPEF", "BPRF", "BPGF", "AXVF", "AXPF", "ZZZZ"])
        self.party = [self.mon() for _ in range(rng.randrange(1, 7))]
        self.enemy, self.kind, self.safari, self.fish = [], None, False, 0
        self.place = [rng.randrange(40), rng.randrange(30), rng.randrange(3), rng.randrange(12)]
        self.tod, self.balls, self.owned = rng.randrange(4), [[4, 5], [1, 2]], True
        self.hide = 0

    def mon(self):
        rng = self.rng
        most = rng.choice([1, 12, 40, 200, 700])
        out = {"species": rng.choice([rng.randrange(1, 252 if self.gen == 2 else 387), 25, 81, 302 if self.gen == 3 else 92]),
               "level": rng.randrange(1, 101), "hpCur": rng.randrange(1, most + 1), "hpMax": most, "status": rng.choice([0, 0, 0, 1, 8, 16, 32, 64, 128])}
        moves = [rng.randrange(1, 252) for _ in range(rng.randrange(1, 5))]
        pp = [rng.randrange(1, 41) for _ in moves] + [0] * (4 - len(moves))
        moves += [0] * (4 - len(moves))
        if self.gen == 2:
            dv = rng.choice([(rng.randrange(16), rng.randrange(16), rng.randrange(16), rng.randrange(16)), (10, 10, 10, 10), (2, 10, 10, 10)])
            return {"species": out["species"], "level": out["level"], "hpCur": out["hpCur"], "hpMax": most, "otid": rng.choice([-1, rng.randrange(65536)]),
                    "item": rng.randrange(256), "status": out["status"], "dv": dict(zip(("atk", "def", "spe", "spc"), dv)), "moves": moves, "pp": pp}
        pid = rng.getrandbits(32)
        otid = pid ^ rng.randrange(20) if rng.random() < 0.15 else rng.getrandbits(32)
        ivs, evs = ({k: rng.randrange(n) for k in ("hp", "atk", "def", "spa", "spd", "spe")} for n in (32, 256))
        return {"species": out["species"], "level": out["level"], "hpCur": out["hpCur"], "hpMax": most, "pid": pid, "otid": otid,
                "abilitySlot": rng.randrange(2), "status": out["status"], "ivs": ivs, "moves": moves, "pp": pp, "evs": evs}

    def turn(self):
        rng = self.rng
        if self.hide:
            self.hide -= 1
        if self.kind is None:
            self.idle()
        else:
            self.fight()
        roll = rng.random()
        if roll < 0.02:
            self.hide = rng.choice([1, 3, 5])
        elif roll < 0.04:
            self.balls = rng.choice([None, [], [[5, 2]], [[4, 1], [2, 30]], [[4, 5]]])
        elif roll < 0.05:
            self.owned = not self.owned
        elif roll < 0.06:
            self.tod = rng.randrange(4)

    def idle(self):
        rng, roll = self.rng, self.rng.random()
        if roll < 0.35:
            self.place[0] += rng.choice([-1, 1, 1])
            self.place[1] = max(0, self.place[1] + rng.choice([-1, 0, 1]))
            self.place[0] = max(0, self.place[0])
        elif roll < 0.45:
            self.place = [rng.randrange(50), rng.randrange(40), rng.randrange(3), rng.randrange(12)]
        elif roll < 0.65:
            self.start("wild")
        elif roll < 0.75:
            self.start("trainer")
        elif roll < 0.80:
            for mon in self.party:
                mon["hpCur"], mon["status"] = mon["hpMax"], 0
        elif roll < 0.84 and len(self.party) < 6:
            self.party.append(self.mon())
        elif roll < 0.87 and len(self.party) > 1:
            self.party.pop(rng.randrange(len(self.party)))
        elif roll < 0.90:
            rng.shuffle(self.party)
        elif roll < 0.94:
            self.level(rng.choice(self.party))
        elif roll < 0.96:
            rng.choice(self.party)["hpCur"] = 0

    def level(self, mon):
        mon["level"] = min(100, mon["level"] + 1)
        mon["hpMax"] += 2
        mon["hpCur"] += 2
        if self.rng.random() < 0.15:
            mon["species"] += 1
        if self.rng.random() < 0.3:
            slot = self.rng.randrange(4)
            mon["moves"][slot], mon["pp"][slot] = self.rng.randrange(1, 252), self.rng.randrange(1, 36)

    def start(self, kind):
        rng = self.rng
        self.kind = kind
        self.enemy = [self.mon() for _ in range(rng.randrange(1, 7) if kind == "trainer" else rng.choice([1, 1, 1, 2]))]
        self.safari, self.fish = rng.random() < 0.1, rng.choice([0, 0, 0, 4, 6])
        self.enter(self.enemy, 0)
        alive = [i for i, m in enumerate(self.party) if m["hpCur"]]
        if alive:
            self.enter(self.party, alive[0])

    def enter(self, side, slot):
        for mon in side:
            mon.pop("active", None)
            mon.pop("stages", None)
        if self.rng.random() < 0.85:
            side[slot]["stages"] = [0] * 7
            side[slot]["active"] = True
        if side is self.enemy and self.gen == 3 and self.rng.random() < 0.6:
            for mon in side:
                mon.pop("announced", None)
            side[slot]["announced"] = True

    def fight(self):
        rng, roll = self.rng, self.rng.random()
        mine = [m for m in self.party if m.get("active")] or self.party[:1]
        foes = [m for m in self.enemy if m.get("active")] or self.enemy[:1]
        if not mine or not foes:
            return self.stop()
        me, foe = mine[0], foes[0]
        if roll < 0.55:
            for a, b in ((me, foe), (foe, me)):
                if rng.random() < 0.8:
                    slot = rng.randrange(4)
                    if a["pp"][slot]:
                        a["pp"][slot] -= rng.choice([1, 1, 2]) if a["pp"][slot] > 1 else 1
                        if rng.random() < 0.8:
                            b["hpCur"] = max(0, b["hpCur"] - rng.randrange(1, b["hpMax"] + 2) // rng.choice([1, 3, 8]))
                    if rng.random() < 0.15:
                        b["status"] = rng.choice([1, 2, 8, 16, 32, 64, 128, 0])
                    if rng.random() < 0.2 and "stages" in a:
                        a["stages"][rng.randrange(7)] = rng.randrange(-6, 7)
        elif roll < 0.62 and len(self.party) > 1:
            self.enter(self.party, rng.randrange(len(self.party)))
        elif roll < 0.72:
            alive = [i for i, m in enumerate(self.enemy) if m["hpCur"]]
            if alive:
                self.enter(self.enemy, rng.choice(alive))
            else:
                self.stop()
        elif roll < 0.76:
            self.level(me)
        elif roll < 0.79:
            foe["hpCur"] = min(foe["hpMax"], foe["hpCur"] + 20)
        elif roll < 0.82:
            self.kind = "trainer" if self.kind == "wild" else "wild"
        elif roll < 0.84:
            self.kind, self.enemy = "wild", [self.mon()]
        elif roll < 0.90 and self.kind == "wild":
            if len(self.party) < 6:
                caught = copy.deepcopy(foe)
                for key in ("active", "stages", "announced"):
                    caught.pop(key, None)
                self.party.append(caught)
            self.stop()
        elif roll < 0.96:
            self.stop()
        else:
            mon = rng.choice(self.party + self.enemy)
            mon[rng.choice(["hpCur", "hpMax", "level"])] = rng.choice([0, 1, 255])

    def stop(self):
        self.kind, self.enemy = None, []
        for mon in self.party:
            mon.pop("active", None)
            mon.pop("stages", None)

    def raw(self):
        rng = self.rng
        party = [] if self.hide and rng.random() < 0.8 else self.party
        enemy = [] if self.hide and rng.random() < 0.5 else self.enemy
        order = ["species", "level", "hpCur", "hpMax", "pid", "otid", "abilitySlot", "item", "status", "ivs", "dv", "moves", "pp",
                 "stages", "active", "announced", "evs"]
        shape = lambda mons: [{k: m[k] for k in order if k in m} for m in mons]
        pos = None if self.hide else dict(zip(("x", "y", "mapGroup", "mapNum"), self.place))
        size = 32 if self.gen == 2 else 49
        bits = bytearray(size)
        for mon in self.party:
            if self.owned and mon["species"] <= 8 * size:
                bits[mon["species"] - 1 >> 3] |= 1 << (mon["species"] - 1 & 7)
        out = {"game": self.code}
        if self.gen == 2:
            if self.hide and rng.random() < 0.2:
                return {"game": "?", "player": [], "enemy": []}
            out.update(gen=2, frame=0, rng=False)
            if pos:
                out["pos"] = pos
            out["tod"] = self.tod
            if self.kind:
                out.update(fish=self.fish == 4, contest=self.fish == 6)
            out["battle"] = self.kind
        else:
            out.update(frame=0, rng=False)
            if pos:
                out["pos"] = pos
            if self.kind:
                out.update(trainer=self.kind == "trainer", safari=self.safari)
        out.update(player=shape(party), expAll=False, enemy=shape(enemy))
        if self.gen == 2 or self.balls is not None:
            if self.balls is not None:
                out["balls"] = self.balls
            out["owned"] = bytes(bits).hex()
        return out


def settings(rng, gen, steps):
    types_ = {str(rng.randrange(1, 252)): [rng.randrange(1, 18), rng.choice([None, rng.randrange(1, 18)])] for _ in range(rng.choice([0, 0, 40]))}
    return {"gen": gen, "shiny": rng.choice([8, 8, 0x10000, 64]) if gen == 3 else 8, "types": types_, "modern": rng.random() < 0.2, "steps": steps}


ROMS = ["C:\\jeux\\un.gba", "C:\\jeux\\Été.gba"]


def played(rng, gen, length):
    game, now, rom = Game(rng, gen), 1000.0, ROMS[0]
    steps = [["rom", rom, rng.choice([None, "C:\\jeux\\fiche.gba"])]]
    if rng.random() < 0.6:
        steps.append(["edit", rom, True, None, None])
    for _ in range(length):
        now += rng.choice([0.125, 0.125, 0.25, 0.5, 0.5, 1.5, 4.5, 12.0, 70.0 if rng.random() < 0.2 else 0.1, 200.0 if rng.random() < 0.05 else 0.1])
        game.turn()
        for _ in range(rng.choice([1, 1, 2, 3])):
            steps.append(["raw", now, json.dumps(game.raw(), separators=(",", ":"))])
            now += rng.choice([0.125, 0.25])
        roll = rng.random()
        if roll < 0.01:
            rom = rng.choice(ROMS)
            steps.append(["rom", rom, None])
        elif roll < 0.02:
            steps.append(["forget"])
        elif roll < 0.03:
            steps.append(["clear", rng.choice(ROMS)])
        elif roll < 0.05:
            area = f"Zone {rng.randrange(3)}-{rng.randrange(6)}"
            steps.append(["edit", rng.choice(ROMS), rng.choice([None, True, False]), area, rng.choice(["alive", "dead", "miss", "pending", "?"])])
        elif roll < 0.07:
            steps.append(["journal", rng.choice(ROMS)])
    steps += [["journal", rom] for rom in ROMS]
    return settings(rng, gen, steps)


def recorded(rng, gen, lines):
    now, steps = 1000.0, [["rom", ROMS[0], None], ["edit", ROMS[0], True, None, None]]
    for line in lines:
        now += 0.125
        steps.append(["raw", now, line])
    return settings(rng, gen, steps + [["journal", ROMS[0]]])


def raw_lines():
    for folder in sorted(glob.glob(os.path.join(REAL, "*_*"))):
        with open(os.path.join(folder, "sortie.txt"), encoding="utf-8") as f:
            lines = [line[line.index("{"):].strip() for line in f if '"player"' in line]
        yield (2 if os.path.basename(folder)[:2] in ("or", "ag", "cr") else 3), lines


def main():
    amount, length = (int(sys.argv[1]), int(sys.argv[2])) if len(sys.argv) > 2 else (24, 90)
    out = sys.argv[3] if len(sys.argv) > 3 else OUT
    rng = random.Random(int(sys.argv[4]) if len(sys.argv) > 4 else 20261224)
    cases = [run(played(rng, 2 + i % 2, length)) for i in range(amount)]
    with gzip.open(os.path.join(DATA, "live_bridges.json.gz"), "rt", encoding="utf-8") as f:
        bridges = json.load(f)
    for case in bridges if out != OUT else bridges[:24]:
        lines = [text for text in case["wanted"] if text.startswith("{") and '"player"' in text]
        cases.append(run(recorded(rng, case["gen"], [line for line in lines for _ in range(2)])))
    if out != OUT:
        cases += [run(recorded(rng, gen, lines)) for gen, lines in raw_lines()]
    with open(out, "wb") as f:
        f.write(gzip.compress(json.dumps(cases, ensure_ascii=False, separators=(",", ":")).encode("utf-8"), 9, mtime=0))
    shown = [row for case in cases for row in case["wanted"]]
    texts = json.dumps(shown, ensure_ascii=False)
    print(len(cases), "cas,", len(shown), "sorties,", os.path.getsize(out), "octets")
    for part in ('noBall', '"none', '"unread', '"active', 'foeUnseen', '"k": "capture', '"k": "gift', '"k": "ko', '"k": "shiny', '"k": "trainer',
                 '"st": "miss', '"st": "dead', '"st": "alive', '"res": "cap', "[Capture]", "Erreur rendu", "[Journal]", '"threat4', '"threat4\\": [\\"'):
        print(part, texts.count(part) + (texts.count(part.replace('"', '\\"')) if "\\" not in part else 0), end="  ")
    print()


if __name__ == "__main__":
    main()

import argparse
import json
import random
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, r"C:\pkmn\app")
sys.dont_write_bytecode = True
import tracker

ROM = r"C:\essai\soul.gba"
SPECIES = [1, 4, 7, 25, 133, 144]
AREAS = ["starter", "t1", "t2", "t6", "z1", "z2", "z3", "m7"]
NOW = [1000.0]
tracker.time = type("Clock", (), {"time": staticmethod(lambda: NOW[0])})


class Boxes:
    def __init__(self):
        self.boxed = None

    def boxed_matches(self, address, targets):
        return None if self.boxed is None else {pid for pid in self.boxed if pid in targets}


class Python:
    def __init__(self, folder):
        self.folder, self.boxes = folder, Boxes()
        self.made = tracker.Tracker(str(folder), lambda species: NAMES.get(species))

    def ask(self, step):
        made, kind = self.made, step["op"]
        try:
            if kind == "update":
                self.boxes.boxed = step["boxed"]
                foes = [(str(at + 1), mon) for at, mon in enumerate(step["foes"])]
                party = [{"mon": mon} for mon in step["party"]]
                made.update(ROM, foes, party, step["battle"], step["area"], "EMERALD", visible=foes,
                            soul_zone=step["zone"], soul_label=step["label"], soul_field=step["field"],
                            box_source=(self.boxes, step["source"]) if step["source"] is not None else None)
                return {"ok": True, "party": list(made.soul_party.values())}
            if kind == "rules":
                made.soul_rules = {"dupes": step["dupes"]}
                return None
            if kind == "status":
                return {"ok": made.soul_status(ROM, step["session"], active=step["active"], lost=step["lost"], kept=step["kept"],
                                               buried=step["buried"], starter=step["starter"], team=step["team"])}
            if kind == "edit":
                return {"ok": made.soul_edit(ROM, step["session"], step["area"], step["kind"], step["identity"], step["label"])}
            if kind == "edit_route":
                return made.edit(ROM, step["on"])
            if kind == "reload":
                made.save(force=True)
                self.__init__(self.folder)
                return None
            return made.get(ROM)
        except ValueError as error:
            return {"refused": str(error)}


class Rust:
    def __init__(self, program, folder):
        self.process = subprocess.Popen([program, str(folder)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        text=True, encoding="utf-8")

    def ask(self, step):
        self.process.stdin.write(json.dumps(step) + "\n")
        self.process.stdin.flush()
        line = self.process.stdout.readline()
        if not line:
            raise SystemExit("le programme Rust s'est arrêté")
        return json.loads(line)


def new_mon(rng, pid=None):
    return {"pid": rng.randrange(1, 14) if pid is None else pid, "species": rng.choice(SPECIES), "level": rng.randrange(2, 9),
            "hpCur": 20, "hpMax": 20, "shiny": rng.random() < 0.05}


class World:
    def __init__(self, rng):
        self.rng, self.party, self.foes, self.kind = rng, [new_mon(rng, 100 + at) for at in range(2)], [], None
        self.zone, self.boxed, self.field = 1, [], True

    def update(self):
        rng = self.rng
        if self.foes and rng.random() < 0.12:
            if self.kind == "wild" and rng.random() < 0.6:
                caught = dict(rng.choice(self.foes))
                if rng.random() < 0.5 and len(self.party) < 6:
                    self.party.append(caught)
                elif caught["pid"] is not None:
                    self.boxed.append(caught["pid"])
            self.foes, self.kind = [], None
        elif not self.foes and rng.random() < 0.15:
            self.kind = rng.choice(["wild", "wild", "wild", "trainer"])
            self.foes = [new_mon(rng) for _ in range(rng.choice([1, 1, 2]))]
            if rng.random() < 0.15:
                for mon in self.foes:
                    mon["pid"] = None
        elif self.kind == "wild" and rng.random() < 0.05:
            self.kind = "trainer"
        if not self.foes and rng.random() < 0.15:
            self.zone = rng.choice([0, 1, 2, 3, None])
        for mon in self.party:
            if rng.random() < 0.05:
                mon["hpCur"] = 0
            elif rng.random() < 0.1:
                mon["hpCur"] = rng.randrange(1, 20)
            if rng.random() < 0.01:
                mon["species"] = rng.choice(SPECIES)
        if len(self.party) > 2 and rng.random() < 0.02:
            self.party.pop(rng.randrange(len(self.party)))
        if rng.random() < 0.1:
            self.field = not self.field
        foes = [mon if mon["pid"] is not None else {key: value for key, value in mon.items() if key != "pid"} for mon in self.foes]
        return {"op": "update", "foes": foes, "party": self.party if rng.random() > 0.02 else [], "battle": self.kind,
                "area": rng.choice(["Route 1", None]) if self.zone is None else f"Zone {self.zone}", "zone": self.zone,
                "label": rng.choice([None, "", f"Bois {self.zone}"]), "field": self.field,
                "source": rng.choice([5, 5, 5, 5, 6, None]) if rng.random() < 0.5 else 5,
                "boxed": self.boxed if rng.random() > 0.05 else None}

    def step(self):
        rng = self.rng
        chance = rng.random()
        some = lambda: rng.sample(AREAS, rng.choice([0, 0, 0, 1, 2]))
        identity = lambda: rng.choice([f"p{rng.choice(self.party)['pid']}", "p999", None])
        session = rng.choice(["s" * 32] * 9 + ["t" * 32])
        if chance < 0.78:
            return self.update()
        if chance < 0.90:
            return {"op": "status", "session": session, "active": rng.random() < 0.93, "lost": some(), "kept": some(), "buried": some(),
                    "starter": identity() if rng.random() < 0.1 else None,
                    "team": rng.choice(["auto", [], [identity()], [identity(), identity()], "all"]) if rng.random() < 0.1 else None}
        if chance < 0.95:
            return {"op": "edit", "session": session, "area": rng.choice(AREAS), "kind": rng.choice(["clear", "mon", "dead", "alive", "miss", None]),
                    "identity": identity(), "label": rng.choice([None, "  ", "Grotte", "x" * 130])}
        if chance < 0.96:
            return {"op": "rules", "dupes": rng.random() < 0.5}
        if chance < 0.97:
            return {"op": "edit_route", "on": rng.random() < 0.5}
        return {"op": rng.choice(["get", "get", "reload"])}


def drop_battles(journal):
    return {key: value for key, value in journal.items() if key != "battles"} if isinstance(journal, dict) else journal


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("program")
    parser.add_argument("--parties", type=int, default=200)
    parser.add_argument("--tours", type=int, default=400)
    options = parser.parse_args()
    seen, states = {}, {}
    for seed in range(options.parties):
        rng, NOW[0] = random.Random(seed), 1000.0
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            folders = [Path(folder) / name for name in ("python", "rust")]
            for each in folders:
                each.mkdir()
            python, rust, world = Python(folders[0]), Rust(options.program, folders[1]), World(rng)
            for turn in range(options.tours):
                NOW[0] += rng.choice([0.05, 0.1, 0.3, 0.5, 2.0, 5.0])
                step = {**world.step(), "now": NOW[0], "rom": ROM}
                wanted = python.ask(json.loads(json.dumps(step)))
                found = rust.ask(step)
                if json.dumps(wanted) != json.dumps(found):
                    raise SystemExit(f"écart partie {seed} tour {turn} {step}\nPython {wanted}\nRust   {found}")
                key = step["op"] + (":" + str(wanted.get("refused", "ok")) if isinstance(wanted, dict) else "")
                seen[key] = seen.get(key, 0) + 1
                if step["op"] == "reload":
                    name = Path(python.made.path(ROM)).name
                    files = [each / "journal" / name for each in folders]
                    if files[0].exists() != files[1].exists():
                        raise SystemExit(f"écart de fichier partie {seed} tour {turn}")
                    if files[0].exists():
                        raw = [file.read_bytes() for file in files]
                        journals = [drop_battles(json.loads(data)) for data in raw]
                        if json.dumps(journals[0]) != json.dumps(journals[1]):
                            raise SystemExit(f"écart de journal partie {seed} tour {turn}\n{journals[0]}\n{journals[1]}")
                        files[0].write_bytes(raw[1])
                        files[1].write_bytes(raw[0])
                        seen["fichiers échangés"] = seen.get("fichiers échangés", 0) + 1
                for run in ((python.made.data or {}).get("soul_runs") or {}).values():
                    for entry in run.values():
                        states[entry["st"]] = states.get(entry["st"], 0) + 1
            rust.process.stdin.close()
            rust.process.wait()
    print("aucun écart", seen, states)


NAMES = {}
if __name__ == "__main__":
    from pokedata import SPECIES as KNOWN

    NAMES.update({number: row[0] for number, row in KNOWN.items()})
    main()

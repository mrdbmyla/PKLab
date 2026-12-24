import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path

from update_banc import Pilot, Server, build_zip, digest, tree

OLD = {"pklab.html": b"old html", "data/a.json": b"old data", "data/gone.json": b"old removed"}
NEW = {"pklab.html": b"new html", "data/a.json": b"new data", "data/new.json": b"new"}
KEEP = {"reglages.json": b"{}", "saves/a.sav": b"\x01" * 64}
PARTS = ("pklab.html", "data/", "boxart/", "maj_installee.json", "_maj")
OLD_EXE, NEW_EXE = b"MZ old" * 500, b"MZ new" * 500


def base_of(folder):
    return folder / "local" / "PKLab"


def fresh(folder, light="1.0.8"):
    shutil.rmtree(folder, ignore_errors=True)
    for rel, data in {**KEEP, **(OLD if light else {})}.items():
        path = base_of(folder) / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    if light:
        record = {"version": light, "min_exe": "1.0.7", "files": sorted(OLD)}
        (base_of(folder) / "maj_installee.json").write_text(json.dumps(record))
    (folder / "PKLab.exe").write_bytes(OLD_EXE)


def light_state(folder):
    now = tree(base_of(folder))
    for rel, data in KEEP.items():
        assert now.pop(rel, None) == data, ("fichier du joueur touché", rel)
    now = {rel: data for rel, data in now.items() if rel.startswith(PARTS) and not rel.endswith("/")}
    record = now.pop("maj_installee.json", None)
    version = json.loads(record)["version"] if record else None
    for name, state in (("ancienne", ("1.0.8", OLD)), ("nouvelle", ("9.9.9", NEW)), ("exe seul", (None, {}))):
        if (version, now) == state:
            return name
    return f"MÉLANGE {version} {sorted(now)}"


def exe_state(folder):
    exe = folder / "PKLab.exe"
    if not exe.is_file():
        return "ABSENT"
    return {OLD_EXE: "ancien", NEW_EXE: "nouveau"}.get(exe.read_bytes(), "ABÎMÉ")


class Rust:
    def __init__(self, url, zipped):
        self.pilot = Pilot()
        self.orders = {"legere": dict(op="legere", url=url + "/maj.zip", digest=digest(zipped), expected="9.9.9"),
                       "exe": dict(op="exe", url=url + "/PKLab.exe", digest=digest(NEW_EXE)),
                       "reprise": dict(op="reprise"), "nettoie": dict(op="nettoie")}

    def run(self, folder, op, at=0, mode="", version="1.0.7"):
        line = self.pilot.ask(base=str(base_of(folder)), exe=str(folder / "PKLab.exe"), version=version, min=1000,
                              at=at, mode=mode, **self.orders[op])
        if line.startswith("ICI"):
            self.pilot.kill()
            self.pilot = Pilot()
            return line.split()[1], None
        answer = json.loads(line)
        return None, answer


class Python:
    def __init__(self, url, zipped):
        self.url, self.zipped = url, zipped

    def run(self, folder, op, at=0, mode="", version=None):
        order = dict(folder=str(folder), op=op, at=at, url=self.url + ("/PKLab.exe" if op == "exe" else "/maj.zip"),
                     digest=digest(NEW_EXE if op == "exe" else self.zipped))
        proc = subprocess.Popen([sys.executable, "-B", str(Path(__file__).with_name("update_vieux.py")), json.dumps(order)],
                                stdout=subprocess.PIPE, encoding="utf-8")
        line = proc.stdout.readline()
        if line.startswith("ICI"):
            proc.kill()
        proc.stdout.close()
        proc.wait()
        assert line, order
        return (line.split()[1], None) if line.startswith("ICI") else (None, json.loads(line[4:]))


def cut_everywhere(player, folder, op, light, state, after=("reprise",), version="1.0.7", twice=False):
    states, at = Counter(), 1
    while True:
        fresh(folder, light)
        where, _ = player.run(folder, op, at, "tue", version)
        if not where:
            break
        if twice:
            saved = folder.with_name("copie")
            shutil.rmtree(saved, ignore_errors=True)
            shutil.copytree(folder, saved)
            again = 1
            while player.run(folder, "reprise", again, "tue", version)[0]:
                player.run(folder, "reprise", version=version)
                states[state(folder)] += 1
                shutil.rmtree(folder)
                shutil.copytree(saved, folder)
                again += 1
        first = state(folder) if op == "exe" else None
        for step in after:
            player.run(folder, step, version=version)
        end = state(folder)
        assert first in (None, end), (first, end)
        states[end] += 1
        at += 1
    return at - 1, dict(states)


def errors_everywhere(rust, folder, op, light, mode, state):
    states, at = Counter(), 1
    while True:
        fresh(folder, light)
        _, answer = rust.run(folder, op, at, mode)
        if at > answer["count"]:
            return at - 1, dict(states)
        result = answer["result"]
        result = result.get("result", result)
        before = state(folder)
        rust.run(folder, "reprise")
        end = state(folder)
        good = ("nouvelle", "nouveau") if result["ok"] else ("ancienne", "ancien", "exe seul")
        assert end in good and (op == "legere" or before == end), (op, mode, at, result, before, end)
        states[f"{'ok' if result['ok'] else 'refus'}, {end}"] += 1
        at += 1


def main():
    server = Server()
    zipped = build_zip(NEW)
    server.put("/maj.zip", zipped)
    server.put("/PKLab.exe", NEW_EXE)
    whole = {"ancienne", "nouvelle", "exe seul", "ancien", "nouveau"}
    begin = time.monotonic()
    with tempfile.TemporaryDirectory(dir=os.environ.get("TEMP")) as root:
        folder = Path(root) / "jeu"
        rust, python = Rust(server.url, zipped), Python(server.url, zipped)
        cases = [("légère sur légère", "legere", "1.0.8", light_state, {}),
                 ("première légère", "legere", None, light_state, {}),
                 ("légère, reprise coupée aussi", "legere", "1.0.8", light_state, {"twice": True}),
                 ("exe", "exe", None, exe_state, {"after": ("nettoie",)}),
                 ("nouvel exe sur ancienne légère", "reprise", "1.0.8", light_state, {"version": "2.0.0"})]
        for label, op, light, state, more in cases:
            count, states = cut_everywhere(rust, folder, op, light, state, **more)
            print(f"Rust tué, {label} : {count} points, {states}", flush=True)
            assert count and set(states) <= whole and ("exe seul" not in states or light is None or op == "reprise"), states
        for mode in ("plein", "refus"):
            for op, light, state in (("legere", "1.0.8", light_state), ("legere", None, light_state), ("exe", None, exe_state)):
                count, states = errors_everywhere(rust, folder, op, light, mode, state)
                print(f"Rust {mode}, {op} {light or ''} : {count} points, {states}", flush=True)
        rust.pilot.close()
        if "--python" in sys.argv:
            for label, op, light, state, more in (cases[0], cases[3]):
                more = {**more, "after": ("reprise",)}
                count, states = cut_everywhere(python, folder, op, light, state, **more)
                print(f"Python tué, {label} : {count} points, {states}", flush=True)
            fresh(folder, None)
            os.replace(folder / "PKLab.exe", folder / "PKLab.exe.old")
            python.run(folder, "garde")
            print("Python, garde, nouvel exe disparu : PKLab.exe", exe_state(folder), flush=True)
    print(f"{time.monotonic() - begin:.0f} s")
    return 0


if __name__ == "__main__":
    sys.exit(main())

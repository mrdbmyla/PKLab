import argparse
import collections
import hashlib
import os
import sqlite3
import tempfile
import threading
import time
from pathlib import Path

os.environ["PKLAB_RELAY_SUIVI"] = "1"

import net_trade_cut as cuts
import relay_banc
from net_banc import Probe, Refused

LIMIT = 4.0


class Load:
    def __init__(self, folder, kind, count):
        self.alive = True
        self.done = 0
        self.threads = [threading.Thread(target=getattr(self, kind), args=(folder / f"charge{at}.db",)) for at in range(count)]
        for thread in self.threads:
            thread.start()

    def disque(self, path):
        while self.alive:
            db = sqlite3.connect(path, timeout=30, isolation_level=None)
            db.execute("PRAGMA journal_mode = WAL")
            db.execute("PRAGMA synchronous = NORMAL")
            db.execute("CREATE TABLE IF NOT EXISTS t (x)")
            db.execute("BEGIN IMMEDIATE")
            db.execute("DELETE FROM t")
            db.executemany("INSERT INTO t VALUES (?)", [(os.urandom(4000),) for _ in range(20)])
            db.execute("COMMIT")
            db.close()
            self.done += 1

    def processeur(self, _):
        block = bytes(1 << 22)
        while self.alive:
            hashlib.sha256(block).digest()
            self.done += 1

    def ecriture(self, path):
        block = os.urandom(1 << 22)
        while self.alive:
            with open(path, "wb") as file:
                for _ in range(8):
                    file.write(block)
                file.flush()
                os.fsync(file.fileno())
            self.done += 1

    def antivirus(self, path):
        source = relay_banc.BINARY.read_bytes()
        at = 0
        while self.alive:
            fresh = path.with_name(f"{path.stem}_{at}.exe")
            at += 1
            fresh.write_bytes(source + os.urandom(64))
            with open(fresh, "rb") as file:
                file.read(4096)
            fresh.unlink()
            self.done += 1

    def stop(self):
        self.alive = False
        for thread in self.threads:
            thread.join()


def measure(folder, relay, player, load, count, seconds, hold):
    cuts.OTHER[0], cuts.TENIR = player, hold
    room = cuts.Room(folder, relay, "GOLD")
    room.front.trace = collections.deque(maxlen=100000)
    probe = Probe(folder)
    probe.samples = collections.deque(maxlen=100000)
    burden = Load(folder, load, count) if count else None
    refused = 0
    spent = []
    try:
        for side, raw in zip(room.sides, room.saves):
            side.reset(raw, "disque")
        view = None
        begin = time.monotonic()
        turn = 0
        while time.monotonic() - begin < seconds:
            side = room.sides[turn % 2]
            turn += 1
            start = time.monotonic()
            try:
                room.forget()
                start = time.monotonic()
                view = side("begin", session=room.session, peer=room.peer(side))
                assert view
                side("cancel", session=room.session, peer=room.peer(side))
            except Refused as error:
                if str(error) != "unavailable":
                    raise
                refused += 1
            spent.append(time.monotonic() - start)
    finally:
        if burden:
            burden.stop()
        notes = [note for note in tuple(room.front.trace) if note.get("reliée", 0) >= begin]
        log = room.relay.log
        room.close()
    times = sorted((note["réponse"] - note["reliée"]) if "réponse" in note else 99 for note in notes)
    mute = sum(value == 99 for value in times)
    linked = max((note["reliée"] - note["reçue"] for note in notes), default=0)
    phases = collections.Counter()
    if log.exists():
        for line in log.read_text("utf-8", "replace").splitlines():
            if line.startswith("lente"):
                name = line[6:].rsplit(" ", 1)[0] if relay == "rust" else "requête > 1 s"
                phases[name] += 1
    stalls = [(at - sync, at) for at, _, sync, _ in tuple(probe.samples) if sync > 0.1]

    def struck(note):
        end = note.get("réponse", note["reliée"] + LIMIT)
        return any(low < end and high > note["reliée"] for low, high in stalls)
    slow = [note for note in notes if note.get("réponse", note["reliée"] + LIMIT) - note["reliée"] > 0.3]
    quick = [note for note in notes if note not in slow]
    lates = max(sample[1] for sample in probe.samples)
    syncs = sorted(sample[2] for sample in probe.samples)

    def at(values, part):
        return values[min(len(values) - 1, int(len(values) * part))] if values else 0
    shown = [value if value < 99 else float("inf") for value in (at(times, 0.5), at(times, 0.99), times[-1] if times else 0)]
    print(f"relais {relay:6} joueurs {player:6} {load if count else 'repos':10} x{count:<3}{' base tenue' if hold else ''}"
          f"{' sans vidage' if os.environ.get('PKLAB_DIAG_SYNC') else ''} : {len(times)} requêtes, médiane {shown[0]:.3f} s, "
          f"99 % {shown[1]:.2f} s, max {shown[2]:.2f} s, > 1 s {sum(value > 1 for value in times)}, "
          f"sans réponse {mute}, « unavailable » {refused} | liaison max {linked:.2f} s, réveil max {lates:.2f} s, "
          f"fsync médian {at(syncs, 0.5):.3f} s max {syncs[-1]:.2f} s, charge {burden.done if burden else 0} tours | "
          f"disque bloqué > 0,1 s pendant {sum(map(struck, slow))}/{len(slow)} requêtes lentes (> 0,3 s) et {sum(map(struck, quick))}/{len(quick)} rapides | {dict(phases)}", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--durée", type=float, default=40)
    parser.add_argument("--essais", default="repos:0,processeur:40,disque:10,disque:40")
    parser.add_argument("--paires", default="rust/rust,python/python,rust/python,python/rust", help="relais/joueurs")
    parser.add_argument("--tenir", action="store_true")
    options = parser.parse_args()
    if "PKLAB_RELAY_DIAG" in os.environ:
        relay_banc.BINARY = Path(os.environ["PKLAB_RELAY_DIAG"])
    for trial in options.essais.split(","):
        load, count = trial.split(":")
        for pair in options.paires.split(","):
            relay, player = pair.split("/")
            with tempfile.TemporaryDirectory(dir=relay_banc.ESSAI, ignore_cleanup_errors=True) as folder:
                measure(Path(folder), relay, player, load, int(count), options.durée, options.tenir)


if __name__ == "__main__":
    main()

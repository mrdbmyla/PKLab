import argparse
import json
import shutil
import sys
import tempfile
from pathlib import Path

from relay_banc import ESSAI, Relay
from relay_compare import Duel, Gap, Storm, trade_to_the_end


def swap(duel, kinds):
    duel.bases()
    duel.close()
    duel.relays = [Relay(kind, path, duel.clock, False) for kind, path in zip(kinds, duel.paths)]


def share(duel, source):
    duel.close()
    for path in duel.paths:
        for end in ("-wal", "-shm"):
            Path(f"{path}{end}").unlink(missing_ok=True)
    shutil.copy(duel.paths[source], duel.paths[1 - source])
    duel.mirror.forward.clear()
    duel.mirror.back.clear()
    duel.relays = [Relay(kind, path, duel.clock, False) for kind, path in zip(("python", "rust"), duel.paths)]


def views(duel):
    return [duel.call(token, action, data) for token in duel.tokens for action, data in (
        ("sync", {"compare": True, "inbox": True, "rankGame": "POKEMON B2", "rankMetric": "captures"}), ("coop_list", {}))]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--graines", type=int, default=3)
    parser.add_argument("--requetes", type=int, default=1200)
    options = parser.parse_args()
    gaps = 0
    for seed in range(101, 101 + options.graines):
        with tempfile.TemporaryDirectory(dir=ESSAI, ignore_cleanup_errors=True) as directory:
            duel = Duel(directory)
            storm = Storm(duel, seed)

            def play(name):
                for _ in range(options.requetes):
                    storm.step()
                rows = sum(duel.bases().values())
                print(f"graine {seed} : {name} : {options.requetes} requêtes identiques, {rows} lignes identiques", flush=True)

            try:
                play("chaque serveur sur sa base")
                trade_to_the_end(duel)
                swap(duel, ("rust", "python"))
                play("base écrite par Rust reprise par Python, et l'inverse")
                swap(duel, ("python", "rust"))
                play("retour au serveur d'origine")
                for source, name in ((1, "Rust"), (0, "Python")):
                    duel.bases()
                    share(duel, source)
                    seen = views(duel)
                    print(f"graine {seed} : base de {name} ouverte par les deux : {len(json.dumps(seen))} octets de vues identiques", flush=True)
                    duel.bases()
            except Gap as gap:
                gaps += 1
                print("ÉCART", gap, flush=True)
            finally:
                duel.close()
    print("ÉCARTS :", gaps)
    return 1 if gaps else 0


if __name__ == "__main__":
    sys.exit(main())

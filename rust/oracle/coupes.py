import argparse
import os
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
PKMN = HERE.parents[1]
OUT = PKMN / "_3dstest" / "net_essai"
TARGET = PKMN / "_3dstest" / "rust_target"
GAMES = {"GOLD": "rust", "EMERALD": "python", "POKEMON PL": "rust", "POKEMON W": "rust", "POKEMON B2": "rust"}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--joueurs", default="rust", help="rust, python ou rust,python (lots simultanés)")
    parser.add_argument("--jeux", default=",".join(GAMES))
    parser.add_argument("--cas", default="0,1,2,3,4,5,6")
    parser.add_argument("--pas", default="1")
    parser.add_argument("--bancs", type=int, default=1, help="bancs simultanés ; un banc occupe 4 processus (banc, relais, deux joueurs)")
    parser.add_argument("--nom", default="coupes")
    parser.add_argument("--sonde", action="store_true", help="mesure la machine et la base pendant une attente")
    parser.add_argument("--tenir", action="store_true", help="garde une connexion ouverte sur la base du relais")
    options = parser.parse_args()
    env = dict(os.environ, PYTHONIOENCODING="utf-8", CARGO_TARGET_DIR=str(TARGET / "net"),
               PKLAB_RELAY_BIN=str(TARGET / "relay_check" / "debug" / "pklab-relay.exe"))
    env.update({"PKLAB_SONDE": "1", "PKLAB_RELAY_SUIVI": "1"} if options.sonde else {}, **({"PKLAB_TENIR": "1"} if options.tenir else {}))
    if "PKLAB_RELAY_DIAG" in os.environ:
        env["PKLAB_RELAY_BIN"] = os.environ["PKLAB_RELAY_DIAG"]
    env.setdefault("PKLAB_NET_BIN", str(OUT / "pilote_coupures.exe"))
    jobs = []
    for players in options.joueurs.split(","):
        for game in options.jeux.split(","):
            relay = "python" if players == "python" else GAMES[game]
            log = OUT / f"{options.nom}_{players}_{game.replace(' ', '_')}.txt"
            command = [sys.executable, "-B", "net_trade_cut.py", "--jeux", game, "--relais", relay,
                       "--joueurs", players, "--cas", options.cas, "--pas", options.pas]
            jobs.append((log, command))

    def run(job):
        with job[0].open("wb") as out:
            return subprocess.run(job[1], cwd=HERE, env=env, stdout=out, stderr=subprocess.STDOUT,
                                  creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)).returncode

    begin = time.monotonic()
    with ThreadPoolExecutor(options.bancs) as pool:
        codes = list(pool.map(run, jobs))
    for (log, _), code in zip(jobs, codes):
        print(f"== {log.name}, code {code}")
        print(log.read_text("utf-8", "replace"))
    print(f"{len(jobs)} bancs, {time.monotonic() - begin:.0f} s")
    return any(codes)


if __name__ == "__main__":
    sys.exit(main())

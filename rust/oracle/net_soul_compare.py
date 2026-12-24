import argparse
import json
import random
import sys
import tempfile
from pathlib import Path

from net_banc import Driver, PKMN

AREAS = ["starter", "t1", "t2", "t6", "z1", "z42", "m7", "m1234"]
LABELS = {"starter": "Starter", "t1": "Équipe 1", "t2": "Équipe 2", "t6": "Équipe 6", "z1": "Route 1", "z42": "Forêt {who} de Jade", "m7": "Grotte", "m1234": "Oubli"}
MONS = [1, 4, 7, 25, 144, 150, 249, 385, 493, 494, 638, 700, 807, 129, 130]


def state(rng, players):
    ready = rng.sample(players, rng.choice([0, 1, 2, 2, 3, 3]))
    pairs = []
    for area in rng.sample(AREAS, rng.randrange(6)):
        members = {player: {"species": rng.choice(MONS), "status": rng.choice(["alive", "alive", "dead", "miss"])}
                   for player in rng.sample(players, rng.randrange(1, 4))}
        pair = {"area": area, "label": LABELS[area], "players": members, "status": rng.choice(["lost", "lost", "linked", "waiting"])}
        if rng.random() < 0.7:
            pair["roster"] = rng.sample(players, rng.randrange(1, 4))
        pairs.append(pair)
    out = {"ready": ready, "planned": rng.random() < 0.5, "started": rng.random() < 0.8, "pairs": pairs,
           "rules": {key: rng.random() < 0.6 for key in ("types", "dupes", "legend")}}
    if rng.random() < 0.6:
        out["buried"] = rng.sample(AREAS, rng.randrange(3))
    return out


def entry(rng, area=None):
    area = area or rng.choice(AREAS + [f"z{number}" for number in range(100, 140)])
    return {"area": area, "label": LABELS.get(area, "Zone"), "species": rng.choice(MONS), "status": rng.choice(["alive", "dead", "miss"])}


def script(rng, players):
    party = [rng.choice(MONS) for _ in range(rng.randrange(7))]
    report = {"encounters": [entry(rng, area) for area in {entry(rng)["area"]: 0 for _ in range(rng.choice([0, 2, 5, 40]))}],
              "starters": [{"id": "a", "species": rng.choice(MONS)}], "starter": rng.choice([None, 25])}
    if rng.random() < 0.7:
        report.update(faint=rng.choice([[], ["x", "b", "x"]]), teamFree=rng.randrange(7),
                      party=[{"id": str(at), "species": mon, "used": at % 2 == 0} for at, mon in enumerate(party)])
    if rng.random() < 0.08:
        report = {"encounters": [], "starters": [], "starter": None}
    choice = {"refused": rng.choice(["coop_soul_starter", "coop_soul_team"])} if rng.random() < 0.2 else None
    edit = rng.choice([None, entry(rng), {"refused": "coop_soul_fix"}])
    answer = {"refused": "unavailable"} if rng.random() < 0.06 else state(rng, players)
    return {"me": "A", "party": party, "report": report, "choice": choice, "edit": edit, "answer": answer}


def coop(rng, players):
    out = {"members": {player: {"nickname": f"Joueur {player}"} for player in rng.sample(players, 2)},
           "soulReady": rng.sample(players, rng.choice([0, 1, 2, 3])), "soulPlanned": rng.random() < 0.4, "soulStarted": rng.random() < 0.5}
    if rng.random() < 0.5:
        out["soulRules"] = {"types": rng.random() < 0.5, "legend": rng.random() < 0.5}
    if rng.random() < 0.3:
        out["members"]["A"] = {"nickname": ""}
    return out


def action(rng, players):
    if rng.random() < 0.6:
        return "pulse", {"coop": coop(rng, players), "rush": rng.random() < 0.85}
    name = rng.choice(["state", "join", "leave", "starter", "team", "team", "fix", "fix"])
    starter = rng.choice(["a", None, 5]) if name == "starter" else None
    data = None
    if name == "team":
        data = rng.choice([{"team": "auto"}, {"team": ["a", "b"]}, {"team": "all"}, {}, None])
    if name == "fix":
        data = rng.choice([None, {"area": rng.choice([*AREAS, "t7", "z1234", "m", "z²", 4, None]), "kind": rng.choice(["bury", "mon", "dead", "clear", None]),
                                  "identity": rng.choice(["a", None]), "label": rng.choice(["Grotte", 7, None])}])
    return "menu", {"action": name, "starter": starter, "data": data}


def tidy(answer):
    answer["notices"].sort(key=lambda notice: (notice["peer"], notice["body"]))
    return answer


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--parties", type=int, default=150)
    parser.add_argument("--tours", type=int, default=40)
    options = parser.parse_args()
    players = ["A", "B", "C", "D"]
    gaps, kinds = 0, {}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        env = {"PKLAB_SOCIAL_CONFIG": str(Path(folder) / "aucun.json"), "PKLAB_SOCIAL_RELAY": "http://127.0.0.1:9"}
        drivers = [Driver("python", env), Driver("rust", env)]
        for party in range(options.parties):
            rng = random.Random(f"soul {party}")
            for driver in drivers:
                driver("soul_new", id=0, session="S", data=str(PKMN / "data"), lang=("fr", "en", "es")[party % 3], alone=True)
            for turn in range(options.tours):
                op, call = action(rng, players) if turn < options.tours - 2 else ("close", {}) if turn == options.tours - 2 else action(rng, players)
                call = {**call, "script": script(rng, players)}
                found = [tidy(driver("soul_" + op, id=0, **call)) for driver in drivers]
                kind = next(key for key in ("ok", "refused", "error") if key in found[0])
                label = f"{op} {kind}"
                kinds[label] = kinds.get(label, 0) + 1
                kinds["avis"] = kinds.get("avis", 0) + len(found[0]["notices"])
                if found[0] != found[1]:
                    gaps += 1
                    if gaps <= 5:
                        print("ÉCART", party, turn, op, json.dumps(call, ensure_ascii=False)[:1500], *(json.dumps(side, ensure_ascii=False)[:1500] for side in found), sep="\n  ", flush=True)
                    break
        for driver in drivers:
            driver.close()
    print(kinds)
    print(f"ÉCARTS : {gaps} sur {options.parties} parties de {options.tours} tours")
    return bool(gaps)


if __name__ == "__main__":
    sys.exit(main())

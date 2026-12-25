import argparse
import base64
import json
import os
import random
import sys
import tempfile
import time
from pathlib import Path

import save_samples
from save_ops import SE
from net_banc import Broken, Driver, PKMN, Refused

import coop_trade_any as any_trades
import coop_trade_files as files_trades
import save_fixtures

GAMES = {"g2_C": "CRYSTAL", "g2_GS": "GOLD", "g3_FRLG": "FIRERED", "g3_RS": "RUBY", "g3_E": "EMERALD", "g4_DP": "POKEMON D",
         "g4_PT": "POKEMON PL", "g4_HGSS": "POKEMON SS", "g5_BW": "POKEMON W", "g5_B2W2": "POKEMON B2", "g6_XY": "POKEMON Y",
         "g6_ORAS": "POKEMON AS", "g7_SM": "POKEMON M", "g7_USUM": "POKEMON US"}
ROMS = {"GOLD": "banc/roms/or.gbc", "FIRERED": "banc/roms/rf.gba", "RUBY": "banc/roms/ru.gba", "EMERALD": "banc/roms/em.gba",
        "POKEMON D": "exe2m/ds_walk/dp.nds", "POKEMON PL": "exe2m/ds_walk/pt.nds", "POKEMON SS": "exe2m/ds_walk/ss.nds",
        "POKEMON W": "exe2m/ds_walk/bw.nds", "POKEMON B2": "exe2m/ds_walk/b2.nds"}
EVOLVING = {2: [(61, 82), (64, 0), (64, 112), (95, 143), (93, 0), (123, 143), (75, 112), (137, 172)],
            3: [(64, 195), (61, 187), (366, 192), (366, 193), (349, 0), (117, 201), (67, 0), (95, 199)],
            4: [(64, 229), (64, 0), (112, 321), (125, 322), (233, 324), (356, 325), (93, 229), (95, 233), (366, 226)],
            5: [(64, 229), (64, 0), (588, 0), (616, 0), (588, 229), (616, 229), (525, 0), (533, 229), (366, 227), (112, 321)],
            6: [(64, 0), (588, 0), (616, 0), (708, 0), (710, 229), (682, 647), (684, 646), (95, 233)],
            7: [(64, 0), (588, 0), (616, 229), (708, 0), (710, 0), (682, 647), (112, 321), (75, 0)]}

ADDED = ("clock", "layout", "game_session", "rewound")


def plain(name, data):
    try:
        record = json.loads(data) if name.suffix == ".json" else None
    except ValueError:
        record = None
    if not isinstance(record, dict):
        return data
    return json.dumps({key: value for key, value in record.items() if key not in ADDED}, sort_keys=True)


class Both:
    def __init__(self, folder):
        self.folder = Path(folder)
        env = {"PKLAB_SOCIAL_CONFIG": str(self.folder / "aucun.json"), "PKLAB_SOCIAL_RELAY": "http://127.0.0.1:9"}
        self.drivers = [Driver("python", env), Driver("rust", env)]
        self.compared = self.refused = self.accepted = 0
        self.gaps = []
        self.reasons = {}
        for driver in self.drivers:
            driver("new", id=0, res=str(PKMN))
            driver("trades", id=0, folder=str(self.folder), res=str(PKMN))

    def files(self):
        return {path.relative_to(self.folder): path for path in self.folder.rglob("*")
                if path.is_file() and path.suffix not in (".gba", ".gbc", ".nds")}

    def dump(self):
        return {name: (path.read_bytes(), path.stat().st_mtime_ns) for name, path in self.files().items()}

    def restore(self, wanted):
        for name, path in self.files().items():
            if name not in wanted:
                path.unlink()
        for name, (data, when) in wanted.items():
            path = self.folder / name
            path.parent.mkdir(exist_ok=True)
            if not path.exists() or path.read_bytes() != data:
                path.write_bytes(data)
            os.utime(path, ns=(when, when))

    @staticmethod
    def ask(driver, op, call):
        try:
            return "ok", driver(op, id=0, **call)
        except Refused as error:
            return "refusé", str(error)
        except Broken:
            return "erreur", None

    def __call__(self, op, **call):
        before = self.dump()
        found = []
        for driver in self.drivers:
            self.restore(before)
            answer = self.ask(driver, "trade_" + op, call)
            found.append((answer, {name: plain(name, data) for name, (data, _) in self.dump().items()}))
        self.compared += 1
        if found[0] != found[1]:
            different = [str(name) for name in {*found[0][1], *found[1][1]} if found[0][1].get(name) != found[1][1].get(name)]
            texts = [{name: str(side[1].get(Path(name), "absent"))[:900] for name in different if name.endswith("json")}
                     for side in found]
            self.gaps.append((op, {k: str(v)[:200] for k, v in call.items()}, str(found[0][0])[:500], str(found[1][0])[:500], different, texts))
            if len(self.gaps) <= 8:
                print("ÉCART", *self.gaps[-1], sep="\n   ", flush=True)
        kind, answer = found[0][0]
        self.accepted += kind == "ok"
        self.refused += kind != "ok"
        if kind != "ok":
            self.reasons[answer or "erreur"] = self.reasons.get(answer or "erreur", 0) + 1
        return kind, answer

    def close(self):
        for driver in self.drivers:
            driver.close()


def crafted(rng, raw, game):
    save = any_trades.open_save(raw, game)
    species, item = rng.choice(EVOLVING[save.gen])
    SE.create_mon(save, ("party", 1), species, rng.randrange(5, 90), rng.randrange(25), rng.random() < 0.2, [33])
    if item:
        SE.edit_mon(save, ("party", 1), {"item": item})
    raw = SE.save_bytes(save, raw)
    return raw, any_trades.selected(any_trades.open_save(raw, game), {"kind": "pokemon", "slot": "p:1"})


def selection(rng, stock):
    kind = rng.choice(["money", "item", "pokemon", "pokemon", "pokemon"])
    if kind == "money":
        return {"kind": "money", "count": rng.choice([1, max(1, stock["money"] // 2), stock["money"], stock["money"] + 1, 0, -5, "3", True])}
    if kind == "item":
        if stock["items"] and rng.random() < 0.8:
            entry = rng.choice(stock["items"])
            return {"kind": "item", "item": entry["item"], "count": rng.choice([1, entry["count"], entry["count"] + 1, 99, 100])}
        return {"kind": "item", "item": rng.choice([1, 13, 1000, 1001, 0, None]), "count": rng.choice([1, 5, None])}
    if stock["pokemon"] and rng.random() < 0.85:
        return {"kind": "pokemon", "slot": rng.choice(stock["pokemon"])["slot"]}
    return {"kind": "pokemon", "slot": rng.choice(["p:0", "p:5", "p:6", "b:3:3", "b:6:6", "b:31:29", "b:32:0", "b:0:30", "b:01:1", "", None, 4])}


def incoming(rng, gen, offers):
    kind = rng.choice(["money", "item", "pokemon", "pokemon", "pokemon", None])
    if kind == "money":
        return {"kind": "money", "count": rng.choice([1, 500, 999_999, 9_999_999])}
    if kind == "item":
        return {"kind": "item", "item": rng.choice([1, 13, 14, 18, 19, 4, 149, 330, 1000, rng.randrange(1, 900)]), "count": rng.choice([1, 5, 99])}
    if kind is None:
        return None
    offer = dict(rng.choice(offers))
    if rng.random() < 0.12:
        raw = bytearray(base64.b64decode(offer["raw"]))
        if rng.random() < 0.3:
            raw += bytes(4)
        else:
            raw[rng.randrange(len(raw))] ^= 1 << rng.randrange(8)
        offer["raw"] = base64.b64encode(raw).decode()
    return offer


def swaps(both, samples, count, rng):
    path = both.folder / "essai.sav"
    evolved = 0
    for name, game in GAMES.items():
        base = samples[name][0]
        gen = any_trades.open_save(base, game).gen
        offers = [crafted(rng, base, game)[1] for _ in range(12)]
        for other, other_game in GAMES.items():
            if other.startswith(f"g{gen}"):
                save = any_trades.open_save(samples[other][0], other_game)
                for mon in any_trades.inventory(save)["pokemon"][:12]:
                    try:
                        offers.append(any_trades.selected(save, {"kind": "pokemon", "slot": mon["slot"]}))
                    except any_trades.SocialError:
                        pass
        start = both.accepted
        for turn in range(count):
            raw = crafted(rng, base, game)[0] if turn % 3 else base
            path.write_bytes(raw)
            if turn % 10 == 0:
                both("inventory", save=str(path), game=game, live=turn % 20 == 0)
            stock = any_trades.inventory(any_trades.open_save(raw, game))
            sent = selection(rng, stock) if rng.random() < 0.85 else None
            got = incoming(rng, gen, offers)
            rom = str(PKMN / "_3dstest" / ROMS[game]) if game in ROMS and turn % 4 == 0 else None
            kind, answer = both("swap", save=str(path), game=game, selection=sent, incoming=got, rom=rom, live=rng.random() < 0.3)
            evolved += kind == "ok" and bool(answer["result"])
            if got and turn % 5 == 0:
                both("describe", offer=got, gen=gen, game=game)
            if got and "raw" in got and turn % 3 == 0:
                raw = bytearray(base64.b64decode(got["raw"]))
                if rng.random() < 0.5:
                    raw[rng.randrange(len(raw))] ^= 1 << rng.randrange(8)
                answers = [Both.ask(driver, "trade_decode", {"gen": gen, "raw": raw.hex()}) for driver in both.drivers]
                texts = [answer[1] and json.loads(answer[1]) for answer in answers]
                both.compared += 1
                if texts[0] != texts[1]:
                    both.gaps.append(("decode", gen, raw.hex()))
                    print("ÉCART decode", gen, texts, flush=True)
        print(f"{name} : {count} échanges, {both.accepted - start} opérations acceptées, {evolved} évolutions en tout, {len(both.gaps)} écarts", flush=True)


def state_of(revision, mine, theirs, phase="open"):
    offers = {key: value for key, value in (("m", mine), ("p", theirs)) if value}
    return {"id": "0" * 32, "phase": phase, "revision": revision, "me": "m", "offers": offers, "ready": [], "done": []}


def seal(raw, game):
    if game not in ("POKEMON B2", "POKEMON W2"):
        return bytes(raw)
    raw = bytearray(raw)
    save_fixtures.gen5_seal(raw, "B2W2")
    size = SE.GEN5_BLOCKS["B2W2"]["backup"]
    raw[size:2 * size] = raw[:size]
    return bytes(raw)


def lives(both, samples, count, rng):
    trade = "0" * 32
    done = 0
    for name, game in GAMES.items():
        bw2 = game == "POKEMON B2"
        if game in ROMS:
            source = PKMN / "_3dstest" / ROMS[game]
            rom = both.folder / f"jeu{source.suffix}"
            os.link(source, rom)
        else:
            rom = both.folder / "absent.bin"
        path = rom.with_suffix(".sav")
        ram = both.folder / "ram.bin"
        pool = [crafted(rng, samples[name][0], game)[1] for _ in range(6)]
        for turn in range(count if not bw2 else max(6, count // 3)):
            live = turn % 2 == 0
            for old in both.files().values():
                old.unlink()
            raw = crafted(rng, samples[name][0], game)[0]
            path.write_bytes(raw)
            ram.write_bytes(raw)
            old = time.time_ns() - 10**10
            os.utime(path, ns=(old, old))
            if bw2:
                save = files_trades._sv(raw)
                stock = files_trades.inventory(save)
                both("inventory", save=str(path), bw2=True)
            else:
                stock = any_trades.inventory(any_trades.open_save(raw, game), live)
            sent = selection(rng, stock) if rng.random() < 0.8 else None
            common = {"trade": trade, "bw2": bw2, "live": live}
            where = {} if bw2 else {"save": str(path)}
            kind, offer = both("select", rom=str(rom), game=game, selection=sent, **where, **common)
            if kind != "ok":
                continue
            got = incoming(rng, SE.open_save_bytes(raw, game).gen, pool)
            if bw2 and got:
                both("describe", offer=got, bw2=True)
            state = state_of(3, offer, got)
            if rng.random() < 0.1:
                state["offers"]["m"] = {"kind": "money", "count": 7}
            kind, _ = both("prepare", state=state, **common)
            both("prepare", state=dict(state, revision=rng.choice([3, 4])), **common)
            both("pending", save=str(path))
            if kind != "ok":
                continue
            state["phase"] = "committed"
            if live and bw2:
                both("story_apply", trade=trade, token="jeton")
                both("saved", trade=trade, token="jeton")
                fate = rng.choice(["sauvé", "relancé", "autre", "disque"])
                if fate == "disque":
                    both("apply", trade=trade)
                    both("saved", trade=trade, token="autre")
                    continue
                path.write_bytes(raw if fate == "relancé" else seal(ram.read_bytes(), game) if fate == "sauvé" else samples[name][0])
                both("saved", trade=trade, token=rng.choice(["jeton", "autre"]))
                both("apply", trade=trade)
            elif live:
                both("apply", state=state, trade=trade, live=True)
                both("saved", trade=trade, live=True)
                fate = rng.choice(["sauvé", "sauvé", "relancé", "ancien", "autre"])
                if fate == "relancé":
                    ram.write_bytes(raw)
                    both("apply", state=state, trade=trade, live=True)
                after = {"ancien": raw, "autre": samples[name][0]}.get(fate, ram.read_bytes())
                path.write_bytes(after)
                _, found = both("saved", trade=trade, live=True)
                proof = found and found["proof"]
                for decision in ("confirm", "waive"):
                    data = {"decision": decision, "proof": proof or "x", "session": "s", "peer": "p", "trade": trade, "revision": 3}
                    both("resolve", trade=trade, state=dict(state, id=trade), data=data)
                    both("resolve", trade=trade, state=dict(state, id=trade), data=dict(data, revision=9))
                done += bool(found and found["saved"])
            else:
                if rng.random() < 0.2:
                    path.write_bytes(samples[name][0])
                if rng.random() < 0.1:
                    (both.folder / "coop-trades" / f"{trade}.new").write_bytes(b"abime")
                both("apply", trade=trade)
                both("apply", trade=trade)
            both("finish", trade=trade)
        for old in both.files().values():
            old.unlink()
        if game in ROMS:
            rom.unlink()
        print(f"{name} : cycles complets, {done} sauvegardes en jeu reconnues, {both.compared} opérations, {len(both.gaps)} écarts", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--echanges", type=int, default=60)
    parser.add_argument("--cycles", type=int, default=30)
    parser.add_argument("--graine", default="PKLab")
    options = parser.parse_args()
    rng = random.Random(options.graine)
    samples = save_samples.samples()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        both = Both(folder)
        swaps(both, samples, options.echanges, rng)
        lives(both, samples, options.cycles, rng)
        both.close()
    print("refus :", dict(sorted(both.reasons.items())))
    print(f"ÉCARTS : {len(both.gaps)} sur {both.compared} opérations ({both.accepted} acceptées, {both.refused} refusées)")
    return bool(both.gaps)


if __name__ == "__main__":
    sys.exit(main())

import argparse
import collections
import json
import os
import random
import shutil
import sqlite3
import sys
import tempfile
import time
from pathlib import Path

import save_samples
from save_ops import SE
from net_banc import Front, PKMN, Probe, Refused
from net_play import Player, friends
from net_trade_compare import GAMES, ROMS, crafted, seal
from relay_banc import Relay

import coop_trade_any as any_trades
import net_sceau

OTHER = ["rust"]
MOBILE = [False]
SONDE = os.environ.get("PKLAB_SONDE") == "1"
TENIR = os.environ.get("PKLAB_TENIR") == "1"
PAIRS = [("rust", "rust"), ("rust", "python"), ("python", "rust")]
SAMPLE = {game: name for name, game in GAMES.items()}


def contents(raw, game):
    save = any_trades.open_save(raw, game)
    mons = collections.Counter(str(any_trades._member_identity(save.gen, mon)) for _, mon in any_trades._members(save))
    items = {}
    for pocket in SE.bag(save):
        for item, count in pocket["items"]:
            items[item] = items.get(item, 0) + count
    return mons, items, any_trades._money(save)


def played(raw, game, seconds):
    save = any_trades.open_save(raw, game)
    if save.gen == 2:
        save.raw[save.at("time") + 3] = seconds
    elif save.gen == 3:
        at = save.sections[0][0]
        raw = bytearray(raw)
        raw[at + 0x11] = seconds
        data = bytes(raw[at:at + SE.GEN3_SECTION_DATA[0]])
        raw[at + 0xFF6:at + 0xFF8] = SE._g3_checksum(data).to_bytes(2, "little")
        return bytes(raw)
    elif save.gen == 4:
        save.raw[save.blocks["general"] + SE.GEN4_LAYOUT[save.family]["trainer"] + 0x25] = seconds
        SE._gen4_fix_block(save, "general")
    else:
        return raw
    return seal(SE.save_bytes(save, raw), game)


def moved(state, offer, identity, sign):
    mons, items, money = state[0].copy(), dict(state[1]), state[2]
    if offer["kind"] == "pokemon":
        mons[identity] += sign
        mons = +mons
    elif offer["kind"] == "item":
        items[offer["item"]] = items.get(offer["item"], 0) + sign * offer["count"]
        items = {item: count for item, count in items.items() if count}
    else:
        money += sign * offer["count"]
    return mons, items, money


class Dead(Exception):
    pass


class Side:
    def __init__(self, player, game):
        self.player = player
        self.game = game
        self.place = self.player.folder
        source = PKMN / "_3dstest" / ROMS[game]
        self.rom = self.place / f"jeu{source.suffix}"
        os.link(source, self.rom)
        self.save, self.ram = self.rom.with_suffix(".sav"), self.place / "ram.bin"
        self.journal = self.place / "coop-trades"
        self.token = 0
        self.deaths = 0
        self.trades()

    def trades(self):
        self.player("trades", folder=str(self.place), res=str(PKMN))

    def revive(self, kind):
        process = self.player.driver.process
        assert process.wait(5) == 87, "".join(self.player.driver.errors)[-2000:]
        self.player.start(kind)
        self.trades()

    def become(self, kind):
        if self.player.kind != kind:
            self.player.switch(kind)
            self.trades()

    def console(self, mode):
        state = {}
        if mode != "disque":
            state = {"busy": True, "game": self.game, "shift": 64 * self.token if MOBILE[0] else 0}
            if self.game == "POKEMON B2":
                state.update(story=str(self.rom), token=f"jeton{self.token}")
        (self.place / "console.json").write_text(json.dumps(state), "utf-8")

    def reset(self, raw, mode):
        if self.journal.exists():
            for file in self.journal.iterdir():
                file.unlink()
        self.write(raw, 60)
        self.ram.write_bytes(raw)
        self.token += 1
        self.console(mode)

    def write(self, raw, age=0):
        self.save.write_bytes(raw)
        if age:
            when = time.time_ns() - age * 10**9
            os.utime(self.save, ns=(when, when))

    def game_saves(self):
        raw = bytearray(self.ram.read_bytes())
        net_sceau.close(raw, self.save.read_bytes(), self.game)
        self.write(seal(bytes(raw), self.game))

    def restart_game(self, mode):
        self.ram.write_bytes(self.save.read_bytes())
        self.token += 1
        self.console(mode)

    def __call__(self, action, **data):
        try:
            return self.player("trade_menu", data={"action": "trade_" + action, "rom": str(self.rom), "game": self.game, **data})
        except AssertionError:
            raise Dead from None
        except BrokenPipeError:
            raise Dead from None


class Room:
    orphans = 0
    waits = []

    def __init__(self, folder, relay_kind, game):
        self.folder = folder
        self.relay = Relay(relay_kind, folder / "relais.db")
        self.front = Front(self.relay)
        self.probe = Probe(folder, self.front) if SONDE else None
        self.held = sqlite3.connect(folder / "relais.db") if TENIR else None
        if self.held:
            self.held.execute("SELECT COUNT(*) FROM profiles").fetchone()
        self.game = game
        self.sides = [Side(Player(OTHER[0], folder, name, self.front.url), game) for name in ("Alice", "Bob")]
        a, b = self.sides
        friends(a.player, b.player)
        host = {"rom_path": str(a.rom), "game": game}
        self.session = a.player("coop", action="coop_create", args={**host, "peer": b.player.me, "nonce": "4" * 32})["session"]["id"]
        b.player("coop", action="coop_join", args={"session": self.session, "rom_path": str(b.rom), "game": game})
        self.fill()

    def fill(self):
        game = self.game
        rng = random.Random(game)
        base = save_samples.samples()[SAMPLE[game]][0]
        self.saves = [seal(crafted(rng, base, game)[0], game) for _ in self.sides]
        other = any_trades.open_save(self.saves[1], game)
        for slot in range(len([mon for mon in other.party() if mon])):
            SE.create_mon(other, ("party", slot), rng.choice([1, 4, 7, 64, 93]), 20 + slot, slot, False, [33])
        self.saves[1] = SE.save_bytes(other, self.saves[1])
        for at, raw in enumerate(self.saves):
            save = any_trades.open_save(raw, game)
            SE.set_money(save, 5000 + at)
            self.saves[at] = seal(SE.save_bytes(save, raw), game)

    def peer(self, side):
        return self.sides[1 - self.sides.index(side)].player.me

    def ask(self, side, action, **data):
        for turn in range(4):
            begin = time.monotonic()
            try:
                return side(action, session=self.session, peer=self.peer(side), **data)
            except Refused as error:
                if str(error) != "unavailable" or turn == 3:
                    raise
                Room.waits.append(time.monotonic() - begin)
                print("  passage :", self.front.told(begin), flush=True)
                print("  machine :", self.probe.since(begin) if self.probe else "sans sonde", flush=True)
                print(f"relais sans réponse : {action}, {side.player.kind}, {Room.waits[-1]:.1f} s, nouvel essai", flush=True)
                self.check()
                row = self.row()
                journal = side.journal / f"{row['id']}.json"
                ready = journal.exists() and json.loads(journal.read_text("utf-8")).get("prepared")
                if action == "prepare" and ready or action == "cancel" and row["phase"] == "cancelled":
                    action = "state"

    def row(self):
        with sqlite3.connect(self.folder / "relais.db", timeout=20) as db:
            db.row_factory = sqlite3.Row
            row = db.execute("SELECT * FROM coop_trades ORDER BY ordinal DESC LIMIT 1").fetchone()
        db.close()
        return row

    def forget(self):
        with sqlite3.connect(self.folder / "relais.db", timeout=20) as db:
            db.execute("UPDATE coop_trades SET created = 0")
        db.close()

    def audit(self, before, after, prepared):
        row = self.row()
        done = json.loads(row["done"])
        for side, old, new in zip(self.sides, before, after):
            found = contents(side.save.read_bytes(), self.game)
            assert found in (old, new), ("disque ni avant ni après", side.player.name)
            if side.player.me in done:
                assert found == new, ("« terminé » annoncé sans preuve sur le disque", side.player.name)
            journal = side.journal / f"{row['id']}.json"
            if row["phase"] in ("committed", "done") and side in prepared and side.player.me not in done:
                assert journal.exists(), ("journal effacé avant la fin", side.player.name)
                json.loads(journal.read_text("utf-8"))
            if found == new and new != old:
                assert row["phase"] in ("committed", "done"), "échange écrit sans accord des deux joueurs"

    def full(self, mode, offers):
        gifts = [bool(offer) and offer["kind"] == "pokemon" for offer in offers]
        if mode == "disque" or self.game == "POKEMON B2" or sum(gifts) != 1:
            return None
        at = gifts.index(False)
        party = any_trades.open_save(self.saves[at], self.game).party()
        return at if sum(bool(mon) for mon in party) == 6 else None

    def welcome(self, mode, offers):
        saves, at = list(self.saves), self.full(mode, offers)
        if at is not None:
            save = any_trades.open_save(saves[at], self.game)
            SE.remove_mon(save, ("party", 5))
            saves[at] = seal(SE.save_bytes(save, saves[at]), self.game)
        return saves

    def turned_away(self, mode, offers, kind):
        at = self.full(mode, offers)
        self.forget()
        self.check = lambda: None
        for side, raw in zip(self.sides, self.saves):
            side.become(kind)
            side.reset(raw, mode)
        giver, taker = self.sides[1 - at], self.sides[at]
        self.ask(giver, "begin")
        self.ask(giver, "offer", selection=offers[1 - at])
        if offers[at]:
            self.ask(taker, "offer", selection=offers[at])
        self.ask(giver, "prepare")
        try:
            self.ask(taker, "prepare")
            raise AssertionError("équipe pleine acceptée")
        except Refused as error:
            assert str(error) == "coop_trade_no_space", str(error)
        self.ask(giver, "cancel")
        for side, raw in zip(self.sides, self.saves):
            self.ask(side, "state")
            assert side.save.read_bytes() == raw and side.ram.read_bytes() == raw, ("refus qui modifie la partie", side.player.name)
        assert self.row()["phase"] == "cancelled" and not any(self.left(side) for side in self.sides)
        print(f"{self.game}, {mode}, Pokémon pour une équipe pleine, joueurs {kind} : refusé, sauvegardes et mémoire intactes", flush=True)

    def play(self, mode, offers, kinds, cut, fate, victim=0, cancel=False):
        free = shutil.disk_usage(self.folder).free
        if free < 10 << 30:
            print(f"ARRÊT : {free / 1e9:.1f} Go libres, banc non concluant", flush=True)
            sys.exit(3)
        self.forget()
        hurt = self.sides[victim]
        saves = self.welcome(mode, offers)
        for side, raw in zip(self.sides, saves):
            side.become(OTHER[0])
            side.reset(played(raw, self.game, 10) if MOBILE[0] else raw, mode)
            if MOBILE[0]:
                side.ram.write_bytes(played(raw, self.game, 40))
        hurt.become(kinds[0])
        given = [None, None]
        self.check = lambda: None
        self.ask(self.sides[0], "begin")
        for at, (side, offer) in enumerate(zip(self.sides, offers)):
            if offer:
                view = self.ask(side, "offer", selection=offer)
                assert side.player.me in view["trade"]["offers"]
                save = any_trades.open_save(side.save.read_bytes(), self.game)
                chosen = dict(any_trades._members(save))[offer["slot"]] if offer["kind"] == "pokemon" else None
                given[at] = str(any_trades._member_identity(save.gen, chosen)) if chosen else None
        before = [contents(raw, self.game) for raw in saves]
        after = list(before)
        if not cancel:
            for at, offer in enumerate(offers):
                if offer:
                    after[at] = moved(after[at], offer, given[at], -1)
                    after[1 - at] = moved(after[1 - at], offer, given[at], 1)
        if mode != "disque":
            hurt_order = self.sides
        else:
            hurt_order = [hurt, self.sides[1 - victim]]
        prepared = set()
        self.check = lambda: self.audit(before, after, prepared)
        hurt.player("cut", after=cut)
        died = False

        def act(side, action):
            nonlocal died
            while True:
                try:
                    found = self.ask(side, action)
                    if action == "prepare":
                        prepared.add(side)
                    return found
                except Dead:
                    assert side is hurt and not died, "mort inattendue"
                    died = True
                    side.revive(kinds[1])
                    side.deaths += 1
                    if (side.journal / f"{self.row()['id']}.json").exists():
                        record = json.loads((side.journal / f"{self.row()['id']}.json").read_text("utf-8"))
                        if record.get("prepared"):
                            prepared.add(side)
                    self.audit(before, after, prepared)
                    if mode != "disque" and fate in ("relancé", "seul"):
                        side.restart_game(mode)
                    if side in prepared and action == "prepare":
                        action = "state"
                    elif action == "cancel" and self.row()["phase"] == "cancelled":
                        action = "state"

        if cancel:
            act(hurt, "prepare")
            self.audit(before, after, prepared)
            act(hurt, "cancel")
            view = self.ask(self.sides[1 - victim], "state")
            assert view["trade"]["phase"] == "cancelled"
            act(hurt, "state")
        else:
            for side in hurt_order:
                act(side, "prepare")
                self.audit(before, after, prepared)
            for turn in range(14):
                waiting = False
                for side in self.sides:
                    view = act(side, "state")["trade"]
                    self.audit(before, after, prepared)
                    if view.get("savePending") or view.get("liveApplied"):
                        waiting = True
                        if turn == 0 and (fate == "relancé" or fate == "seul" and side is hurt):
                            side.restart_game(mode)
                        else:
                            side.game_saves()
                            self.audit(before, after, prepared)
                if not waiting and self.row()["phase"] == "done" and not any(self.left(side) for side in self.sides):
                    break
        self.audit(before, after, prepared)
        row = self.row()
        assert row["phase"] == ("cancelled" if cancel else "done"), (row["phase"], row["done"])
        assert not any(self.left(side) for side in self.sides), [self.left(side) for side in self.sides]
        for side, new in zip(self.sides, after):
            assert contents(side.save.read_bytes(), self.game) == new, ("contenu final", side.player.name)
        hurt.player("cut", after=-1)
        Room.orphans += sum(file.suffix == ".new" for side in self.sides if side.journal.exists() for file in side.journal.iterdir())
        return died

    @staticmethod
    def left(side):
        files = list(side.journal.iterdir()) if side.journal.exists() else []
        names = {file.name for file in files}
        return [file.name for file in files if file.suffix == ".new" and file.stem + ".json" in names
                or file.suffix == ".json" and json.loads(file.read_text("utf-8")).get("prepared")]

    def close(self):
        for side in self.sides:
            side.player.close()
        self.front.close()
        if self.held:
            self.held.close()
        self.relay.stop()


class Steady(Side):
    def become(self, kind):
        pass


def step(a, b, session, link, folder, front):
    room = Room.__new__(Room)
    room.folder, room.game, room.session = folder, "EMERALD", session
    room.sides = [Steady(player, room.game) for player in (a, b)]
    room.front, room.probe, room.held = front, None, None
    room.fill()
    for mode, offers, fate, cancel in cases(room.game):
        room.play(mode, offers, (a.kind, b.kind), -1, fate, cancel=cancel)


def cases(game):
    mon, other = {"kind": "pokemon", "slot": "p:1"}, {"kind": "pokemon", "slot": "p:0"}
    item = {"kind": "item", "item": 18 if game == "GOLD" else 13, "count": 2}
    yield "disque", (mon, other), "sauvé", False
    yield "disque", (mon, other), "sauvé", True
    yield "disque", (item, other), "sauvé", False
    yield "direct", (mon, other), "sauvé", False
    yield "direct", (mon, other), "relancé", False
    yield "direct", (mon, None), "sauvé", False
    yield "direct", ({"kind": "money", "count": 100}, item), "relancé", False


def mobiles(game):
    mon, other = {"kind": "pokemon", "slot": "p:1"}, {"kind": "pokemon", "slot": "p:0"}
    item = {"kind": "item", "item": 18 if game == "GOLD" else 13, "count": 2}
    for fate in ("relancé", "seul"):
        yield "direct", (mon, other), fate, False
        yield "direct", ({"kind": "money", "count": 100}, item), fate, False
        yield "direct", (mon, None), fate, False
        yield "direct", (item, other), fate, False


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--jeux", default="GOLD,EMERALD,POKEMON PL,POKEMON W,POKEMON B2")
    parser.add_argument("--pas", type=int, default=1)
    parser.add_argument("--relais", default="rust")
    parser.add_argument("--joueurs", default="rust")
    parser.add_argument("--cas", default="0,1,2,3,4,5,6")
    parser.add_argument("--mobile", action="store_true")
    options = parser.parse_args()
    if options.joueurs == "python":
        OTHER[0], PAIRS[:] = "python", [("python", "python")] * 3
    if options.mobile:
        MOBILE[0], PAIRS[:] = True, [("rust", "rust")] * 3
        options.cas = "0,1,2,3,4,5,6,7" if options.cas == "0,1,2,3,4,5,6" else options.cas
    total = deaths = 0
    failures = []
    for game in options.jeux.split(","):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            room = Room(Path(folder), options.relais, game)
            for number, (mode, offers, fate, cancel) in enumerate(mobiles(game) if options.mobile else cases(game)):
                if str(number) not in options.cas.split(","):
                    continue
                if room.full(mode, offers) is not None:
                    for kind in sorted({OTHER[0], "python"}):
                        room.turned_away(mode, offers, kind)
                started = time.monotonic()
                killed, runs, calm, cut = 0, 0, 0, 0
                while calm < 3:
                    kinds = PAIRS[cut // options.pas % 3]
                    label = (game, mode, fate, "annulation" if cancel else "", kinds, cut)
                    try:
                        died = room.play(mode, offers, kinds, cut, fate, victim=cut // options.pas // 3 % 2, cancel=cancel)
                    except Exception as error:
                        died = True
                        failures.append((label, repr(error)))
                        print("ÉCHEC", label, repr(error)[:600], f"{shutil.disk_usage(folder).free / 1e9:.1f} Go libres", flush=True)
                        room.close()
                        if len(failures) > 5:
                            return 1
                        again = Path(folder) / f"reprise{len(failures)}"
                        again.mkdir()
                        room = Room(again, options.relais, game)
                    killed += died
                    runs += 1
                    calm = 0 if died else calm + 1
                    cut += options.pas
                total, deaths = total + runs, deaths + killed
                kinds = " + ".join(offer["kind"] if offer else "rien" for offer in offers)
                print(f"{game}, {mode}, {kinds}, {fate}{', annulation' if cancel else ''} : {killed} coupures sur {runs} échanges, {time.monotonic() - started:.0f} s", flush=True)
            room.close()
    print(f"ÉCHECS : {len(failures)} sur {total} échanges, {deaths} processus tués, {Room.orphans} brouillons orphelins, {len(Room.waits)} requêtes réessayées")
    return bool(failures)


if __name__ == "__main__":
    sys.exit(main())

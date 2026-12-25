import argparse
import json
import shutil
import struct
import sys
import tempfile
import time
from pathlib import Path

from net_banc import Refused
from net_trade_compare import seal
from net_trade_cut import Dead, OTHER, Room, SE, any_trades, contents, moved, net_sceau

HALF = 0xE000
CASH, STOCK = 5000, 5


def numbered(half, count):
    half = bytearray(half)
    for at in range(0, HALF, 0x1000):
        struct.pack_into("<I", half, at + 0xFFC, count)
    return bytes(half)


def rich(raw, game, cash, stock):
    save = any_trades.open_save(raw, game)
    SE.set_money(save, cash)
    SE.set_bag(save, {"items": [(13, stock)]})
    return seal(SE.save_bytes(save, raw), game)


def two_slots(raw, game, stale, now):
    at = any_trades.open_save(raw, game).sections[0][0] // HALF * HALF
    old, new = (rich(raw, game, *values)[at:at + HALF] for values in (stale, now))
    return numbered(old, 1) + numbered(new, 2) + raw[2 * HALF:]


class Blocks(Room):
    def stuck(self, offers, now, kinds, cut, restart):
        if shutil.disk_usage(self.folder).free < 10 << 30:
            print("ARRÊT : moins de 10 Go libres, banc non concluant", flush=True)
            sys.exit(3)
        self.forget()
        hurt, friend = self.sides
        mine = two_slots(self.saves[0], self.game, (CASH, STOCK), now)
        saves = [mine, rich(self.saves[1], self.game, CASH, STOCK)]
        for side, raw in zip(self.sides, saves):
            side.become("python")
            side.reset(raw, "direct")
        ram = bytearray(mine)
        save = any_trades.open_save(mine, self.game)
        assert save.sections[0][0] >= HALF, "l'emplacement récent doit être le second"
        ram[save.sections[0][0] + 0x12] ^= 1
        save = any_trades.open_save(bytes(ram), self.game)
        assert save.sections[0][0] < HALF, "le défaut A ne serait pas reproduit"
        for at in range(HALF, 2 * HALF, 0x1000):
            sid = struct.unpack_from("<H", ram, at + 0xFF4)[0]
            size = SE.GEN3_SECTION_DATA.get(sid, 3968)
            struct.pack_into("<H", ram, at + 0xFF6, SE._g3_checksum(bytes(ram[at:at + size])))
        hurt.ram.write_bytes(ram)
        console = json.loads((hurt.place / "console.json").read_text("utf-8"))
        (hurt.place / "console.json").write_text(json.dumps({**console, "gba": True}), "utf-8")

        self.check = lambda: None
        self.ask(hurt, "begin")
        given = [None, None]
        for at, (side, offer) in enumerate(zip(self.sides, offers)):
            if offer:
                self.ask(side, "offer", selection=offer)
                if offer["kind"] == "pokemon":
                    save = any_trades.open_save(saves[at], self.game)
                    chosen = dict(any_trades._members(save))[offer["slot"]]
                    given[at] = str(any_trades._member_identity(save.gen, chosen))
        before = [contents(raw, self.game) for raw in saves]
        after = list(before)
        for at, offer in enumerate(offers):
            if offer:
                after[at] = moved(after[at], offer, given[at], -1)
                after[1 - at] = moved(after[1 - at], offer, given[at], 1)
        for side in self.sides:
            self.ask(side, "prepare")
        self.ask(hurt, "state")
        journal = hurt.journal / f"{self.row()['id']}.json"
        record = json.loads(journal.read_text("utf-8"))
        assert record["applied"] and record["changes"] == [] and hurt.ram.read_bytes() == bytes(ram), "le Python ne bloque plus"
        self.ask(friend, "state")
        friend.game_saves()
        self.ask(friend, "state")
        assert contents(friend.save.read_bytes(), self.game) == after[1]
        hurt.console("direct")
        hurt.game_saves()

        prepared = set(self.sides)
        hurt.become(kinds[0])
        hurt.player("cut", after=cut)
        died = False
        for turn in range(10):
            try:
                view = self.ask(hurt, "state")["trade"]
            except Dead:
                assert not died, "mort inattendue"
                died = True
                hurt.revive(kinds[1])
                self.audit(before, after, prepared)
                if not json.loads(journal.read_text("utf-8")).get("changes") if journal.exists() else False:
                    hurt.become(kinds[0])
                continue
            self.audit(before, after, prepared)
            held = bytearray(hurt.ram.read_bytes())
            net_sceau.close(held, hurt.save.read_bytes(), self.game)
            held = contents(bytes(held), self.game)
            assert held == after[0], ("mémoire après reprise", held, after[0])
            if self.row()["phase"] == "done" and not self.left(hurt):
                break
            assert view.get("savePending"), view
            if restart:
                restart = False
                hurt.restart_game("direct")
            else:
                hurt.game_saves()
        assert self.row()["phase"] == "done" and not self.left(hurt), (self.row()["phase"], self.left(hurt))
        for side, new in zip(self.sides, after):
            assert contents(side.save.read_bytes(), self.game) == new, side.player.name
        hurt.player("cut", after=-1)
        return died


def cases():
    mon, other = {"kind": "pokemon", "slot": "p:1"}, {"kind": "pokemon", "slot": "p:0"}
    yield "Pokémon contre Pokémon", (mon, other), (CASH, STOCK)
    yield "argent contre Pokémon", ({"kind": "money", "count": 100}, other), (CASH + 700, STOCK)
    yield "2 objets reçus, 2 trouvés depuis", (None, {"kind": "item", "item": 13, "count": 2}), (CASH, STOCK + 2)
    yield "objet contre argent, objet utilisé depuis", (
        {"kind": "item", "item": 13, "count": 1}, {"kind": "money", "count": 500}), (CASH + 200, STOCK - 1)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--jeux", default="EMERALD,FIRERED")
    options = parser.parse_args()
    total = deaths = 0
    failures = []
    for game in options.jeux.split(","):
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            OTHER[0] = "python"
            room = Blocks(Path(folder), "rust", game)
            room.saves = [room.welcome("direct", (None, None))[0], room.saves[1]]
            for side in range(2):
                save = any_trades.open_save(room.saves[side], game)
                party = [mon for mon in save.party() if mon]
                if len(party) == 6:
                    SE.remove_mon(save, ("party", 5))
                    room.saves[side] = seal(SE.save_bytes(save, room.saves[side]), game)
            for label, offers, now in cases():
                started = time.monotonic()
                killed = runs = calm = cut = 0
                while calm < 4:
                    kinds = ("rust", ("rust", "python")[cut % 2])
                    try:
                        died = room.stuck(offers, now, kinds, cut, bool(cut // 2 % 2))
                    except (AssertionError, Refused, Dead) as error:
                        print("ÉCHEC", game, label, kinds, cut, repr(error)[:600], flush=True)
                        failures.append(cut)
                        room.close()
                        if len(failures) > 5:
                            return 1
                        again = Path(folder) / f"reprise{len(failures)}"
                        again.mkdir()
                        saves = room.saves
                        room = Blocks(again, "rust", game)
                        room.saves = saves
                        died = True
                    killed += died
                    runs += 1
                    calm = 0 if died else calm + 1
                    cut += 1
                total, deaths = total + runs, deaths + killed
                print(f"{game}, {label} : {killed} coupures sur {runs} échanges bloqués par Python, {time.monotonic() - started:.0f} s", flush=True)
            room.close()
    print(f"ÉCHECS : {len(failures)} sur {total} échanges bloqués, {deaths} processus tués")
    return bool(failures)


if __name__ == "__main__":
    sys.exit(main())

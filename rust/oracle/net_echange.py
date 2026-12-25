import ast
import base64
import json
import os
import struct
import threading
from pathlib import Path
from types import SimpleNamespace

import bw2_coop_story
import coop_any
import coop_trade_any
import coop_trade_files
import coop_trade_live
import net_sceau
import rom_finder
import save_editor
from bw2_coop_actor import BW2_REVISIONS
from social_relay import SocialError

LEFT = [-1]


def cut(after):
    LEFT[0] = after


def step():
    LEFT[0] -= 1
    if LEFT[0] == -1:
        os._exit(87)


def around(function):
    def run(*args, **kwargs):
        step()
        found = function(*args, **kwargs)
        step()
        return found
    return run


os.fsync, Path.replace, Path.unlink = around(os.fsync), around(Path.replace), around(Path.unlink)
WANTED = {"_coop_trade_resume", "_generic_trade_live", "_coop_trade_resume_live", "_coop_gen", "_coop_identity", "_coop_session_game",
          "_coop_trade_generic", "_coop_trade_menu"}
SOURCE = Path(coop_any.__file__).with_name("app.py")
NODES = [node for node in ast.parse(SOURCE.read_bytes()).body if isinstance(node, ast.FunctionDef) and node.name in WANTED]
assert len(NODES) == len(WANTED)
CODE = compile(ast.Module(body=NODES, type_ignores=[]), str(SOURCE), "exec")


class Sealed(coop_trade_live.LiveSave):
    def __init__(self, raw, memory, disk, game):
        self.saved, self.game = disk, game
        start, regions = 0, []
        for at in [*net_sceau.close(bytearray(raw), disk, game), len(raw)]:
            regions.append((start, at - start, start))
            start = at + 2
        super().__init__(raw, regions, memory.read, memory.write, 0)

    def finish(self, raw):
        net_sceau.close(raw, self.saved, self.game)
        return bytes(raw)


class Memory:
    def __init__(self, path):
        self.path = path

    def load(self):
        return self.path.read_bytes()

    def read(self, address, length):
        return self.load()[address:address + length]

    def write(self, address, data):
        raw = bytearray(self.load())
        raw[address:address + len(data)] = data
        step()
        self.path.write_bytes(raw)
        step()

    def live(self, game=None):
        raw = self.load()
        if game:
            return Sealed(raw, self, self.path.with_name("jeu.sav").read_bytes(), game)
        return coop_trade_live.LiveSave(raw, [(0, len(raw), 0)], self.read, self.write, 0)

    def console(self, text):
        raw = self.load()
        save = save_editor.Gen3Save(raw[:0x20000])
        inside = 0x38 if save.family == "FRLG" else 0x238
        big, small, party = 0x2026000, 0x2024000, 0x2020000
        if text == "livelayout":
            return f"{big:x},{small:x},{party:x},{party + 0x300:x},{inside:x}"
        kind, address, size = text.split(":")
        assert kind == "peek", "le Python bloqué n'écrit rien"
        address, size = int(address, 16), int(size, 16)
        if address >= big:
            page, start = divmod(address - big, 0xF80)
            at = save.sections[page + 1][0] + start
        elif address >= small:
            at = save.sections[0][0] + address - small
        else:
            at = save.sections[1][0] + inside + (-4 if address == party + 0x300 else address - party)
        return raw[at:at + size].hex()


class Story:
    def __init__(self, memory, token, session):
        self.memory, self.trade_token, self.session = memory, token, session

    def trade_snapshot(self):
        return self.memory.load()

    def trade_apply(self, words):
        for offset, _, value in words:
            self.memory.write(offset, struct.pack("<I", value))


class Broker:
    def __init__(self, client):
        self.client = client

    def __getattr__(self, name):
        return getattr(self.client, name)

    def coop_trade(self, *args, **kwargs):
        return around(self.client.coop_trade)(*args, **kwargs)


class Trading:
    def __init__(self, client, folder, res):
        self.folder = Path(folder)
        self.memory = Memory(self.folder / "ram.bin")
        self.files = coop_trade_files.TradeFiles(self.folder / "coop-trades")
        self.any = coop_trade_any.AnyTrades(self.files)
        assert Path(save_editor._data_dir()).resolve() == (Path(res) / "data").resolve(), save_editor._data_dir()

        def live(*known):
            if self.state().get("gba"):
                return coop_trade_live.gb_live(self.memory.console, *known[1:])
            return None if self.state().get("away") else self.memory.live(self.state().get("game"))

        self.space = {
            "SOCIAL": Broker(client), "SocialError": SocialError, "_TRADE_FILES": self.files, "_ANY_TRADES": self.any,
            "_SAVE_LAUNCH_LOCK": threading.RLock(), "BW2_REVISIONS": BW2_REVISIONS, "coop_any": coop_any, "Path": Path, "os": os,
            "rom_finder": rom_finder, "BW2Story": bw2_coop_story.BW2Story, "GAME_FAMILY": coop_trade_any.GAME_FAMILY,
            "COOP_PAUSED_GENS": frozenset({6, 7}), "any_trade_describe": coop_trade_any.describe,
            "any_trade_inventory": coop_trade_any.inventory, "any_trade_save": coop_trade_any.open_save,
            "_trade_save": coop_trade_files._sv, "_trade_inventory": coop_trade_files.inventory,
            "_trade_description": coop_trade_files.describe, "_log_ignored": lambda: None, "_record_save_edit": lambda path: None,
            "_coop_trade_busy": lambda path: self.state().get("busy") is True, "_in_battle": lambda: self.state().get("battle") is True,
            "_path_in_test_library": lambda path: self.state().get("forbidden") is not True,
            "_battery_save_path": lambda engine, rom: os.path.splitext(rom)[0] + ".sav", "_coop_trade_live": self.story,
            "coop_trade_live": SimpleNamespace(ds_live=live, gb_live=live, ctr_live=live), "_mgba_bridge_call": None,
        }
        exec(CODE, self.space)

    def state(self):
        try:
            return json.loads((self.folder / "console.json").read_text("utf-8"))
        except FileNotFoundError:
            return {}

    def story(self, path=None, session=None):
        state = self.state()
        return (state["story"], Story(self.memory, state.get("token", ""), session)) if state.get("story") else None

    def call(self, op, call):
        return getattr(self, "do_" + op)(**call)

    def do_menu(self, data):
        state = self.state()
        game = data.get("game")
        reader = SimpleNamespace(key=state.get("game", game))
        self.space["STATE"] = SimpleNamespace(nds=reader, nds_party_addr=1, ctr=reader, ctr_game_key=state.get("game"))
        self.space["_COOP_HUNT"] = SimpleNamespace(session=state["hunt"]) if state.get("hunt") else None
        return self.space["_coop_trade_menu"](data)

    def do_inventory(self, save, game="", live=False, bw2=False):
        raw = Path(save).read_bytes()
        if bw2:
            return coop_trade_files.inventory(coop_trade_files._sv(raw))
        return coop_trade_any.inventory(coop_trade_any.open_save(raw, game), live)

    def do_describe(self, offer, gen=0, game="", bw2=False):
        if bw2:
            return coop_trade_files.describe(offer)
        return coop_trade_any.describe(gen, offer, coop_trade_any.GAME_FAMILY.get(game))

    def do_decode(self, gen, raw):
        try:
            mon = coop_trade_any._decode(gen, bytes.fromhex(raw))
        except (ValueError, KeyError, IndexError, struct.error):
            return None
        return json.dumps(mon) if mon and not mon.get("bad") else None

    def do_swap(self, save, game, selection=None, incoming=None, rom=None, live=False):
        raw = Path(save).read_bytes()
        save = coop_trade_any.open_save(raw, game)
        offer = coop_trade_any.selected(save, selection, live) if selection is not None else None
        result = coop_trade_any.exchange(save, selection, incoming, rom, live)
        (self.folder / "apres.bin").write_bytes(save_editor.save_bytes(save, raw))
        return {"offer": offer, "result": result}

    def do_select(self, trade, rom, game, selection=None, save=None, live=False, bw2=False):
        if bw2:
            return self.files.select(trade, "s", "p", rom, game, selection, self.memory.load() if live else None)
        return self.any.select(trade, "s", "p", rom, save, game, selection, self.memory.live() if live else None)

    def do_prepare(self, trade, state, live=False, bw2=False):
        record = self.files.get(trade)
        if bw2:
            self.files.prepare(record, state, "m", self.memory.load() if live else None)
        else:
            self.any.prepare(record, state, "m", self.memory.live() if live else None)

    def do_apply(self, trade, state=None, live=False):
        record = self.files.get(trade)
        if live:
            self.any.apply_live(record, state, "m", self.memory.live())
        else:
            self.files.apply(record)

    def do_story_apply(self, trade, token):
        record = self.files.get(trade)
        stamp = Path(record["save"]).stat().st_mtime_ns
        Story(self.memory, token, None).trade_apply(record["words"])
        self.files.applied_live(record, token, stamp)

    def do_saved(self, trade, token="", live=False):
        record = self.files.get(trade)
        if live:
            return {"saved": self.any.saved_live(record), "proof": self.any.disk_proof(record, manual=True)}
        return self.files.saved(record, token)

    def do_resolve(self, trade, state, data):
        self.any.resolve_live(self.files.get(trade), state, data)

    def do_finish(self, trade):
        self.files.finish(self.files.get(trade))

    def do_pending(self, save):
        found = self.files.pending(save)
        return found and found["trade"]


__all__ = ["Trading", "base64", "cut"]

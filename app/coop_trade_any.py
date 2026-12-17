import base64
import hashlib
import os
from pathlib import Path
import re

from coop_trade_files import _atomic
from pokedata import SPECIES
import save_editor as saves
from social_relay import SocialError


MON_SIZES = {2: 73, 3: 80, 4: 136, 5: 136, 6: 232, 7: 232}
BOXES = 32


def _digest(data):
    return hashlib.sha256(data).hexdigest()


def open_save(data, game):
    try:
        save = saves.open_save_bytes(bytes(data), game)
    except (ValueError, KeyError, IndexError) as error:
        raise SocialError("coop_trade_bad_save") from error
    if getattr(save, "problems", None):
        raise SocialError("coop_trade_bad_save")
    return save


def _where(value):
    if not isinstance(value, str) or re.fullmatch(r"(?:p:[0-5]|b:(?:[0-9]|[12]\d|3[01]):(?:[0-9]|[12]\d))", value) is None:
        raise SocialError("invalid")
    source, *numbers = value.split(":")
    return ("party" if source == "p" else "box", *map(int, numbers))


def _members(save):
    mons = []
    for slot, member in enumerate(save.party()):
        if member and not member.get("bad"):
            mons.append((f"p:{slot}", member))
    boxes = save.pc()[0]
    for box, members in enumerate(boxes):
        for slot, member in enumerate(members):
            if member and not member.get("bad"):
                mons.append((f"b:{box}:{slot}", member))
    return mons


def _name(mon):
    species = mon["species"]
    return mon.get("nickname") or (SPECIES.get(species) or (f"#{species}",))[0]


def inventory(save):
    return {"pokemon": [{"slot": slot, "species": mon["species"], "name": _name(mon), "shiny": bool(mon.get("shiny"))}
                        for slot, mon in _members(save) if not mon.get("egg")],
            "items": [], "money": 0}


def _export(save, where):
    try:
        raw = saves.export_mon(save, where)
    except (ValueError, KeyError, IndexError) as error:
        raise SocialError("coop_trade_bad_pokemon") from error
    if not raw or len(raw) != MON_SIZES.get(save.gen):
        raise SocialError("coop_trade_bad_pokemon")
    return bytes(raw)


def selected(save, selection):
    if not isinstance(selection, dict) or selection.get("kind") != "pokemon":
        raise SocialError("coop_trade_pokemon_only")
    where = _where(selection.get("slot"))
    member = dict(_members(save)).get(selection["slot"])
    if member is None or member.get("egg"):
        raise SocialError("coop_trade_bad_pokemon")
    return {"kind": "pokemon", "raw": base64.b64encode(_export(save, where)).decode("ascii")}


def _receive_slot(save):
    party = [mon for mon in save.party() if mon]
    if len(party) < 6:
        return "party", len(party)
    for page, members in enumerate(save.pc()[0]):
        for slot, member in enumerate(members):
            if member is None:
                return "box", page, slot
    raise SocialError("coop_trade_no_space")


def _decoded(save, offer):
    raw = base64.b64decode(offer["raw"], validate=True)
    if len(raw) != MON_SIZES.get(save.gen):
        raise SocialError("coop_trade_bad_pokemon")
    return raw


def exchange(save, selection, incoming):
    outgoing = selection if selection and selection.get("kind") == "pokemon" else None
    received = incoming if incoming and incoming.get("kind") == "pokemon" else None
    if incoming and received is None or selection and outgoing is None:
        raise SocialError("coop_trade_pokemon_only")
    source = _where(outgoing["slot"]) if outgoing else None
    try:
        if received is None:
            if source is None:
                raise SocialError("coop_trade_empty")
            if source[0] == "party":
                others = [mon for index, mon in enumerate(save.party()) if index != source[1] and mon]
                if not any(not mon.get("bad") and not mon.get("egg") for mon in others):
                    raise SocialError("coop_trade_last_pokemon")
            saves.remove_mon(save, source)
            return None
        where = source or _receive_slot(save)
        saves.import_mon(save, where, _decoded(save, received))
        return "-".join(map(str, where))
    except SocialError:
        raise
    except (ValueError, KeyError, IndexError) as error:
        raise SocialError("coop_trade_bad_pokemon") from error


def describe(gen, offer):
    if offer.get("kind") != "pokemon":
        return {"kind": offer.get("kind"), "name": "?"}
    raw = base64.b64decode(offer["raw"], validate=True)
    mon = None
    try:
        if gen == 2:
            import save_gen2
            data, _, _, _ = save_gen2.from_file(raw)
            mon = {"species": data[0], "nickname": None, "shiny": False}
        elif gen in (3, 4, 5):
            stored = saves._box_raw_from_file(type("Save", (), {"gen": gen})(), raw)
            mon = saves.decode_pk3(stored) if gen == 3 else saves.decode_pk45(stored, gen)
        else:
            import save_gen6
            mon = save_gen6.decode(save_gen6.encrypt(save_gen6.from_file(raw, 999, gen)))
    except Exception:
        mon = None
    if not mon or mon.get("bad"):
        return {"kind": "pokemon", "species": 0, "name": "?", "shiny": False}
    return {"kind": "pokemon", "species": mon["species"], "name": _name(mon), "shiny": bool(mon.get("shiny"))}


class AnyTrades:
    def __init__(self, files):
        self.files = files

    def select(self, trade, session, peer, rom, save_path, game, selection):
        path = Path(os.path.realpath(save_path))
        if self.files.pending(path):
            raise SocialError("coop_trade_pending")
        save = open_save(path.read_bytes(), game)
        offer = selected(save, selection) if selection is not None else None
        record = {"trade": trade, "session": session, "peer": peer, "rom": str(rom), "save": str(path),
                  "game": game, "generic": True, "selection": selection, "offer": offer}
        self.files._write(record)
        return offer

    def prepare(self, record, state, me):
        if record.get("prepared"):
            if record["revision"] != state["revision"]:
                raise SocialError("coop_trade_changed")
            return
        path = Path(record["save"])
        current = path.read_bytes()
        save = open_save(current, record["game"])
        selection = record["selection"]
        outgoing = state["offers"].get(me)
        if (selected(save, selection) if selection is not None else None) != outgoing or record["offer"] != outgoing:
            raise SocialError("coop_trade_changed")
        incoming = state["offers"].get(record["peer"])
        if not (outgoing or incoming):
            raise SocialError("coop_trade_empty")
        exchange(save, selection, incoming)
        updated = saves.save_bytes(save, current)
        open_save(updated, record["game"])
        staged = self.files._file(record["trade"]).with_suffix(".new")
        _atomic(staged, updated)
        record.update(before=_digest(current), after=_digest(updated), prepared=True, revision=state["revision"],
                      evolution=None)
        self.files._write(record)


import base64
from functools import lru_cache
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import tempfile

import save_editor as saves
from bw2_coop_rom import verified_bw2_rom
from social_relay import SocialError


POCKETS = {"items": 0, "med": 1, "berries": 3}
EVERSTONE = 229
PAIRED_TRADE = {588: 616, 616: 588}


def _digest(data):
    return hashlib.sha256(data).hexdigest()


def _atomic(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as file:
        temporary = Path(file.name)
        try:
            file.write(data)
            file.flush()
            os.fsync(file.fileno())
        except BaseException:
            file.close()
            temporary.unlink(missing_ok=True)
            raise
    try:
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


def _sv(data):
    if len(data) != 0x80000:
        raise SocialError("coop_trade_bad_save")
    save = saves.Gen5Save(data, "B2W2")
    if save.problems:
        raise SocialError("coop_trade_bad_save")
    return save


def _check_region(save, region):
    start, size, mirror = region
    table, length = saves.GEN5_BLOCKS[save.family]["table"]
    raw = save.raw
    word = lambda address: int.from_bytes(raw[address:address + 2], "little")
    checksum = saves._crc16_ccitt(raw[start:start + size])
    if (checksum != word(start + size + 2) or checksum != word(table + mirror)
            or word(table + length + 0xE) != saves._crc16_ccitt(raw[table:table + length])):
        raise SocialError("coop_trade_bad_save")


def _where(value):
    if not isinstance(value, str) or re.fullmatch(r"(?:p:[0-5]|b:(?:[0-9]|1\d|2[0-3]):(?:[0-9]|[12]\d))", value) is None:
        raise SocialError("invalid")
    source, *numbers = value.split(":")
    return ("party" if source == "p" else "box", *map(int, numbers))


def _valid_mon(raw):
    mon = saves.decode_pk45(raw, 5)
    if not mon or mon.get("bad") or not 1 <= mon["species"] <= 649:
        raise SocialError("coop_trade_bad_pokemon")
    if mon["nature"] > 24 or any(move > 559 for move in mon["moves"]):
        raise SocialError("coop_trade_bad_pokemon")
    return mon


@lru_cache(maxsize=1)
def _names():
    with (Path(saves._data_dir()) / "fiche" / "vg_14.json").open(encoding="utf-8") as file:
        data = json.load(file)
    return data["items"], data["species"]


def _item_name(item):
    return _names()[0].get(str(item), f"#{item}")


def _mon_name(mon):
    return mon["nickname"] or _names()[1].get(str(mon["species"]), {}).get("name", f"#{mon['species']}")


def describe(offer):
    if offer["kind"] == "item":
        return {"kind": "item", "item": offer["item"], "count": offer["count"], "name": _item_name(offer["item"])}
    mon = _valid_mon(base64.b64decode(offer["raw"], validate=True))
    return {"kind": "pokemon", "species": mon["species"], "name": _mon_name(mon), "shiny": mon["shiny"]}


def inventory(save):
    mons = []
    for slot, member in enumerate(save.party()):
        if member and not member.get("bad"):
            mons.append((f"p:{slot}", member))
    boxes, _ = save.pc()
    for box, members in enumerate(boxes):
        for slot, member in enumerate(members):
            if member and not member.get("bad"):
                mons.append((f"b:{box}:{slot}", member))
    items = [{"item": item, "count": count, "name": _item_name(item)} for pocket in saves.bag(save) if pocket["key"] in POCKETS
             for item, count in pocket["items"] if count and saves.item_pockets_default("B2W2").get(item) == POCKETS[pocket["key"]]]
    return {"pokemon": [{"slot": slot, "species": mon["species"], "name": _mon_name(mon), "shiny": mon["shiny"]}
                        for slot, mon in mons], "items": items}


def _bag_entry(save, item):
    code = saves.item_pockets_default("B2W2").get(item)
    for pocket in saves.bag(save):
        if pocket["key"] in POCKETS and pocket["code"] == code:
            return pocket
    raise SocialError("coop_trade_bad_item")


def _selected(save, selection, *, check=True):
    if selection.get("kind") == "pokemon":
        where = _where(selection.get("slot"))
        if where[0] == "party":
            if where[1] >= len(save.party()):
                raise SocialError("coop_trade_bad_pokemon")
            region = saves.GEN5_BLOCKS[save.family]["party"]
        else:
            region = (0x400 + where[1] * 0x1000, 0xFF0, 2 + 2 * where[1])
        if check:
            _check_region(save, region)
        raw = saves.read_mon(save, where)[:136]
        _valid_mon(raw)
        return {"kind": "pokemon", "raw": base64.b64encode(raw).decode("ascii")}
    item, count = selection.get("item"), selection.get("count")
    if selection.get("kind") != "item" or type(item) is not int or type(count) is not int or not 1 <= count <= 99:
        raise SocialError("invalid")
    if check:
        _check_region(save, saves.BAG5_BLOCK["B2W2"])
    current = [qty for value, qty in _bag_entry(save, item)["items"] if value == item]
    if len(current) != 1 or current[0] < count:
        raise SocialError("coop_trade_bad_item")
    return {"kind": "item", "item": item, "count": count}


@lru_cache(maxsize=12)
def _evolution_tables(path, stamp):
    from randomizer import native_evolution_table

    native, limit, _ = native_evolution_table(path, 5, "B2W2")
    evolution = {species: [row for row in native.evolutions(species) if row[0] in (5, 6, 7)]
                 for species in range(1, limit + 1)}
    del native
    names = saves.species_names_raw(path)
    stats = saves.species_table(path)
    return evolution, names, stats


def _evolution_rule(received, sent, rules):
    source, item = received["species"], received["item"]
    if received["egg"] or (item == EVERSTONE and source != 64):
        return None
    for method, param, target in rules:
        if not 0 < target <= 649:
            continue
        if method == 5:
            return target, 0
        if method == 6 and item != EVERSTONE and param == item:
            return target, param
        if (method == 7 and PAIRED_TRADE.get(source) == sent["species"] and item != EVERSTONE
                and sent["item"] != EVERSTONE and not sent["egg"]):
            return target, 0
    return None


def _exchange(save, selection, incoming, table=None, *, evolution=None, sparse=False):
    if incoming["kind"] != selection["kind"]:
        raise SocialError("coop_trade_same_kind")
    if incoming["kind"] == "pokemon":
        where = _where(selection["slot"])
        raw = base64.b64decode(incoming["raw"], validate=True)
        received = _valid_mon(raw)
        sent = _valid_mon(saves.read_mon(save, where)[:136])
        saves.place_mon(save, where, raw, table)
        if evolution:
            rules, names = evolution
            source = received["species"]
            rule = _evolution_rule(received, sent, rules.get(source, ()))
            if rule:
                saves.trade_evolve(save, where, source, rule[0], {}, {source: (rule,)}, table, names)
                evolved = _valid_mon(saves.read_mon(save, where)[:136])
                return {"from": source, "to": rule[0], "name": _mon_name(evolved)}
    elif sparse:
        for offer, sign in ((selection, -1), (incoming, 1)):
            pocket = _bag_entry(save, offer["item"])
            key = pocket["key"]
            _, _, offset, count, _ = next(data for data in saves._pockets(save) if data[0] == key)
            base = saves.BAG5_BLOCK["B2W2"][0] + offset
            entries = tuple(struct.iter_unpack("<HH", save.raw[base:base + count * 4]))
            slot = next((i for i, (item, _) in enumerate(entries) if item == offer["item"]), None)
            old = entries[slot][1] if slot is not None else 0
            qty = old + sign * offer["count"]
            if not 0 <= qty <= 999:
                raise SocialError("coop_trade_bad_item")
            if slot is None:
                slot = next((i for i, (item, _) in enumerate(entries) if not item), None)
            if slot is None:
                raise SocialError("coop_trade_bad_item")
            struct.pack_into("<HH", save.raw, base + slot * 4, offer["item"] if qty else 0, qty)
        saves._gen5_fix(save, *saves.BAG5_BLOCK["B2W2"])
    else:
        changes = {}
        for offer, sign in ((selection, -1), (incoming, 1)):
            pocket = _bag_entry(save, offer["item"])
            entries = changes.setdefault(pocket["key"], dict(pocket["items"]))
            item = offer["item"]
            entries[item] = entries.get(item, 0) + sign * offer["count"]
            if not 0 <= entries[item] <= 999:
                raise SocialError("coop_trade_bad_item")
            if not entries[item]:
                del entries[item]
            if len(entries) > pocket["size"]:
                raise SocialError("coop_trade_bad_item")
        saves.set_bag(save, {key: items.items() for key, items in changes.items()})
def _regions(selection):
    if selection["kind"] == "item":
        return saves.BAG5_BLOCK["B2W2"],
    where = _where(selection["slot"])
    if where[0] == "party":
        return saves.GEN5_BLOCKS["B2W2"]["party"],
    return (0x400 + where[1] * 0x1000, 0xFF0, 2 + 2 * where[1]),


def _word(data, offset):
    return struct.unpack_from("<I", data, offset)[0]


def _live_words(old, new, selection):
    if selection["kind"] == "pokemon":
        where = _where(selection["slot"])
        if where[0] == "party":
            start = 0x18E08 + where[1] * 220
            offsets = (0x18E04, *range(start, start + 220, 4))
        else:
            start = 0x400 + where[1] * 0x1000 + where[2] * 136
            offsets = range(start, start + 136, 4)
    else:
        start, size, _ = saves.BAG5_BLOCK["B2W2"]
        offsets = (off for off in range(start, start + size, 4) if _word(old, off) != _word(new, off))
    return [(offset, _word(old, offset), _word(new, offset)) for offset in offsets]


def _matches(data, words, index):
    return all(_word(data, cell[0]) == cell[index] for cell in words)


def _mirror(save):
    size = saves.GEN5_BLOCKS[save.family]["backup"]
    save.raw[size:2 * size] = save.raw[:size]


class TradeFiles:
    def __init__(self, directory):
        self.directory = Path(directory)

    def _file(self, trade):
        if not isinstance(trade, str) or re.fullmatch(r"[a-f0-9]{32}", trade) is None:
            raise SocialError("invalid")
        return self.directory / (trade + ".json")

    def get(self, trade):
        try:
            return json.loads(self._file(trade).read_text(encoding="utf-8"))
        except FileNotFoundError:
            return None

    def _write(self, record):
        _atomic(self._file(record["trade"]), json.dumps(record).encode())

    def pending(self, path):
        normalized = os.path.normcase(os.path.realpath(path))
        for file in self.directory.glob("*.json"):
            record = json.loads(file.read_text(encoding="utf-8"))
            if record.get("prepared") and os.path.normcase(record["save"]) == normalized:
                return record
        return None

    def select(self, trade, session, peer, rom, game, selection, live=None):
        revision = verified_bw2_rom(rom)
        if revision is None or revision.game != game:
            raise SocialError("coop_incompatible_rom")
        path = Path(rom).resolve().with_suffix(".sav")
        if self.pending(path):
            raise SocialError("coop_trade_pending")
        offer = _selected(_sv(live if live is not None else path.read_bytes()), selection, check=live is None)
        record = {"trade": trade, "session": session, "peer": peer, "rom": str(rom), "save": str(path),
                  "selection": selection, "offer": offer}
        self._write(record)
        return offer

    def prepare(self, record, state, me, live=None):
        if record.get("prepared"):
            if record["revision"] != state["revision"]:
                raise SocialError("coop_trade_changed")
            return
        path = Path(record["save"])
        if self.pending(path):
            raise SocialError("coop_trade_pending")
        current = path.read_bytes()
        working = current if live is None else live
        save = _sv(working)
        selection = record["selection"]
        if _selected(save, selection, check=live is None) != state["offers"][me] or record["offer"] != state["offers"][me]:
            raise SocialError("coop_trade_changed")
        incoming = state["offers"][record["peer"]]
        evolution = None
        stats = None
        if incoming["kind"] == "pokemon":
            rom = record["rom"]
            rules, names, stats = _evolution_tables(rom, os.stat(rom).st_mtime_ns)
            evolution = rules, names
        result = _exchange(save, selection, incoming, stats, evolution=evolution, sparse=live is not None)
        if live is None:
            _mirror(save)
            _atomic(self._file(record["trade"]).with_suffix(".new"), save.raw)
            record.update(before=_digest(current), after=_digest(save.raw))
        else:
            words = _live_words(working, save.raw, selection)
            if not _matches(current, words, 1):
                raise SocialError("coop_trade_live_save")
            record["words"] = words
        record.update(prepared=True, revision=state["revision"], evolution=result)
        self._write(record)

    def applied_live(self, record, token, stamp):
        record.update(live_token=token, live_stamp=stamp)
        self._write(record)

    def saved(self, record, token):
        path = Path(record["save"])
        current = path.read_bytes()
        save = _sv(current)
        for region in _regions(record["selection"]):
            _check_region(save, region)
        words = record["words"]
        return (_matches(current, words, 2)
                or (record.get("live_token") == token and path.stat().st_mtime_ns > record["live_stamp"]
                    and not _matches(current, words, 1)))

    def _apply_patches(self, record, path, current):
        words = record["words"]
        save = _sv(current)
        for region in _regions(record["selection"]):
            _check_region(save, region)
        if _matches(current, words, 2):
            return
        if not _matches(current, words, 1):
            raise SocialError("coop_trade_save_changed")
        for offset, _, value in words:
            struct.pack_into("<I", save.raw, offset, value)
        for region in _regions(record["selection"]):
            saves._gen5_fix(save, *region)
        _mirror(save)
        _atomic(self._file(record["trade"]).with_suffix(".backup"), current)
        if path.read_bytes() != current:
            raise SocialError("coop_trade_save_changed")
        _atomic(path, save.raw)

    def apply(self, record):
        path = Path(record["save"])
        current = path.read_bytes()
        if "words" in record:
            self._apply_patches(record, path, current)
            return
        if _digest(current) == record["after"]:
            return
        if _digest(current) != record["before"]:
            raise SocialError("coop_trade_save_changed")
        staged = self._file(record["trade"]).with_suffix(".new")
        updated = staged.read_bytes()
        if _digest(updated) != record["after"]:
            raise SocialError("coop_trade_bad_save")
        _atomic(self._file(record["trade"]).with_suffix(".backup"), current)
        if _digest(path.read_bytes()) != record["before"]:
            raise SocialError("coop_trade_save_changed")
        _atomic(path, updated)

    def finish(self, record):
        file = self._file(record["trade"])
        file.unlink(missing_ok=True)
        file.with_suffix(".new").unlink(missing_ok=True)

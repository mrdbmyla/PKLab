import base64
from functools import lru_cache
import hashlib
import json
import os
from pathlib import Path
import re
import struct

from coop_trade_files import _atomic
from pokedata import SPECIES
import save_editor as saves
from social_relay import SocialError


MON_SIZES = {2: 73, 3: 80, 4: 136, 5: 136, 6: 232, 7: 232}
TRADE_POCKETS = frozenset({"items", "med", "berries", "balls", "battle"})
EVERSTONE = {2: 112, 3: 195}
PAIRED_TRADE = {588: 616, 616: 588}
MONEY_CAP = {2: 999_999, 3: 999_999, 4: 999_999}
VERSION_GROUP = {2: 4, 3: 6, 4: 9, 5: 14}
GAME_FAMILY = {"POKEMON X": "XY", "POKEMON Y": "XY", "POKEMON OR": "ORAS", "POKEMON AS": "ORAS",
               "POKEMON S": "SM", "POKEMON M": "SM", "POKEMON US": "USUM", "POKEMON UM": "USUM"}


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


def _version_group(gen, family):
    if gen == 6:
        return 15 if family == "XY" else 16
    if gen == 7:
        return 17 if family == "SM" else 18
    return VERSION_GROUP[gen]


@lru_cache(maxsize=8)
def _item_names(group):
    with (Path(saves._data_dir()) / "fiche" / f"vg_{group}.json").open(encoding="utf-8") as file:
        return json.load(file)["items"]


def item_name(gen, family, item):
    try:
        return _item_names(_version_group(gen, family)).get(str(item), f"#{item}")
    except (OSError, ValueError, KeyError):
        return f"#{item}"


def _money(save):
    return int(save.trainer().get("money") or 0)


def _money_cap(save):
    return MONEY_CAP.get(save.gen, 9_999_999)


def _item_cap(save):
    return 99 if save.gen in (2, 3) else 999


def _trade_pockets(save):
    return [pocket for pocket in saves.bag(save) if pocket["key"] in TRADE_POCKETS]


def inventory(save, party_only=False):
    family = saves.save_family(save)
    items = [{"item": item, "count": count, "name": item_name(save.gen, family, item)}
             for pocket in _trade_pockets(save) for item, count in pocket["items"] if item and count > 0]
    return {"pokemon": [{"slot": slot, "species": mon["species"], "name": _name(mon), "shiny": bool(mon.get("shiny"))}
                        for slot, mon in _members(save) if not mon.get("egg") and (not party_only or slot.startswith("p:"))],
            "items": items, "money": _money(save)}


def _export(save, where):
    try:
        raw = saves.export_mon(save, where)
    except (ValueError, KeyError, IndexError) as error:
        raise SocialError("coop_trade_bad_pokemon") from error
    if not raw or len(raw) != MON_SIZES.get(save.gen):
        raise SocialError("coop_trade_bad_pokemon")
    return bytes(raw)


def selected(save, selection, party_only=False):
    if not isinstance(selection, dict):
        raise SocialError("invalid")
    kind = selection.get("kind")
    if kind == "money":
        count = selection.get("count")
        if type(count) is not int or not 1 <= count <= min(_money(save), 9_999_999):
            raise SocialError("coop_trade_bad_money")
        return {"kind": "money", "count": count}
    if kind == "item":
        item, count = selection.get("item"), selection.get("count")
        if type(item) is not int or type(count) is not int or not 1 <= item <= 1000 or not 1 <= count <= 99:
            raise SocialError("invalid")
        held = [qty for pocket in _trade_pockets(save) for value, qty in pocket["items"] if value == item]
        if len(held) != 1 or held[0] < count:
            raise SocialError("coop_trade_bad_item")
        return {"kind": "item", "item": item, "count": count}
    if kind != "pokemon":
        raise SocialError("invalid")
    where = _where(selection.get("slot"))
    if party_only and where[0] != "party":
        raise SocialError("coop_trade_bad_pokemon")
    member = dict(_members(save)).get(selection["slot"])
    if member is None or member.get("egg"):
        raise SocialError("coop_trade_bad_pokemon")
    return {"kind": "pokemon", "raw": base64.b64encode(_export(save, where)).decode("ascii")}


def _receive_slot(save, party_only=False):
    party = [mon for mon in save.party() if mon]
    if len(party) < 6:
        return "party", len(party)
    if party_only:
        raise SocialError("coop_trade_no_space")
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


@lru_cache(maxsize=8)
def _rom_tables(rom, stamp, gen, family, pocket_family):
    try:
        pockets = saves.item_pockets(rom) if rom else None
    except Exception:
        pockets = None
    try:
        rules = saves.trade_evolution_rules(rom, stamp, gen, family) if rom else None
    except Exception:
        rules = None
    if rules is None:
        rules = saves.trade_evolution_rules(None, None, gen, family)
    try:
        table = saves.species_table(rom) if rom else None
    except Exception:
        table = None
    return pockets or saves.item_pockets_default(pocket_family), rules, table or saves.base_table(gen)


def tables(save, rom):
    stamp = None
    if rom:
        try:
            stamp = os.stat(rom).st_mtime_ns
        except OSError:
            rom = None
    return _rom_tables(rom, stamp, save.gen, save.family, saves.save_family(save))


def _decode(gen, raw):
    if gen == 2:
        import save_gen2
        data, ot, nick, egg = save_gen2.from_file(raw)
        return save_gen2.decode(data, ot, nick, egg)
    if gen in (3, 4, 5):
        stored = saves._box_raw_from_file(type("Save", (), {"gen": gen})(), raw)
        return saves.decode_pk3(stored) if gen == 3 else saves.decode_pk45(stored, gen)
    import save_gen6
    return save_gen6.decode(save_gen6.encrypt(save_gen6.from_file(raw, 999, gen)))


def _evolution(gen, received, sent, rules):
    if not received or received.get("bad") or received.get("egg"):
        return None
    source, held = received["species"], received.get("item") or 0
    everstone = EVERSTONE.get(gen, 229)
    if held == everstone:
        return None
    for target, item in rules.get(source, ()):
        if item and item != held:
            continue
        if source in PAIRED_TRADE:
            if (sent is None or sent.get("egg") or PAIRED_TRADE[source] != sent["species"]
                    or (sent.get("item") or 0) == everstone):
                continue
        return target, item
    return None


def _items(save, offers, pockets):
    cap = _item_cap(save)
    bag = {pocket["key"]: pocket for pocket in _trade_pockets(save)}
    changes = {}
    for offer, sign in offers:
        item = offer["item"]
        pocket = next((row for row in bag.values() if any(value == item for value, _ in row["items"])), None)
        if pocket is None:
            code = pockets.get(item)
            pocket = next((row for row in bag.values() if code is not None and row["code"] == code), None)
        if pocket is None or sign < 0 and not any(value == item for value, _ in pocket["items"]):
            raise SocialError("coop_trade_bad_item")
        entries = changes.setdefault(pocket["key"], dict(pocket["items"]))
        entries[item] = entries.get(item, 0) + sign * offer["count"]
        if not 0 <= entries[item] <= cap:
            raise SocialError("coop_trade_bad_item")
        if not entries[item]:
            del entries[item]
        if len(entries) > pocket["size"]:
            raise SocialError("coop_trade_bad_item")
    saves.set_bag(save, {key: list(items.items()) for key, items in changes.items()})


def _pokemon(save, outgoing, received, rules, table, party_only=False):
    source = _where(outgoing["slot"]) if outgoing else None
    sent = None
    if source is not None:
        try:
            sent = _decode(save.gen, _export(save, source))
        except Exception:
            sent = None
    if received is None:
        if source[0] == "party":
            others = [mon for index, mon in enumerate(save.party()) if index != source[1] and mon]
            if not any(not mon.get("bad") and not mon.get("egg") for mon in others):
                raise SocialError("coop_trade_last_pokemon")
        saves.remove_mon(save, source)
        return None
    raw = _decoded(save, received)
    try:
        incoming = _decode(save.gen, raw)
    except Exception as error:
        raise SocialError("coop_trade_bad_pokemon") from error
    if not incoming or incoming.get("bad"):
        raise SocialError("coop_trade_bad_pokemon")
    where = source or _receive_slot(save, party_only)
    saves.import_mon(save, where, raw)
    rule = _evolution(save.gen, incoming, sent, rules)
    if rule is None:
        return None
    species = incoming["species"]
    try:
        saves.trade_evolve(save, where, species, rule[0], {}, {species: (rule,)}, table)
    except (ValueError, KeyError, IndexError):
        return None
    evolved = dict(_members(save)).get(":".join(["p" if where[0] == "party" else "b", *map(str, where[1:])]))
    name = _name(evolved) if evolved else _name({"species": rule[0]})
    return {"from": species, "to": rule[0], "name": name}


def exchange(save, selection, incoming, rom=None, party_only=False):
    outgoing = selection or {}
    received = incoming or {}
    if not outgoing and not received:
        raise SocialError("coop_trade_empty")
    pockets, rules, table = tables(save, rom)
    send_kind, receive_kind = outgoing.get("kind"), received.get("kind")
    result = None
    try:
        if "money" in (send_kind, receive_kind):
            balance = _money(save)
            balance -= outgoing["count"] if send_kind == "money" else 0
            balance += received["count"] if receive_kind == "money" else 0
            if not 0 <= balance <= _money_cap(save):
                raise SocialError("coop_trade_bad_money")
            saves.set_money(save, balance)
        if "item" in (send_kind, receive_kind):
            _items(save, [(offer, sign) for offer, sign in ((outgoing, -1), (received, 1)) if offer.get("kind") == "item"],
                   pockets)
        if "pokemon" in (send_kind, receive_kind):
            result = _pokemon(save, outgoing if send_kind == "pokemon" else None,
                              received if receive_kind == "pokemon" else None, rules, table, party_only)
    except SocialError:
        raise
    except (ValueError, KeyError, IndexError, struct.error) as error:
        raise SocialError("coop_trade_bad_pokemon") from error
    return result


def describe(gen, offer, family=None):
    if offer.get("kind") == "money":
        return {"kind": "money", "count": offer["count"], "name": f"{offer['count']:,}".replace(",", " ") + " ₽"}
    if offer.get("kind") == "item":
        return {"kind": "item", "item": offer["item"], "count": offer["count"],
                "name": item_name(gen, family or {6: "XY", 7: "USUM"}.get(gen), offer["item"])}
    try:
        mon = _decode(gen, base64.b64decode(offer["raw"], validate=True))
    except Exception:
        mon = None
    if not mon or mon.get("bad"):
        return {"kind": "pokemon", "species": 0, "name": "?", "shiny": False}
    return {"kind": "pokemon", "species": mon["species"], "name": _name(mon), "shiny": bool(mon.get("shiny"))}


def _identity(gen, offer):
    if not offer or offer.get("kind") != "pokemon":
        return offer
    return _raw_identity(gen, base64.b64decode(offer["raw"]))


def _member_identity(gen, mon):
    if gen == 2:
        return mon["tid"], mon["ot"], tuple(mon["ivs"])
    return mon["tid"], mon["sid"], mon["ec" if gen >= 6 else "pid"]


def _raw_identity(gen, raw):
    return _member_identity(gen, _decode(gen, raw))


def _same_offer(gen, first, second):
    try:
        if first and second and first["kind"] == second["kind"] == "pokemon":
            a, b = (_decode(gen, base64.b64decode(offer["raw"])) for offer in (first, second))
            return a["species"] == b["species"] and _member_identity(gen, a) == _member_identity(gen, b)
        return _identity(gen, first) == _identity(gen, second)
    except Exception:
        return first == second


def _item_count(save, item):
    return sum(qty for pocket in _trade_pockets(save) for value, qty in pocket["items"] if value == item)


def _live_result(save, outgoing, incoming):
    expected = {"gen": save.gen}
    if incoming and outgoing and incoming["kind"] in ("item", "money") and (
            incoming["kind"] != outgoing["kind"] or incoming.get("item") != outgoing.get("item")):
        expected["credit"] = incoming
    for direction, offer in (("sent", outgoing), ("received", incoming)):
        if not offer:
            continue
        if offer["kind"] == "money":
            expected["money"] = _money(save)
        elif offer["kind"] == "item":
            item = offer["item"]
            expected.setdefault("items", {})[str(item)] = _item_count(save, item)
        else:
            expected[direction] = offer
    if "sent" in expected or "received" in expected:
        expected["counts"] = _live_counts(save, expected)
        if "received" in expected and not expected["counts"][1]:
            raise SocialError("coop_trade_bad_pokemon")
    return expected


def _live_counts(save, expected):
    sent = _identity(save.gen, expected.get("sent"))
    received = _identity(save.gen, expected.get("received"))
    counts = [0, 0]
    for _, member in _members(save):
        if member.get("egg"):
            continue
        identity = _member_identity(save.gen, member)
        counts[0] += identity == sent
        counts[1] += identity == received
    return counts


def _matches_live(save, expected):
    if save.gen != expected["gen"]:
        return False
    credit = expected.get("credit", {})
    if "money" in expected and _money(save) != expected["money"]:
        if credit.get("kind") != "money" or _money(save) <= expected["money"] - credit["count"]:
            return False
    for item, count in expected.get("items", {}).items():
        actual = _item_count(save, int(item))
        if actual != count and (credit.get("item") != int(item) or actual <= count - credit["count"]):
            return False
    if "sent" in expected or "received" in expected:
        return _live_counts(save, expected) == expected.get("counts")
    return "money" in expected or bool(expected.get("items"))


class AnyTrades:
    def __init__(self, files):
        self.files = files

    def select(self, trade, session, peer, rom, save_path, game, selection, live=None):
        path = Path(os.path.realpath(save_path))
        if self.files.pending(path):
            raise SocialError("coop_trade_pending")
        save = open_save(live.snapshot() if live is not None else path.read_bytes(), game)
        offer = selected(save, selection, live is not None) if selection is not None else None
        record = {"trade": trade, "session": session, "peer": peer, "rom": str(rom), "save": str(path),
                  "game": game, "generic": True, "selection": selection, "offer": offer, "live": live is not None}
        self.files._write(record)
        return offer

    def _live_exchange(self, record, state, me, live):
        current = live.snapshot()
        save = open_save(current, record["game"])
        selection = record["selection"]
        outgoing = state["offers"].get(me)
        now = selected(save, selection, True) if selection is not None else None
        if not _same_offer(save.gen, now, outgoing) or not _same_offer(save.gen, record["offer"], outgoing):
            raise SocialError("coop_trade_changed")
        incoming = state["offers"].get(record["peer"])
        if not (outgoing or incoming):
            raise SocialError("coop_trade_empty")
        result = exchange(save, selection, incoming, record.get("rom"), party_only=True)
        updated = saves.save_bytes(save, current)
        expected = _live_result(save, outgoing, incoming)
        expected["ram_before"] = _digest(current)
        return result, live.changes(current, updated), expected

    def prepare(self, record, state, me, live=None):
        if record.get("prepared"):
            if record["revision"] != state["revision"]:
                raise SocialError("coop_trade_changed")
            return
        if record.get("live"):
            if live is None:
                raise SocialError("coop_trade_live_field")
            result, _, _ = self._live_exchange(record, state, me, live)
            record.update(prepared=True, revision=state["revision"], evolution=result)
            self.files._write(record)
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
        result = exchange(save, selection, incoming, record.get("rom"))
        updated = saves.save_bytes(save, current)
        open_save(updated, record["game"])
        staged = self.files._file(record["trade"]).with_suffix(".new")
        _atomic(staged, updated)
        record.update(before=_digest(current), after=_digest(updated), prepared=True, revision=state["revision"],
                      evolution=result)
        self.files._write(record)

    def apply_live(self, record, state, me, live):
        pending = record.get("changes")
        if record.get("applied") and not pending:
            return
        if pending:
            changes = [(address, bytes.fromhex(before), bytes.fromhex(after)) for address, before, after in pending]
            remaining = []
            for address, before, after in changes:
                current = live.read(address, len(after))
                if current == before:
                    remaining.append((address, before, after))
                elif record.get("applied"):
                    return
                elif current != after:
                    raise SocialError("coop_trade_changed")
            if record.get("applied"):
                expected = record.get("expected") or {}
                if "counts" in expected:
                    _, fresh, result = self._live_exchange(record, state, me, live)
                    if fresh != changes or result["counts"] != expected["counts"]:
                        return
                elif expected.get("ram_before") != _digest(live.snapshot()):
                    return
                live.apply(remaining)
                return
            if remaining:
                live.apply(remaining)
            record["applied"] = True
            self.files._write(record)
            return
        result, changes, expected = self._live_exchange(record, state, me, live)
        record["expected"] = expected
        path = Path(record["save"])
        record["live_stamp"] = path.stat().st_mtime_ns
        record["disk_before"] = _digest(path.read_bytes())
        record["changes"] = [(address, before.hex(), after.hex()) for address, before, after in changes]
        self.files._write(record)
        live.apply(changes)
        record.update(applied=True, evolution=result or record.get("evolution"))
        self.files._write(record)

    def disk_proof(self, record, *, manual=False):
        if not record.get("applied"):
            return None
        if not manual and (not record.get("expected") or "live_stamp" not in record):
            return None
        try:
            with open(record["save"], "r+b") as stream:
                if "live_stamp" not in record:
                    record.update(live_stamp=os.fstat(stream.fileno()).st_mtime_ns, disk_before=_digest(stream.read()))
                    self.files._write(record)
                    return None
                if os.fstat(stream.fileno()).st_mtime_ns <= record.get("live_stamp", -1):
                    return None
                current = stream.read()
                digest = _digest(current)
                if digest == record.get("disk_before"):
                    return None
                save = open_save(current, record["game"])
                if not manual and not _matches_live(save, record["expected"]):
                    return None
                os.fsync(stream.fileno())
                return digest
        except (OSError, SocialError, ValueError, KeyError, IndexError, struct.error):
            return None

    def saved_live(self, record):
        return bool(self.disk_proof(record))

    def resolve_live(self, record, state, data):
        if (not record or not record.get("live") or not record.get("prepared") or not record.get("applied")
                or state["phase"] not in ("committed", "done") or data.get("decision") not in ("confirm", "waive")
                or data.get("session") != record["session"] or data.get("peer") != record["peer"]
                or not data.get("trade") == state["id"] == record["trade"]
                or not data.get("revision") == state["revision"] == record["revision"]
                or data["decision"] == "waive" and (record.get("offer") or state["offers"].get(state["me"]))
                or not data.get("proof") or data["proof"] != self.disk_proof(record, manual=True)):
            raise SocialError("coop_trade_changed")
        expected = record.get("expected") or {}
        if data["decision"] == "confirm" and "counts" in expected:
            try:
                current = Path(record["save"]).read_bytes()
                if _digest(current) != data["proof"]:
                    raise SocialError("coop_trade_changed")
                sent, received = _live_counts(open_save(current, record["game"]), expected)
            except (OSError, ValueError, KeyError, IndexError, struct.error) as error:
                raise SocialError("coop_trade_changed") from error
            if sent > expected["counts"][0] or received < expected["counts"][1]:
                raise SocialError("coop_trade_not_saved")
        record["resolution"] = {"decision": data["decision"], "proof": data["proof"]}
        self.files._write(record)

import hashlib
import json
import os
import threading
import time

from engine import status_key

CAPTURE_WINDOW = 180
BATTLE_GAP = 4
MAX_EVENTS = 60
MAX_BATTLES = 30
MAX_LOG = 240


def _key(rom_path):
    return hashlib.sha1(os.path.normcase(os.path.abspath(rom_path)).encode("utf-8")).hexdigest()[:16]


def _ident(mon):
    pid = mon.get("pid")
    if pid is not None:
        return f"p{pid}"
    ivs = mon.get("ivs") or {}
    if ivs:
        return "d" + ",".join(str(ivs.get(k, "")) for k in ("hp", "atk", "def", "spa", "spd", "spe"))
    return f"s{mon.get('species')}:{mon.get('hpMax')}"


def mon_key(m):
    return _ident(m) if m.get("pid") is not None else f"{_ident(m)}:{m.get('species')}"


def _blank(rom_path):
    return {"rom": rom_path, "play": 0, "encounters": 0, "trainers": 0, "captures": 0, "shiny": 0, "kos": 0,
            "events": [], "seen": [], "areas": [], "nuzlocke": False, "routes": {}, "battles": [], "updated": 0}


class Tracker:
    def __init__(self, base_dir, name_of):
        self.dir = os.path.join(base_dir, "journal")
        self.name_of = name_of
        self.lock = threading.Lock()
        self.rom = None
        self.load_failed = None
        self.data = None
        self.dirty = False
        self.last_save = 0.0
        self.last_tick = None
        self.session_seeded = False
        self.battle = None
        self.last_battle = None
        self.hp = {}
        self.ko_pending = {}
        self.soul_revived = set()
        self.game = None
        self.soul_session = None
        self.soul_party = {}
        self.soul_rules = {}
        self.soul_zone = self.soul_label = self.soul_field_since = None

    def path(self, rom_path):
        return os.path.join(self.dir, _key(rom_path) + ".json")

    def load(self, rom_path):
        path = self.path(rom_path)
        try:
            with open(path, encoding="utf-8") as f:
                d = json.load(f)
        except FileNotFoundError:
            return _blank(rom_path)
        except ValueError:
            d = None
        if isinstance(d, dict):
            return {**_blank(rom_path), **d}
        stem, number = os.path.splitext(path)[0], 0
        while True:
            backup = f"{stem}.{number}.corrompu" if number else stem + ".corrompu"
            if not os.path.exists(backup):
                try:
                    os.rename(path, backup)
                    break
                except FileExistsError:
                    pass
            number += 1
        return _blank(rom_path)

    def _store(self, rom_path, data):
        os.makedirs(self.dir, exist_ok=True)
        p = self.path(rom_path)
        with open(p + ".tmp", "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False)
            f.flush()
            os.fsync(f.fileno())
        os.replace(p + ".tmp", p)

    def save(self, force=False):
        if self.data is None or not self.dirty:
            return
        now = time.time()
        if not force and now - self.last_save < 10:
            return
        try:
            self.data["updated"] = int(now)
            self._store(self.rom, self.data)
            self.dirty = False
            self.last_save = now
        except OSError:
            pass

    def _switch(self, rom_path):
        if rom_path == self.rom:
            return
        self.save(force=True)
        self.data = self.load(rom_path) if rom_path else None
        self.rom = rom_path
        self.last_tick = None
        self.session_seeded = False
        self.battle = None
        self.last_battle = None
        self.hp = {}
        self.ko_pending = {}
        self.soul_revived = set()
        self.soul_session = None
        self.soul_party = {}
        self.soul_rules = {}
        self.soul_zone = self.soul_label = self.soul_field_since = None

    def _event(self, kind, **kw):
        ev = {"t": int(time.time()), "k": kind, **kw}
        self.data["events"] = (self.data["events"] + [ev])[-MAX_EVENTS:]
        self.dirty = True

    def _name(self, species):
        try:
            return self.name_of(species) or f"#{species}"
        except Exception:
            return f"#{species}"

    def update(self, rom_path, entries, player_entries, battle_type, area, game=None, foes=None, trainer=None,
               visible=None, *, soul_zone=None, soul_label=None, soul_field=False, box_source=None):
        with self.lock:
            try:
                self._switch(rom_path)
            except OSError:
                if self.load_failed == rom_path:
                    return
                self.load_failed = rom_path
                raise
            self.load_failed = None
            self.soul_zone, self.soul_label = soul_zone, soul_label
            if game:
                self.game = game
            if self.data is None:
                return
            now = time.time()
            if not (self.soul_session and soul_field and not battle_type):
                self.soul_field_since = None
            elif self.soul_field_since is None:
                self.soul_field_since = now
            d = self.data
            if self.last_tick is not None:
                d["play"] += min(now - self.last_tick, 10)
                self.dirty = True
            self.last_tick = now
            if area and area not in d["areas"]:
                d["areas"].append(area)
                if self.session_seeded:
                    self._event("area", area=area)
            party = [pe["mon"] for pe in player_entries]
            self.soul_party = {_ident(m): m["species"] for m in party
                               if m.get("pid") is not None and (m.get("hpCur") or 0) > 0}
            if not party:
                self.save()
                return
            if not self.session_seeded:
                for m in party:
                    i = _ident(m)
                    if i not in d["seen"]:
                        d["seen"].append(i)
                    self.hp[i] = m.get("hpCur") or 0
                self.session_seeded = True
                self.dirty = True
                self.save()
                return
            self._battles(entries, battle_type, area, now)
            rec = self.battle.get("rec") if self.battle else None
            if trainer and rec and self.battle["type"] == "trainer" and rec.get("tr") != trainer:
                rec["tr"] = {"name": trainer.get("name") or "", "cls": trainer.get("cls") or ""}
                self.dirty = True
            try:
                if not (self.battle and self.battle["type"] == "trainer" and battle_type == "wild"):
                    self._log(entries, party, now, foes, visible)
            except Exception:
                pass
            if self.battle is None:
                self._late_levels(party, now)
            self._party(party, now)
            scan = self._box_scan(box_source, battle_type, now)
            if scan is None:
                self._nuz_expire(now)
                self.save()
                return

        wild, entry, targets = scan
        reader, address = box_source
        found = reader.boxed_matches(address, targets)
        with self.lock:
            if self.rom != rom_path or self.soul_session != wild["soul_session"]:
                return
            if self._soul_run().get(wild["soul_new"]) is entry and entry["st"] == "pending":
                self._boxed_capture(wild, entry, targets, found, battle_type)
            self._nuz_expire(now)
            self.save()

    def _battles(self, entries, battle_type, area, now):
        d = self.data
        if battle_type and entries:
            if self.battle is None:
                opp = entries[0][1]
                self.battle = {"type": battle_type, "species": opp["species"], "area": area, "start": now, "seen": now,
                               "rec": self._new_rec(battle_type, area, now)}
                if battle_type == "wild":
                    d["encounters"] += 1
                else:
                    d["trainers"] += 1
                    self._event("trainer", area=area)
                self.dirty = True
            elif self._wild_over(entries, battle_type):
                self._end_battle(now)
                return self._battles(entries, battle_type, area, now)
            elif self.battle["type"] == "wild" and battle_type == "trainer":
                self._to_trainer(entries, area, now)
            elif self.battle["type"] == "trainer" and battle_type == "wild" and self._new_wild(entries):
                self._end_battle(now)
                return self._battles(entries, battle_type, area, now)
            else:
                self.battle["seen"] = now
                if not self.battle["area"] and area:
                    self.battle["area"] = area
            b = self.battle
            if b["type"] == "wild" and battle_type == "wild":
                for _, m in entries:
                    k = mon_key(m)
                    if k in b.setdefault("known", []):
                        continue
                    b["known"].append(k)
                    b.setdefault("sps", []).append(m["species"])
                    if m.get("pid") is not None:
                        b.setdefault("wildMons", {})[k] = {field: m.get(field) for field in ("pid", "species", "level", "shiny")}
                    if m.get("shiny"):
                        d["shiny"] += 1
                        self._event("shiny", sp=m["species"], name=self._name(m["species"]), area=area)
                        self.dirty = True
            if b["type"] == "wild" and not b.get("nz") and b["area"] and d["nuzlocke"]:
                b["nz"] = True
                if b["area"] not in d["routes"]:
                    b["nz_new"] = b["area"]
                    d["routes"][b["area"]] = {"sp": b["species"], "name": self._name(b["species"]), "st": "pending",
                                              "t": int(now)}
                    self.dirty = True
            if b["type"] == "wild" and self.soul_zone and self.soul_session and b.get("soul_session") != self.soul_session:
                run = self._soul_run()
                area_key = f"z{self.soul_zone}"
                b["soul_session"] = self.soul_session
                b["soul_area"] = area_key
                caught = {row["sp"] for row in run.values() if row["st"] != "pending"}
                if area_key not in run and not (self.soul_rules.get("dupes") and b["species"] in caught):
                    first = entries[0][1]
                    run[area_key] = {"sp": b["species"], "label": self.soul_label or f"Zone {self.soul_zone}",
                                     "st": "pending", "t": int(now),
                                     "wildId": _ident(first) if first.get("pid") is not None else None}
                    b["soul_new"] = area_key
                    self.dirty = True
            if self.soul_session and b.get("soul_new") and b.get("soul_session") == self.soul_session:
                entry = self._soul_run().get(b["soul_new"])
                if entry and entry["st"] == "pending" and b.get("wildMons"):
                    candidates = {key: mon["species"] for key, mon in b["wildMons"].items()}
                    if entry.get("wildIds") != candidates:
                        entry["wildIds"] = candidates
                        entry["wildId"] = next(iter(candidates))
                        b["boxNext"] = 0
                        self.dirty = True
        elif self.battle is not None and now - self.battle["seen"] > BATTLE_GAP:
            self._end_battle(now)

    def _to_trainer(self, entries, area, now):
        d, b = self.data, self.battle
        rec = b.get("rec")
        d["encounters"] = max(0, d["encounters"] - 1)
        r = d["routes"].get(b.get("nz_new") or "")
        if r and r["st"] == "pending" and not r.get("id"):
            d["routes"].pop(b["nz_new"], None)
        if b.get("soul_new"):
            run = d.get("soul_runs", {}).get(b.get("soul_session"), {})
            entry = run.get(b["soul_new"])
            if entry and entry["st"] == "pending":
                del run[b["soul_new"]]
        d["trainers"] += 1
        self._event("trainer", area=area or b.get("area"))
        b["type"], b["seen"], b["species"] = "trainer", now, entries[0][1]["species"]
        b.pop("nz_new", None)
        if area and not b.get("area"):
            b["area"] = area
        if rec:
            keys = {mon_key(m) for _, m in entries if m}
            stale = set(rec["foe"]) - keys
            b["stale"] = sorted(stale)
            rec["type"] = "trainer"
            for k in stale:
                rec["foe"].pop(k, None)
            rec["foeOrder"] = [k for k in rec["foeOrder"] if k not in stale]
            rec["ev"] = [e for e in rec["ev"] if e.get("id") not in stale and e.get("tg") not in stale]
            if rec["act"].get("foe") in stale:
                rec["act"]["foe"] = None
        self.dirty = True

    def _new_wild(self, entries):
        rec = self.battle.get("rec")
        keys = {mon_key(m) for _, m in entries if m}
        known = set(self.battle.get("stale") or ()) | set(rec["foe"] if rec else ())
        return bool(keys) and not keys & known

    def _late_levels(self, party, now):
        rec, end = getattr(self, "closed", (None, 0))
        if not rec or now - end > 20 or rec not in (self.data.get("battles") or []):
            return
        for m in party:
            k = mon_key(m)
            o = rec["me"].get(k)
            lv = m.get("level")
            if not o or not lv or not o["lv"] or lv <= o["lv"]:
                continue
            p = self.lv_pend = getattr(self, "lv_pend", {})
            if p.get(k) != lv:
                p[k] = lv
                continue
            rec["ev"].append({"t": round(max(rec["dur"], now - rec["t"]), 1), "k": "lv", "s": "me", "id": k, "v": lv, "fr": o["lv"]})
            o["lv"] = lv
            if m.get("hpMax"):
                o["hpMax"] = m["hpMax"]
            self.dirty = True

    def _end_battle(self, now):
        if self.soul_session and self.battle.get("soul_session") == self.soul_session:
            entry = self._soul_run().get(self.battle.get("soul_new"))
            if entry and entry["st"] == "pending":
                entry["ended"] = now
                self.dirty = True
        self._close_rec(self.battle.get("rec"), self.battle["seen"])
        self.closed = (self.battle.get("rec"), now)
        self.last_battle = dict(self.battle, end=now)
        self.last_battle.pop("rec", None)
        self.battle = None

    def _wild_over(self, entries, battle_type):
        rec = self.battle.get("rec")
        if battle_type != "wild" or self.battle["type"] != "wild" or not rec or not rec["foe"]:
            return False
        keys = {mon_key(m) for _, m in entries if m}
        return bool(keys) and not keys & set(rec["foe"])

    def _box_scan(self, source, battle_type, now):
        if not source or not self.soul_session:
            return None
        wild = self.battle or self.last_battle
        if (not wild or wild["type"] != "wild" or wild.get("soul_session") != self.soul_session
                or not wild.get("soul_new") or now - wild.get("end", now) >= CAPTURE_WINDOW):
            return None
        entry = self._soul_run().get(wild["soul_new"])
        if not entry or entry["st"] != "pending" or not entry.get("wildId"):
            return None
        reader, address = source
        origin = (id(reader), address)
        if wild.get("boxOrigin") != origin:
            wild["boxOrigin"] = origin
            wild["boxBefore"] = {}
            wild["boxNext"] = 0
        if now < wild["boxNext"]:
            return None
        targets = {m["pid"]: m["species"] for m in wild["wildMons"].values()
                   if battle_type == "wild" or m["pid"] in wild["boxBefore"]}
        if not targets:
            return None
        wild["boxNext"] = now + 0.4
        return wild, entry, targets

    def _boxed_capture(self, wild, entry, targets, found, battle_type):
        if found is None:
            return
        before = wild["boxBefore"]
        added = [pid for pid in found if before.get(pid) is False]
        if battle_type == "wild":
            for pid in targets:
                before.setdefault(pid, pid in found)
        if len(added) != 1:
            return
        identity = f"p{added[0]}"
        mon = wild["wildMons"][identity]
        entry.update(st="alive", id=identity, wildId=identity, sp=mon["species"])
        if identity not in self.data["seen"]:
            self.data["seen"].append(identity)
        self._record_capture(mon, identity, wild)

    def _record_capture(self, mon, identity, wild):
        species = mon["species"]
        self._mark_capture(species)
        self.data["captures"] += 1
        self._event("capture", sp=species, name=self._name(species), area=wild.get("area"),
                    shiny=bool(mon.get("shiny")), level=mon.get("level"))
        route = self.data["routes"].get(wild.get("area") or "")
        if self.data["nuzlocke"] and route and route["st"] == "pending" and route["sp"] == species:
            route.update(st="alive", id=identity)

    def _party(self, party, now):
        d = self.data
        for m in party:
            i = _ident(m)
            hp = m.get("hpCur") or 0
            if i not in d["seen"]:
                d["seen"].append(i)
                wild = self.battle if self.battle and self.battle["type"] == "wild" else self.last_battle
                met = wild is not None and (mon_key(m) in wild["known"] if wild.get("known") else m["species"] in (wild.get("sps") or [wild["species"]]))
                caught = (met and wild["type"] == "wild"
                          and now - wild.get("end", now) < CAPTURE_WINDOW)
                if caught:
                    self._record_capture(m, i, wild)
                else:
                    self._event("gift", sp=m["species"], name=self._name(m["species"]))
                if self.soul_session:
                    self._soul_capture(m, i, wild if caught else None)
                self.dirty = True
            prev = self.hp.get(i)
            if hp > 0:
                self.soul_revived.discard(i)
            if self.soul_session and prev == 0 and m.get("hpCur") == 0 and i not in self.soul_revived:
                self._soul_ko(i)
            if prev is not None and prev > 0 and hp == 0:
                self.ko_pending[i] = self.ko_pending.get(i, 0) + 1
                if self.ko_pending[i] >= 2:
                    self.ko_pending.pop(i, None)
                    self.hp[i] = 0
                    d["kos"] += 1
                    self._event("ko", sp=m["species"], name=self._name(m["species"]))
                    if d["nuzlocke"]:
                        for r in d["routes"].values():
                            if r.get("id") == i and r["st"] == "alive":
                                r["st"] = "dead"
                    if self.soul_session and i not in self.soul_revived:
                        self._soul_ko(i)
                    continue
                continue
            self.ko_pending.pop(i, None)
            self.hp[i] = hp

    def _nuz_expire(self, now):
        d = self.data
        if self.battle is not None:
            return
        if d["nuzlocke"]:
            for entry in d["routes"].values():
                if entry["st"] == "pending" and now - entry.get("t", now) > CAPTURE_WINDOW + 60:
                    entry["st"] = "miss"
                    self.dirty = True
        if self.soul_session and self.soul_field_since is not None:
            for entry in self._soul_run().values():
                if (entry["st"] == "pending" and
                        now - max(self.soul_field_since, entry.get("ended", entry["t"])) > 6):
                    entry["st"] = "miss"
                    self.dirty = True

    def _soul_capture(self, mon, identity, wild):
        run = self._soul_run()
        entry = run.get(wild.get("soul_new")) if wild and wild.get("soul_session") == self.soul_session else None
        if mon.get("pid") is not None:
            for row in run.values():
                if row["st"] != "pending":
                    continue
                candidates = row.get("wildIds") or {row.get("wildId"): row["sp"]}
                if candidates.get(identity) == mon["species"]:
                    row.update(st="alive", id=identity, wildId=identity, sp=mon["species"])
                    return
        if entry and entry["st"] == "pending" and not entry.get("wildId") and entry["sp"] == mon["species"]:
            entry.update(st="alive", id=identity)

    def _soul_ko(self, identity):
        for entry in self._soul_run().values():
            if entry.get("id") == identity and entry["st"] == "alive":
                entry["st"] = "dead"
                self.dirty = True

    def _soul_run(self):
        return self.data.setdefault("soul_runs", {}).setdefault(self.soul_session, {})

    def _soul_team(self, run, occupied, team):
        free = [f"t{slot}" for slot in range(1, 7) if f"t{slot}" not in run]
        if team == "auto":
            chosen = [key for key in self.soul_party if key not in occupied][:len(free)]
        elif (isinstance(team, list) and 1 <= len(team) <= len(free) and len(set(team)) == len(team)
              and all(isinstance(key, str) and key in self.soul_party and key not in occupied for key in team)):
            chosen = team
        else:
            chosen = []
        if not chosen:
            raise ValueError("coop_soul_team")
        for area, key in zip(free, chosen):
            run[area] = {"sp": self.soul_party[key], "label": f"Équipe {area[1]}", "st": "alive", "id": key}

    def soul_status(self, rom, session, *, active, lost=(), kept=(), buried=(), starter=None, team=None):
        with self.lock:
            if self.rom != rom or self.data is None:
                if starter is not None or team is not None:
                    raise ValueError("coop_soul_team" if team is not None else "coop_soul_starter")
                return {"encounters": [], "starters": [], "starter": None}
            if not active:
                if self.soul_session == session:
                    self.soul_session = None
                return {"encounters": [], "starters": [], "starter": None}
            self.soul_session = session
            run = self._soul_run()
            occupied = {entry.get("id") for entry in run.values()}
            changed = starter is not None
            if changed:
                if starter not in self.soul_party or starter in occupied or "starter" in run:
                    raise ValueError("coop_soul_starter")
                run["starter"] = {"sp": self.soul_party[starter], "label": "Starter", "st": "alive", "id": starter}
                self.dirty = True
            if team is not None:
                self._soul_team(run, occupied, team)
                occupied = {entry.get("id") for entry in run.values()}
                changed = self.dirty = True
            for entry in run.values():
                species = self.soul_party.get(entry.get("id"))
                if entry["st"] == "alive" and species and species != entry["sp"]:
                    entry["sp"] = species
                    self.dirty = True
            for area in kept:
                if area in run and run[area]["st"] == "retired":
                    run[area]["st"] = "alive"
                    self.dirty = True
                    changed = True
            for area in lost:
                if area in run and run[area]["st"] == "alive":
                    run[area]["st"] = "retired"
                    self.dirty = True
                    changed = True
            for area in buried:
                if area in run and run[area]["st"] != "buried":
                    run[area] = {"sp": run[area]["sp"], "label": run[area]["label"], "st": "buried"}
                    changed = self.dirty = True
            occupied = {entry.get("id") for entry in run.values()}
            if changed:
                self.save(force=True)
            encounters = [
                {"area": key, "label": entry["label"][:120], "species": entry["sp"],
                 "status": "alive" if entry["st"] == "retired" else entry["st"]}
                for key, entry in run.items() if entry["st"] not in ("pending", "buried")
            ]
            starters = [{"id": key, "species": species} for key, species in self.soul_party.items()
                        if key not in occupied] if "starter" not in run else []
            faint = [entry["id"] for entry in run.values() if entry["st"] in ("retired", "dead") and entry.get("id")]
            return {"encounters": encounters, "starters": starters, "starter": run.get("starter", {}).get("sp"), "faint": faint,
                    "teamFree": sum(f"t{slot}" not in run for slot in range(1, 7)),
                    "party": [{"id": key, "species": species, "used": key in occupied} for key, species in self.soul_party.items()]}

    def soul_edit(self, rom, session, area, kind, identity=None, label=None):
        with self.lock:
            if self.rom != rom or self.data is None or self.soul_session != session:
                raise ValueError("coop_soul_fix")
            run = self._soul_run()
            entry = run.get(area)
            if kind == "clear" and entry is not None:
                del run[area]
            elif kind == "mon" and identity in self.soul_party and not any(
                    key != area and row.get("id") == identity for key, row in run.items()):
                name = entry["label"] if entry else "Starter" if area == "starter" else label
                if not isinstance(name, str) or not name.strip():
                    raise ValueError("coop_soul_fix")
                run[area] = {"sp": self.soul_party[identity], "label": name[:120], "st": "alive", "id": identity}
            elif kind in ("dead", "alive") and entry is not None and entry.get("id"):
                entry["st"] = kind
                if kind == "alive":
                    self.soul_revived.add(entry["id"])
                else:
                    self.soul_revived.discard(entry["id"])
            elif kind == "miss" and entry is not None:
                entry["st"] = "miss"
            else:
                raise ValueError("coop_soul_fix")
            self.dirty = True
            self.save(force=True)
            row = run.get(area)
            return None if row is None else {"area": area, "label": row["label"][:120], "species": row["sp"],
                                             "status": "alive" if row["st"] == "retired" else row["st"]}

    def fight(self, foe_pressure=False, my_pressure=False):
        with self.lock:
            rec = self.battle.get("rec") if self.battle else None
            if not rec:
                return None, None
            out = []
            for side, pressure in (("me", foe_pressure), ("foe", my_pressure)):
                n = sum(max(0, a - b) for o in rec[side].values() for a, b in zip(o["pp0"], o["pp"]))
                out.append((n + 1) // 2 if pressure else n)
            return max(out), rec["act"].get("me")

    def seen_foes(self):
        with self.lock:
            rec = self.battle.get("rec") if self.battle else None
            return list(rec.get("foeSeen") or []) if rec else []

    def get(self, rom_path):
        with self.lock:
            if rom_path and rom_path == self.rom and self.data is not None:
                d = self.data
            elif rom_path:
                d = self.load(rom_path)
            else:
                return None
            out = {k: v for k, v in d.items() if k not in ("seen", "battles")}
            out["nBattles"] = len(d.get("battles") or [])
            out["live"] = rom_path == self.rom
            return out

    def battles(self, rom_path):
        with self.lock:
            if rom_path and rom_path == self.rom and self.data is not None:
                d = self.data
            elif rom_path:
                d = self.load(rom_path)
            else:
                return None
            out = list(d.get("battles") or [])
            if rom_path == self.rom and self.battle and self.battle.get("rec"):
                cur = dict(self.battle["rec"], live=True)
                cur.pop("pend", None)
                cur.pop("act", None)
                out.append(cur)
            return [self._public_battle(rec) for rec in reversed(out)]

    @staticmethod
    def _public_battle(rec):
        seen = rec.get("foeSeen")
        if seen is None:
            return rec
        foes = rec["foe"]
        hidden = foes.keys() - set(seen)
        return dict(rec, foe={k: m for k, m in foes.items() if k not in hidden},
                    foeOrder=[k for k in seen if k in foes],
                    ev=[e for e in rec["ev"] if e.get("id") not in hidden and e.get("tg") not in hidden])

    def _mon(self, m):
        ivs = m.get("ivs") or None
        return {"sp": m.get("species"), "lv": m.get("level"), "nat": m.get("nature"), "ivs": ivs,
                "hpMax": m.get("hpMax"), "hp0": m.get("hpCur") or 0, "hp": m.get("hpCur") or 0,
                "moves": [x for x in (m.get("moves") or []) if x], "pp0": list(m.get("pp") or []),
                "pp": list(m.get("pp") or []), "used": [], "shiny": bool(m.get("shiny")),
                "st": status_key(m.get("status") or 0), "form": m.get("form") or 0}

    def _new_rec(self, battle_type, area, now):
        return {"t": int(now), "dur": 0, "type": battle_type, "area": area, "game": self.game, "res": None,
                "foe": {}, "foeOrder": [], "me": {}, "meOrder": [], "ev": [], "pend": {}, "act": {"me": None, "foe": None}}

    def _ev(self, rec, now, **kw):
        if len(rec["ev"]) < MAX_LOG:
            rec["ev"].append({"t": round(now - rec["t"], 1), **kw})

    def _stable(self, rec, key, val):
        p = rec["pend"]
        if p.get(key) == val:
            return True
        p[key] = val
        return False

    def _side(self, rec, side, mons, now):
        bag, order = rec[side], rec[side + "Order"]
        other = "foe" if side == "me" else "me"
        act = rec["act"]
        herd = side == "foe" and rec["type"] == "wild" and (rec.get("n") or 1) > 1
        seen = rec.get("foeSeen") if side == "foe" else None
        for m in mons:
            k = mon_key(m)
            hp = m.get("hpCur") or 0
            st = status_key(m.get("status") or 0)
            pp = list(m.get("pp") or [])
            if k not in bag:
                bag[k] = self._mon(m)
                order.append(k)
                if act[side] is None and hp > 0 and (seen is None or k in seen):
                    act[side] = k
                    self._ev(rec, now, k="in", s=side, id=k)
                continue
            o = bag[k]
            if m.get("shiny"):
                o["shiny"] = True
            if seen is not None and k not in seen:
                if hp != o["hp"] and self._stable(rec, k + "hp", hp):
                    o["hp"] = hp
                continue
            if not o["moves"] and any(m.get("moves") or []):
                o["moves"] = [x for x in m["moves"] if x]
                o["pp0"], o["pp"] = list(pp), list(pp)
            if m.get("level") and m.get("level") != o["lv"] and self._stable(rec, k + "lv", m.get("level")):
                if side == "me" and o["lv"] and m["level"] > o["lv"]:
                    self._ev(rec, now, k="lv", s=side, id=k, v=m["level"], fr=o["lv"])
                o["lv"] = m.get("level")
            if pp and o["pp"] and len(pp) == len(o["pp"]) and pp != o["pp"] and self._stable(rec, k + "pp", tuple(pp)):
                for i, (a, b) in enumerate(zip(o["pp"], pp)):
                    if b < a and i < len(o["moves"]):
                        if act[side] != k:
                            act[side] = k
                            if not herd:
                                o["sg"] = None
                                self._ev(rec, now, k="in", s=side, id=k)
                        mv = o["moves"][i]
                        if mv not in o["used"]:
                            o["used"].append(mv)
                        self._ev(rec, now, k="move", s=side, id=k, mv=mv)
                o["pp"] = pp
            if hp != o["hp"] and self._stable(rec, k + "hp", hp):
                diff = hp - o["hp"]
                o["hp"] = hp
                gain = max(0, (m.get("hpMax") or 0) - (o.get("hpMax") or 0)) if o.get("hpMax") else 0
                if m.get("hpMax"):
                    o["hpMax"] = m["hpMax"]
                if diff > 0 and gain:
                    diff -= min(diff, gain)
                if diff < 0:
                    if act[side] != k and side == "me":
                        act[side] = k
                        o["sg"] = None
                        self._ev(rec, now, k="in", s=side, id=k)
                    self._ev(rec, now, k="hit", s=other, id=act[other], tg=k, v=-diff)
                    if hp == 0:
                        self._ev(rec, now, k="ko", s=side, id=k)
                        if act[side] == k:
                            act[side] = None
                elif diff > 0:
                    self._ev(rec, now, k="heal", s=side, id=k, v=diff)
            sg = m.get("stages")
            if sg is not None and len(sg) == 7:
                sg = [int(x) for x in sg]
                if o.get("sg") is None or (act[side] != k and not herd):
                    o["sg"] = sg
                elif sg != o["sg"] and self._stable(rec, k + "sg", tuple(sg)):
                    d = [[i, b - a] for i, (a, b) in enumerate(zip(o["sg"], sg)) if b != a]
                    o["sg"] = sg
                    if any(sg):
                        self._ev(rec, now, k="sg", s=side, id=k, v=d)
            if st != o["st"] and self._stable(rec, k + "st", st or ""):
                o["st"] = st
                if st:
                    self._ev(rec, now, k="st", s=side, id=k, st=st)
        if act[side] is None:
            for k in order:
                if bag[k]["hp"] > 0 and (seen is None or k in seen):
                    act[side] = k
                    if not herd:
                        bag[k]["sg"] = None
                        self._ev(rec, now, k="in", s=side, id=k)
                    break

    def _log(self, entries, party, now, foes=None, visible=None):
        b = self.battle
        if not b or not b.get("rec") or not entries:
            return
        rec = b["rec"]
        rec["dur"] = int(now - rec["t"])
        if not rec["game"] and self.game:
            rec["game"] = self.game
        if not rec["area"] and b.get("area"):
            rec["area"] = b["area"]
        foe_mons = [m for m in (foes or []) if m] or [e[1] for e in entries]
        if len(entries) > 1:
            rec["n"] = max(rec.get("n") or 1, len(entries))
        if len(foe_mons) > len(entries):
            rec["type"] = "trainer"
        if rec["type"] == "trainer" and visible is not None:
            seen = rec.setdefault("foeSeen", [])
            for _, mon in visible:
                k = mon_key(mon)
                if k not in seen:
                    seen.append(k)
        self._side(rec, "foe", foe_mons, now)
        self._side(rec, "me", party, now)

    def _close_rec(self, rec, end):
        if not rec or self.data is None:
            return
        pend = rec.pop("pend", None) or {}
        rec.pop("act", None)
        for side in ("foe", "me"):
            for k, o in rec[side].items():
                if pend.get(k + "hp") == 0 and o["hp"] > 0:
                    o["hp"] = 0
        rec["dur"] = max(rec["dur"], int(end - rec["t"]))
        foe = list(rec["foe"].values())
        mine = list(rec["me"].values())
        foe_down = bool(foe) and all(m["hp"] == 0 for m in foe)
        me_down = bool(mine) and all(m["hp"] == 0 for m in mine)
        if rec.pop("cap", None):
            rec["res"] = "cap"
        elif foe_down:
            rec["res"] = "ko" if rec["type"] == "wild" else "vic"
        elif me_down:
            rec["res"] = "lose"
        else:
            rec["res"] = "run"
        used = {e.get("id") for e in rec["ev"] if e["k"] in ("move", "in") and e["s"] == "me"} | \
               {e.get("tg") for e in rec["ev"] if e["k"] == "hit" and e["s"] == "foe"}
        rec["meOrder"] = [k for k in rec["meOrder"] if k in used] or rec["meOrder"][:1]
        rec["me"] = {k: rec["me"][k] for k in rec["meOrder"]}
        self.data["battles"] = (self.data.get("battles", []) + [rec])[-MAX_BATTLES:]
        self.dirty = True

    def _mark_capture(self, species):
        cur = self.battle.get("rec") if self.battle and self.battle["type"] == "wild" else None
        if cur and any(m["sp"] == species for m in cur["foe"].values()):
            cur["cap"] = True
            self.dirty = True
            return
        for rec in reversed(self.data.get("battles") or []):
            if rec["type"] == "wild":
                if any(m["sp"] == species for m in rec["foe"].values()) and rec["res"] != "cap":
                    rec["res"] = "cap"
                    self.dirty = True
                return

    def clear_battles(self, rom_path):
        with self.lock:
            live = rom_path == self.rom and self.data is not None
            d = self.data if live else self.load(rom_path)
            d["battles"] = []
            if live:
                if self.battle and self.battle.get("rec"):
                    self.battle["rec"] = self._new_rec(self.battle["type"], self.battle.get("area"), time.time())
                self.dirty = True
                self.save(force=True)
                return not self.dirty
            try:
                self._store(rom_path, d)
            except OSError:
                return False
            return True

    def edit(self, rom_path, nuzlocke=None, route=None, status=None):
        with self.lock:
            live = rom_path == self.rom and self.data is not None
            d = self.data if live else self.load(rom_path)
            if nuzlocke is not None:
                d["nuzlocke"] = bool(nuzlocke)
            if route is not None and route in d["routes"] and status in ("alive", "dead", "miss", "pending"):
                d["routes"][route]["st"] = status
            if live:
                self.dirty = True
                self.save(force=True)
            else:
                try:
                    self._store(rom_path, d)
                except OSError:
                    return False
            return True

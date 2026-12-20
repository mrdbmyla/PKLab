from collections import deque
import re
from threading import Lock
import time

import i18n
from engine import TYPE_NAMES
from pokedata import SPECIES
from randomizer import LEGENDARIES
from social_relay import SocialError


class SoulLink:
    def __init__(self, client, tracker, session, rom, faint=None):
        self.client, self.tracker, self.session, self.rom = client, tracker, session, rom
        self.faint = faint
        self.lock = Lock()
        self.state = {"ready": [], "pairs": []}
        self.sent = {}
        self.next_sync = 0.0
        self.closed = False
        self.field_visible = False
        self.auto_joined = False
        self.notices = deque(maxlen=12)
        self.lost_seen = None
        self.names = {}
        self.warned = set()
        self.warnings = []
        self.toast = None

    def _active(self):
        return bool(self.state.get("started")) and self.client.me in self.state["ready"]

    def _local(self, starter=None, team=None):
        active = self._active()
        self.tracker.soul_rules = dict(self.state.get("rules") or {})
        me = self.client.me
        mine = [pair for pair in self.state["pairs"] if me in pair.get("roster", pair["players"])]
        edits = [(pair["area"], pair.get("label") or pair["area"], pair["players"][me]["species"], pair["players"][me]["status"],
                  pair["players"][me]["edit"]) for pair in mine
                 if isinstance(pair["players"].get(me, {}).get("edit"), int) and pair["players"][me]["edit"] > 0
                 and pair["players"][me]["status"] in ("alive", "dead", "miss")]
        if edits and active:
            self.tracker.soul_adopt(self.rom, self.session, edits)
        lost = [pair["area"] for pair in mine if pair["status"] == "lost"]
        kept = [pair["area"] for pair in mine if pair["status"] != "lost"]
        report = self.tracker.soul_status(self.rom, self.session, active=active, lost=lost, kept=kept, starter=starter, team=team)
        if self.faint is not None and report.get("faint"):
            self.faint(set(report["faint"]))
        return report

    def _request(self, action, **data):
        result = self.client.coop_request("coop_soul_" + action, session=self.session, **data)
        self.state = result["soul"]

    def _sync(self, starter=None, team=None):
        report = self._local(starter, team)
        changed = [entry for entry in report["encounters"] if self.sent.get(entry["area"]) != entry]
        if starter is not None or team is not None:
            changed.sort(key=lambda entry: re.fullmatch(r"starter|t[1-6]", entry["area"]) is None)
        batch = changed[:24]
        party = list(self.tracker.soul_party.values())[:6]
        if batch:
            self._request("sync", encounters=batch, party=party)
            self.sent.update((entry["area"], entry) for entry in batch)
        else:
            self._request("state", party=party)
        self.next_sync = time.monotonic() + 1.5

    def _announce(self):
        me, tr = self.client.me, i18n.tr
        lost = {pair["area"]: pair for pair in self.state["pairs"]
                if pair["status"] == "lost" and me in pair.get("roster", pair["players"])}
        if self.lost_seen is not None:
            for area in lost.keys() - self.lost_seen:
                pair = lost[area]
                label = tr("Starters") if area == "starter" else tr(pair["label"])
                parts = []
                for peer, member in pair["players"].items():
                    if member["status"] not in ("dead", "miss"):
                        continue
                    mon = tr(self.tracker._name(member["species"]) or "")
                    if member["status"] == "dead":
                        text = tr("Tu as perdu {mon}") if peer == me else tr("{who} a perdu {mon}")
                    else:
                        text = tr("Tu as raté ta capture") if peer == me else tr("{who} a raté sa capture")
                    parts.append(text.format(who=self.names.get(peer) or tr("Un joueur"), mon=mon))
                mine = pair["players"].get(me)
                body = ", ".join(parts) or tr("Groupe perdu")
                if mine and mine["status"] == "alive":
                    body += " : " + tr("ton {mon} est K.O.").format(mon=tr(self.tracker._name(mine["species"]) or ""))
                self.notices.append({"peer": "soul:" + area, "nickname": "Soul Link · " + label, "body": body})
        self.lost_seen = set(lost)

    def _check_rules(self):
        tr = i18n.tr
        rules = self.state.get("rules") or {}
        party = list(self.tracker.soul_party.values())
        name = lambda species: tr(self.tracker._name(species) or str(species))
        found = []
        if rules.get("legend"):
            legends = [species for species in party if species in LEGENDARIES]
            if len(legends) > 1:
                found.append(("legend", tr("{count} légendaires dans ton équipe ({mons}) : 1 maximum.").format(
                    count=len(legends), mons=", ".join(map(name, legends)))))
        if rules.get("types"):
            by_type = {}
            for species in party:
                kind = (SPECIES.get(species) or (None, None))[1]
                if kind:
                    by_type.setdefault(kind, []).append(species)
            for kind, group in by_type.items():
                if len(group) > 1 and 1 <= kind <= len(TYPE_NAMES):
                    found.append((f"types:{kind}", tr("Type principal {kind} en double dans ton équipe : {mons}.").format(
                        kind=tr(TYPE_NAMES[kind - 1]), mons=", ".join(map(name, group)))))
        for key, text in found:
            if key not in self.warned:
                self.notices.append({"peer": "rule:" + key, "nickname": "Soul Link · " + tr("Règle"), "body": text})
        self.warned = {key for key, _ in found}
        self.warnings = [text for _, text in found]

    def pulse(self, coop):
        with self.lock:
            if self.closed:
                return
            for peer, member in (coop.get("members") or {}).items():
                if isinstance(member, dict) and member.get("nickname"):
                    self.names[peer] = member["nickname"]
            if isinstance(coop.get("soulRules"), dict):
                self.state = {**self.state, "rules": coop["soulRules"]}
            ready = coop.get("soulReady", [])
            if coop.get("soulPlanned") and self.client.me not in ready and not self.auto_joined:
                self.auto_joined = True
                self._request("join")
                ready = self.state.get("ready", ready)
                coop = {**coop, "soulStarted": self.state.get("started")}
            if self.client.me in ready:
                if time.monotonic() >= self.next_sync:
                    self.state = {**self.state, "ready": ready}
                    if coop.get("soulStarted") or self.state.get("started"):
                        self._sync()
                    else:
                        self._request("state")
                        self.next_sync = time.monotonic() + 1.5
                    self._local()
                    if self._active():
                        self._announce()
                        self._check_rules()
            elif self._active():
                self.state = {"ready": ready, "pairs": []}
                self._local()

    def _fix(self, data):
        area = data.get("area") if isinstance(data, dict) else None
        if not self._active() or not isinstance(area, str) or re.fullmatch(r"starter|t[1-6]|z[0-9]{1,3}|m[0-9]{1,4}", area) is None:
            raise SocialError("coop_soul_fix")
        target = data.get("player")
        if target not in (None, self.client.me):
            self._fix_other(data, area, target)
            return
        label = data.get("label")
        try:
            entry = self.tracker.soul_edit(self.rom, self.session, area, data.get("kind"), data.get("identity"),
                                           label if isinstance(label, str) else None)
        except ValueError as error:
            raise SocialError(str(error)) from error
        payload = {"area": area, "clear": True} if entry is None else entry
        self.state = self.client.coop_request("coop_soul_fix", session=self.session, fix=payload)["soul"]
        if entry is None:
            self.sent.pop(area, None)
        else:
            self.sent[area] = entry

    def _fix_other(self, data, area, target):
        kind, label = data.get("kind"), data.get("label")
        pair = next((pair for pair in self.state.get("pairs", []) if pair.get("area") == area), None)
        member = (pair or {}).get("players", {}).get(target) or {}
        species = data.get("species") if kind == "mon" else member.get("species")
        if pair is not None and isinstance(pair.get("label"), str):
            label = pair["label"]
        if (not isinstance(target, str) or kind not in ("mon", "dead", "alive", "miss") or type(species) is not int
                or not 1 <= species <= 809 or not isinstance(label, str) or not label.strip()):
            raise SocialError("coop_soul_fix")
        payload = {"area": area, "label": label[:120], "species": species,
                   "status": "alive" if kind == "mon" else kind, "player": target}
        self.state = self.client.coop_request("coop_soul_fix", session=self.session, fix=payload)["soul"]

    def menu(self, action, starter=None, data=None):
        with self.lock:
            if self.closed:
                raise SocialError("coop_soul_duo")
            if action in ("join", "leave"):
                self._request(action)
            else:
                self._request("state")
            if action == "starter":
                if not self._active() or not isinstance(starter, str):
                    raise SocialError("coop_soul_starter")
                try:
                    self._sync(starter)
                except ValueError as error:
                    raise SocialError(str(error)) from error
            elif action == "team":
                team = data.get("team") if isinstance(data, dict) else None
                if not self._active() or not (team == "auto" or isinstance(team, list)):
                    raise SocialError("coop_soul_team")
                try:
                    self._sync(team=team)
                except ValueError as error:
                    raise SocialError(str(error)) from error
            elif action == "fix":
                self._fix(data)
            local = self._local()
            pairs = []
            for pair in self.state["pairs"]:
                players = {peer: {**member, "name": self.tracker._name(member["species"])}
                           for peer, member in pair["players"].items()}
                pairs.append({**pair, "players": players})
            return {"soul": {**self.state, "pairs": pairs, "starter": local["starter"],
                             "starters": [{**mon, "name": self.tracker._name(mon["species"])}
                                          for mon in local["starters"]],
                             "party": [{**mon, "name": self.tracker._name(mon["species"])}
                                       for mon in local.get("party", [])],
                             "teamFree": local.get("teamFree", 0),
                             "parties": {peer: [{"species": species, "name": self.tracker._name(species)} for species in team]
                                         for peer, team in (self.state.get("parties") or {}).items()
                                         if peer != self.client.me and isinstance(team, list)},
                             "warnings": list(self.warnings)}}

    def close(self):
        with self.lock:
            self.closed = True
            self.tracker.soul_status(self.rom, self.session, active=False)

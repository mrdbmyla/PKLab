from threading import Lock
import time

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

    def _active(self):
        return bool(self.state.get("started")) and self.client.me in self.state["ready"]

    def _local(self, starter=None):
        active = self._active()
        me = self.client.me
        lost = [pair["area"] for pair in self.state["pairs"]
                if pair["status"] == "lost" and me in pair.get("roster", pair["players"])]
        report = self.tracker.soul_status(self.rom, self.session, active=active, lost=lost, starter=starter)
        if self.faint is not None and report.get("faint"):
            self.faint(set(report["faint"]))
        return report

    def _request(self, action, **data):
        result = self.client.coop_request("coop_soul_" + action, session=self.session, **data)
        self.state = result["soul"]

    def _sync(self, starter=None):
        report = self._local(starter)
        changed = [entry for entry in report["encounters"] if self.sent.get(entry["area"]) != entry]
        if starter is not None:
            changed.sort(key=lambda entry: entry["area"] != "starter")
        batch = changed[:24]
        if batch:
            self._request("sync", encounters=batch)
            self.sent.update((entry["area"], entry) for entry in batch)
        else:
            self._request("state")
        self.next_sync = time.monotonic() + 1.5

    def pulse(self, coop):
        with self.lock:
            if self.closed:
                return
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
            elif self._active():
                self.state = {"ready": ready, "pairs": []}
                self._local()

    def menu(self, action, starter=None):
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
            local = self._local()
            pairs = []
            for pair in self.state["pairs"]:
                players = {peer: {**member, "name": self.tracker._name(member["species"])}
                           for peer, member in pair["players"].items()}
                pairs.append({**pair, "players": players})
            return {"soul": {**self.state, "pairs": pairs, "starter": local["starter"],
                             "starters": [{**mon, "name": self.tracker._name(mon["species"])}
                                          for mon in local["starters"]]}}

    def close(self):
        with self.lock:
            self.closed = True
            self.tracker.soul_status(self.rom, self.session, active=False)

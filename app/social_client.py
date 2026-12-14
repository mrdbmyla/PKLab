import hashlib
import hmac
import json
import os
from pathlib import Path
import secrets
import tempfile
import threading
import time
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

from paths import RES_DIR
from social_relay import SocialError, pokemon
from social_progress import METRICS, NUZLOCKE, counter


DEFAULT_RELAY = "https://social.pklab.fr"
LEGACY_PILOT_RELAY = "https://bfba822639a297.app.lhr.life"
TWO_REGIONS = {"GOLD", "SILVER", "CRYSTAL", "POKEMON HG", "POKEMON SS"}
ALOLA = {"POKEMON S", "POKEMON M", "POKEMON US", "POKEMON UM"}


def configured_relay():
    override = os.environ.get("PKLAB_SOCIAL_RELAY")
    if override:
        return relay_url(override)
    try:
        packaged = (Path(RES_DIR) / "social_endpoint.txt").read_text(encoding="utf-8")
    except FileNotFoundError:
        packaged = DEFAULT_RELAY
    return relay_url(packaged)


def config_path():
    root = os.environ.get("LOCALAPPDATA") if os.name == "nt" else os.environ.get("XDG_CONFIG_HOME")
    default = Path(root or Path.home() / ".config") / "PKLabSocial" / "profile.json"
    return Path(os.environ.get("PKLAB_SOCIAL_CONFIG", default))


def relay_url(value):
    value = value.strip().rstrip("/") if isinstance(value, str) else ""
    try:
        url = urlsplit(value)
        loopback = url.hostname in ("localhost", "127.0.0.1", "::1")
        if (url.hostname and url.username is None and not url.path and not url.query and not url.fragment
                and (url.scheme == "https" or (url.scheme == "http" and loopback))):
            return value
    except ValueError:
        pass
    raise SocialError("relay_url")


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *_args, **_kwargs):
        return None


class SocialClient:
    def __init__(self):
        self.lock = threading.Lock()
        self.path = config_path()
        self.opener = build_opener(NoRedirect())

    def load(self):
        try:
            return json.loads(self.path.read_text(encoding="utf-8"))
        except FileNotFoundError:
            return {}

    def save(self, data):
        self.path.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=self.path.parent, delete=False) as file:
            staging = Path(file.name)
            json.dump(data, file, ensure_ascii=False)
        try:
            staging.replace(self.path)
        finally:
            staging.unlink(missing_ok=True)

    def send(self, cfg, action, **data):
        req = Request(cfg["relay"] + "/v1/social",
                      data=json.dumps({**data, "action": action}).encode("utf-8"),
                      headers={"Authorization": f"Bearer {cfg['token']}", "Content-Type": "application/json"})
        try:
            try:
                response = self.opener.open(req, timeout=4)
            except HTTPError as error:
                response = error
            with response:
                result = json.loads(response.read(1_000_000))
            if isinstance(result, dict):
                if result.get("ok") is True:
                    return result
                raise SocialError(result.get("error", "unavailable"))
        except SocialError:
            raise
        except (ValueError, OSError, URLError):
            pass
        raise SocialError("unavailable")

    @staticmethod
    def party(snapshot):
        if not snapshot or not snapshot.get("game") or time.time() - snapshot.get("updated", 0) > 10:
            return None, []
        team = []
        for mon in snapshot.get("playerMons", [])[:6]:
            try:
                team.append(pokemon(mon))
            except SocialError:
                continue
        return snapshot["game"], team

    @staticmethod
    def shiny_choices(team, journal):
        choices = {f"party-{index}-{mon['id']}": {"pokemon": mon, "source": "party"}
                   for index, mon in enumerate(team) if mon["shiny"]}
        if journal:
            for index, event in enumerate(list(journal.get("events") or [])[-40:]):
                if event.get("k") != "capture" or not event.get("shiny"):
                    continue
                try:
                    mon = pokemon({"id": event.get("sp"), "level": event.get("level"), "shiny": True})
                except SocialError:
                    continue
                choices[f"catch-{event.get('t')}-{index}-{mon['id']}"] = {"pokemon": mon, "source": "catch"}
        return choices

    @staticmethod
    def progress(cfg, game, journal):
        if not (game and journal and journal.get("live") and journal.get("rom")):
            return None, None
        path = os.path.normcase(os.path.normpath(journal["rom"]))
        identifier = f"{game}\0{path}".encode("utf-8")
        run = hmac.new(cfg["token"].encode("ascii"), identifier, hashlib.sha256).hexdigest()[:32]
        badge_max = 16 if game in TWO_REGIONS else None if game in ALOLA else 8
        badges = cfg.get("badges", {}).get(run) if badge_max is not None else None
        nuz = None
        if journal.get("nuzlocke"):
            nuz = dict.fromkeys(NUZLOCKE, 0)
            for route in dict(journal.get("routes") or {}).values():
                state = route.get("st")
                if state in nuz:
                    nuz[state] += 1
        stats = {"captures": counter(journal.get("captures")), "shinies": counter(journal.get("shiny")),
                 "trainers": counter(journal.get("trainers")), "areas": len(journal.get("areas") or []),
                 "play": counter(int(journal.get("play", 0))) if isinstance(journal.get("play"), (int, float)) else 0,
                 "badges": badges, "nuzlocke": nuz}
        return run, {"game": game, "badgeMax": badge_max, **stats}

    def trophies(self, cfg, stats):
        earned = set(cfg.get("trophies", []))
        if stats:
            if stats["captures"] >= 1:
                earned.add("first_catch")
            if stats["shinies"] >= 1:
                earned.add("first_shiny")
            if stats["trainers"] >= 10:
                earned.add("ten_trainers")
            if stats["nuzlocke"] and stats["nuzlocke"]["alive"] >= 5:
                earned.add("nuzlocke_five")
        if earned != set(cfg.get("trophies", [])):
            cfg["trophies"] = sorted(earned)
            self.save(cfg)
        return earned

    def migrate_pilot(self, cfg):
        if (cfg.get("registered") and cfg.get("relay") == LEGACY_PILOT_RELAY
                and configured_relay() == DEFAULT_RELAY):
            migrated = {**cfg, "relay": DEFAULT_RELAY}
            self.send(migrated, "sync")
            self.save(migrated)
            return migrated
        return cfg

    def request(self, data, snapshot=None, journal=None):
        with self.lock:
            cfg = self.migrate_pilot(self.load())
            action = data.get("action")
            if action == "setup":
                if cfg.get("registered"):
                    raise SocialError("invalid")
                relay = configured_relay()
                nickname = data.get("nickname")
                if not isinstance(nickname, str) or not 1 <= len(nickname.strip()) <= 24:
                    raise SocialError("invalid")
                token = cfg.get("token") if relay == cfg.get("relay") else None
                cfg = {"relay": relay, "nickname": nickname.strip(), "token": token or secrets.token_urlsafe(32),
                       "share": False, "registered": False}
                self.save(cfg)
                self.send(cfg, "register", nickname=cfg["nickname"])
                cfg["registered"] = True
                self.save(cfg)
                return {"ok": True}
            if not cfg.get("registered"):
                return {"ok": True, "ready": False}
            if action == "status":
                return {"ok": True, "ready": True, "share": cfg["share"]}
            game, team = self.party(snapshot)
            if action in ("sync", "share_team", "progress_settings", "set_badges"):
                run, stats = self.progress(cfg, game, journal)
                if action == "share_team":
                    cfg["share"] = data.get("share") is True
                    self.save(cfg)
                elif action == "progress_settings":
                    cfg["shareProgress"] = data.get("shareProgress") is True
                    cfg["community"] = data.get("community") is True
                    self.save(cfg)
                elif action == "set_badges":
                    count = data.get("count")
                    limit = stats["badgeMax"] if stats else None
                    if limit is None or type(count) is not int or not 0 <= count <= limit:
                        raise SocialError("invalid")
                    cfg.setdefault("badges", {})[run] = count
                    stats["badges"] = count
                    self.save(cfg)
                friends = cfg.get("shareProgress", False)
                community = cfg.get("community", False)
                earned = self.trophies(cfg, stats)
                published = stats if friends else {key: stats[key] for key in METRICS} if community and stats else None
                choices = self.shiny_choices(team, journal)
                result = self.send(cfg, "sync", room=data.get("room"), game=game,
                                   peer=data.get("peer"), inbox=True,
                                   team=[{**mon, "shiny": False} for mon in team] if cfg["share"] else None,
                                   progress={"friends": friends, "community": community,
                                             "run": run if friends or community else None,
                                             "snapshot": published},
                                   rankGame=data.get("rankGame"), rankMetric=data.get("rankMetric"),
                                   compare=data.get("compare") is True)
                return {**result, "ready": True, "share": cfg["share"], "nickname": cfg["nickname"],
                        "shareProgress": friends, "community": community, "localProgress": stats,
                        "trophies": sorted(earned.union(result.get("trophies", []))),
                        "shinies": [{"key": key, **choice} for key, choice in choices.items()]}
            if action == "share_shiny":
                key = data.get("key")
                choice = self.shiny_choices(team, journal).get(key) if isinstance(key, str) else None
                if not choice:
                    raise SocialError("shiny_missing")
                return self.send(cfg, action, room=data.get("room"), nonce=data.get("nonce"),
                                 pokemon=choice["pokemon"])
            fields = {
                "add_friend": ("code",), "accept_friend": ("code",), "remove_friend": ("code",),
                "create_room": ("name",), "join_room": ("code",), "leave_room": ("room",),
                "rotate_invite": ("room",), "send": ("room", "body", "nonce"),
                "send_dm": ("peer", "body", "nonce"), "set_avatar": ("species",),
                "create_challenge": ("room", "game", "metric", "goal"),
                "join_challenge": ("room", "challenge"), "close_challenge": ("room", "challenge"),
            }
            if action not in fields:
                raise SocialError("invalid")
            return self.send(cfg, action, **{key: data.get(key) for key in fields[action]})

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


DEFAULT_RELAY = "https://social.pklab.fr"
LEGACY_PILOT_RELAY = "https://bfba822639a297.app.lhr.life"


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
            if action in ("sync", "share_team"):
                if action == "share_team":
                    cfg["share"] = data.get("share") is True
                    self.save(cfg)
                choices = self.shiny_choices(team, journal)
                result = self.send(cfg, "sync", room=data.get("room"), game=game,
                                   team=[{**mon, "shiny": False} for mon in team] if cfg["share"] else None)
                return {**result, "ready": True, "share": cfg["share"], "nickname": cfg["nickname"],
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
            }
            if action not in fields:
                raise SocialError("invalid")
            return self.send(cfg, action, **{key: data.get(key) for key in fields[action]})

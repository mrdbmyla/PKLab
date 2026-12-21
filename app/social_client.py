import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import secrets
import tempfile
import threading
import time
from urllib.error import HTTPError, URLError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

from bw2_coop_actor import BW2_REVISIONS, coop_rom_game
from bw2_coop_nameplate import valid_cap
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


def coop_game_digest(game):
    return hashlib.sha256(f"pklab-coop-game:{game}".encode()).hexdigest()


class SocialClient:
    def __init__(self):
        self.lock = threading.Lock()
        self.path = config_path()
        self.me = None
        self.friend_names = {}
        self.chat_inbox = 0.0, {}
        self.watchers = 0.0, ()
        self.coop_cap = 0
        self.opener = build_opener(NoRedirect())

    def load(self):
        try:
            data = json.loads(self.path.read_text(encoding="utf-8"))
        except FileNotFoundError:
            return {}
        except ValueError:
            data = None
        if isinstance(data, dict):
            return data
        self.path.replace(self.path.with_suffix(".corrompu"))
        return {}

    def save(self, data):
        self.path.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=self.path.parent, delete=False) as file:
            staging = Path(file.name)
            json.dump(data, file, ensure_ascii=False)
            file.flush()
            os.fsync(file.fileno())
        try:
            staging.replace(self.path)
        finally:
            staging.unlink(missing_ok=True)

    def crash_profile(self):
        with self.lock:
            cfg = self.load()
        if (cfg.get("registered") is True and isinstance(cfg.get("token"), str)
                and re.fullmatch(r"[A-Za-z0-9_-]{43}", cfg["token"]) and relay_url(cfg.get("relay")) == cfg["relay"]):
            return cfg
        return None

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

    def coop_transport(self, session, *, websocket=False):
        with self.lock:
            cfg = self.migrate_pilot(self.load())
            if not cfg.get("registered"):
                raise SocialError("identity")

        def exchange(**data):
            return self.send(cfg, "coop_transport", session=session, **data)

        if websocket:
            from coop_stream import CoopStream
            return exchange, CoopStream(cfg["relay"], cfg["token"], session)
        return exchange

    def coop_request(self, action, *, rom_path=None, game=None, session=None, peer=None,
                     nonce=None, revision=None, event=None, expected_rom=None, encounters=None, fix=None):
        fields = {
            "coop_create": {"peer": peer, "nonce": nonce},
            "coop_list": {},
            "coop_invite": {"session": session, "peer": peer},
            "coop_kick": {"session": session, "peer": peer},
            "coop_join": {"session": session},
            "coop_state": {"session": session},
            "coop_soul_state": {"session": session},
            "coop_soul_join": {"session": session},
            "coop_soul_leave": {"session": session},
            "coop_soul_sync": {"session": session, "encounters": encounters},
            "coop_soul_fix": {**(fix if isinstance(fix, dict) else {}), "session": session},
            "coop_checkpoint": {"session": session, "revision": revision, "event": event},
            "coop_saved": {"session": session, "revision": revision},
            "coop_live_win": {"session": session, "event": event},
            "coop_close": {"session": session},
        }
        if not isinstance(action, str) or action not in fields:
            raise SocialError("invalid")
        with self.lock:
            cfg = self.migrate_pilot(self.load())
            if not cfg.get("registered"):
                raise SocialError("identity")
        cap = cfg.get("coopCap", 0)
        self.coop_cap = cap if valid_cap(cap) else 0
        params = fields[action]
        if action in ("coop_create", "coop_join"):
            if not isinstance(rom_path, (str, Path)) or not game:
                raise SocialError("coop_rom_required")
            try:
                if game in BW2_REVISIONS:
                    if coop_rom_game(rom_path) != game:
                        raise SocialError("coop_incompatible_rom")
                    digest = BW2_REVISIONS[game].digest
                else:
                    if not os.path.isfile(rom_path):
                        raise SocialError("coop_rom_required")
                    import rom_finder
                    if (rom_finder.identify(str(rom_path)) or (None, None))[1] != game:
                        raise SocialError("coop_incompatible_rom")
                    digest = coop_game_digest(game)
            except OSError as error:
                raise SocialError("coop_rom_required") from error
            if expected_rom is not None and digest != expected_rom:
                raise SocialError("coop_incompatible_rom")
            params.update(game=game, rom=digest)
        result = self.send(cfg, action, **params)
        if action in ("coop_state", "coop_live_win", "coop_saved"):
            state = result.get("session") if isinstance(result, dict) else None
            if (not isinstance(state, dict) or state.get("id") != session or state.get("transport_version") != 2
                    or not isinstance(state.get("members"), dict) or not isinstance(state.get("links"), list)
                    or len(state["links"]) > 3):
                raise SocialError("coop_transport_unsupported")
            for link in state["links"]:
                if (not isinstance(link, dict) or not isinstance(link.get("id"), str)
                        or not re.fullmatch(r"[a-f0-9]{32}", link["id"]) or link["id"] == session
                        or not isinstance(link.get("peer"), str) or link["peer"] not in state["members"]
                        or type(link.get("offer")) is not bool):
                    raise SocialError("coop_transport_unsupported")
        return result

    def coop_spectate(self, session, op, **data):
        with self.lock:
            cfg = self.migrate_pilot(self.load())
            if not cfg.get("registered"):
                raise SocialError("identity")
        return self.send(cfg, "coop_spectate", session=session, op=op, **data)

    def coop_battle_connection(self, link, role):
        from coop_battle_stream import battle_connection

        with self.lock:
            cfg = self.migrate_pilot(self.load())
            if not cfg.get("registered"):
                raise SocialError("identity")
        return battle_connection(cfg["relay"], cfg["token"], link, role)

    def watch_friend(self, peer):
        with self.lock:
            cfg = self.migrate_pilot(self.load())
            if not cfg.get("registered"):
                raise SocialError("identity")
        return self.send(cfg, "watch", peer=peer)["link"]

    def coop_battle_chat(self, link, **data):
        with self.lock:
            cfg = self.migrate_pilot(self.load())
            if not cfg.get("registered"):
                raise SocialError("identity")
        return self.send(cfg, "battle_chat", session=link, **data)

    def coop_trade(self, action, session, peer, **data):
        with self.lock:
            cfg = self.migrate_pilot(self.load())
            if not cfg.get("registered"):
                raise SocialError("identity")
        return self.send(cfg, "coop_trade_" + action, session=session, peer=peer, **data)["trade"]

    def confirm_saved_gen5_badge(self, session, revision, save_path, game):
        import save_editor

        state = self.coop_request("coop_state", session=session)["session"]
        if state["game"] != game or game not in save_editor.GEN5_FAMILY:
            raise SocialError("coop_incompatible_rom")
        kind, _, badge = (state.get("checkpoint") or "").partition(".")
        if state["revision"] != revision or kind != "badge" or len(badge) != 1 or badge not in "12345678":
            raise SocialError("coop_revision_conflict")
        if not isinstance(save_path, (str, Path)):
            raise SocialError("coop_save_unreadable")
        try:
            save = save_editor.open_save(save_path, game)
            earned = save.badge_mask() if isinstance(save, save_editor.Gen5Save) else 0
        except (OSError, ValueError) as error:
            raise SocialError("coop_save_unreadable") from error
        if not earned & (1 << (int(badge) - 1)):
            raise SocialError("coop_save_pending")
        return self.coop_request("coop_saved", session=session, revision=revision)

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
            cap = cfg.get("coopCap", 0)
            self.coop_cap = cap if valid_cap(cap) else 0
            if action == "coop_cap":
                cap = data.get("cap")
                if not valid_cap(cap):
                    raise SocialError("invalid")
                cfg["coopCap"] = cap
                self.save(cfg)
                self.coop_cap = cap
                return {"coopCap": cap}
            if action == "status":
                return {"ok": True, "ready": True, "share": cfg["share"]}
            if action == "delete_account":
                try:
                    self.send(cfg, "delete_account")
                except SocialError as error:
                    if str(error) != "identity":
                        raise
                self.path.unlink(missing_ok=True)
                self.me, self.friend_names, self.chat_inbox = None, {}, (0.0, {})
                return {"ok": True, "ready": False}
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
                self.friend_names = {
                    friend["id"]: friend["nickname"] for friend in result.get("friends", [])
                    if friend.get("state") == "friend"
                }
                self.chat_inbox = time.monotonic(), result.get("unread", {
                    friend["id"]: friend["unread"] for friend in result.get("friends", [])
                    if friend.get("state") == "friend" and friend.get("unread", 0) > 0
                })
                self.me = result.get("me")
                watchers = result.get("watchers")
                self.watchers = time.monotonic(), tuple(
                    peer for peer in watchers if isinstance(peer, str) and peer in self.friend_names
                ) if isinstance(watchers, list) else ()
                return {**result, "ready": True, "share": cfg["share"], "nickname": cfg["nickname"],
                        "shareProgress": friends, "community": community, "localProgress": stats,
                        "coopCap": self.coop_cap, "myGame": game, "myTeam": team,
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
                "block": ("code",), "unblock": ("code",), "report": ("code", "reason", "room"),
                "create_room": ("name",), "join_room": ("code",), "leave_room": ("room",),
                "rotate_invite": ("room",), "send": ("room", "body", "nonce"),
                "send_dm": ("peer", "body", "nonce"), "set_avatar": ("species",), "coop_name_color": ("color",),
                "create_challenge": ("room", "game", "metric", "goal"),
                "join_challenge": ("room", "challenge"), "close_challenge": ("room", "challenge"),
                "coop_soul_plan": ("session",), "coop_soul_rules": ("session", "rules"),
            }
            if action not in fields:
                raise SocialError("invalid")
            return self.send(cfg, action, **{key: data.get(key) for key in fields[action]})

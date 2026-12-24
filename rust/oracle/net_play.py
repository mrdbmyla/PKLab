import argparse
import base64
import datetime
import io
import json
import ssl
import sys
import tempfile
import time
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID

from net_banc import Broken, Driver, Front, Refused
from relay_banc import Relay

GAME = "EMERALD"
MON = {"id": 25, "level": 12, "shiny": False, "hpCur": 5, "hpMax": 30, "type1": "Electrik", "moves": [1, 2], "nature": "Timide", "secret": 1}


def certificate(folder, name="localhost", days=(-1, 30), issuer=None, authority=False):
    key = ec.generate_private_key(ec.SECP256R1())
    subject = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, f"essai {name}")])
    now = datetime.datetime.now(datetime.timezone.utc)
    builder = (x509.CertificateBuilder().subject_name(subject).issuer_name(issuer[0].subject if issuer else subject)
               .public_key(key.public_key()).serial_number(x509.random_serial_number())
               .not_valid_before(now + datetime.timedelta(days=days[0])).not_valid_after(now + datetime.timedelta(days=days[1]))
               .add_extension(x509.BasicConstraints(ca=authority, path_length=None), True))
    if not authority:
        builder = builder.add_extension(x509.SubjectAlternativeName([x509.DNSName(name)]), False)
    made = builder.sign(issuer[1] if issuer else key, hashes.SHA256())
    path = folder / f"{name}_{made.serial_number:x}.pem"
    path.write_bytes(key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())
                     + made.public_bytes(serialization.Encoding.PEM))
    return made, key, path


def server_context(path, version=None):
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(path)
    if version:
        context.minimum_version = context.maximum_version = version
    return context


class Player:
    def __init__(self, kind, folder, name, url, env=None):
        self.folder = folder / name
        self.folder.mkdir(exist_ok=True)
        self.profile = self.folder / "PKLabSocial" / "profile.json"
        self.env = {"PKLAB_SOCIAL_CONFIG": str(self.profile), "PKLAB_SOCIAL_RELAY": url, **(env or {})}
        self.name, self.me = name, None
        self.start(kind)

    def start(self, kind):
        self.kind = kind
        self.driver = Driver(kind, self.env)
        self("new", res=str(self.folder))

    def switch(self, kind):
        self.driver.close()
        self.start(kind)

    def __call__(self, op, **call):
        return self.driver(op, id=0, **call)

    def ask(self, action, **data):
        extra = {key: data.pop(key) for key in ("snapshot", "journal") if key in data}
        return self("request", data={"action": action, **data}, **extra)

    def refused(self, op, **call):
        try:
            found = self(op, **call)
        except Refused as error:
            return str(error)
        raise AssertionError(f"accepté : {found}")

    def close(self):
        self.driver.close()


def until(label, probe, limit=6.0):
    end = time.monotonic() + limit
    while time.monotonic() < end:
        found = probe()
        if found:
            return found
        time.sleep(0.03)
    raise AssertionError(f"délai dépassé : {label}")


def friends(a, b):
    for player in (a, b):
        assert player.ask("status") == {"ok": True, "ready": False}
        assert player.ask("setup", nickname=f"  {player.name} é ") == {"ok": True}
        player.me = player.ask("sync")["me"]
    code = b.ask("sync")["short"]
    a.ask("add_friend", code=code)
    b.ask("accept_friend", code=a.me)
    for player, other in ((a, b), (b, a)):
        state = player.ask("sync")
        assert [(f["id"], f["nickname"], f["state"]) for f in state["friends"]] == [(other.me, other.name + " é", "friend")]
        assert player("seen")["friends"] == {other.me: other.name + " é"}


def social(a, b):
    snapshot = {"game": GAME, "updated": time.time() + 3600, "playerMons": [MON, {**MON, "id": 7, "shiny": True}]}
    journal = {"live": True, "rom": "C:/jeux/É.gba", "captures": 3, "shiny": 1, "trainers": 12, "areas": ["x"], "play": 60.5}
    a.ask("share_team", share=True, snapshot=snapshot, journal=journal)
    a.ask("progress_settings", shareProgress=True, community=True, snapshot=snapshot, journal=journal)
    mine = a.ask("set_badges", count=4, snapshot=snapshot, journal=journal)
    assert mine["trophies"] == ["first_catch", "first_shiny", "ten_trainers"] and mine["localProgress"]["badges"] == 4
    seen = b.ask("sync")["friends"][0]
    assert seen["game"] == GAME and [mon["id"] for mon in seen["team"]] == [25, 7], seen
    assert b.ask("sync", compare=True)["friends"][0]["progress"]["badges"] == 4
    a.ask("send_dm", peer=b.me, body="salut 😀", nonce="1" * 32)
    assert b.ask("sync")["friends"][0]["unread"] == 1 and b("seen")["inbox"] == {a.me: 1}
    talk = b.ask("sync", peer=a.me)
    assert "salut 😀" in json.dumps(talk, ensure_ascii=False)
    a.ask("create_room", name="Salon")
    room = a.ask("sync")["rooms"][0]
    b.ask("join_room", code=room["invite"])
    b.ask("send", room=room["id"], body="bonjour", nonce="2" * 32)
    a.ask("share_shiny", key="party-1-7", room=room["id"], nonce="3" * 32, snapshot=snapshot, journal=journal)
    for player in (a, b):
        text = json.dumps(player.ask("sync", room=room["id"]))
        assert "bonjour" in text and '"id": 7, "level": 12, "shiny": true' in text, text
    assert b("watch", peer=a.me) and a.ask("sync")["watchers"] == [b.me] and a("seen")["watchers"] == [b.me]


def switch(a, b):
    before = a.profile.read_bytes()
    kind = a.kind
    for other in ("python", "rust", kind):
        a.switch(other)
        assert a.ask("sync")["me"] == a.me
    assert a.profile.read_bytes() == before, (before, a.profile.read_bytes())


def pose(x, **more):
    return {"zone": 5, "x": x, "height": -3, "z": 9, "facing": 2, **more}


class Moves:
    def __init__(self, a, b, link, **options):
        self.players, self.sequence = (a, b), 0
        for player, host in ((a, True), (b, False)):
            player("move_new", session=link, host=host, **options)

    def turn(self, x=100, **more):
        self.sequence += 1
        self.x = x
        a, b = self.players
        first = a("move", sequence=self.sequence, pose=pose(x, gait=1, cap=4), **more)
        second = b("move", sequence=self.sequence, pose=pose(x + 1))
        return first, second

    def meet(self, route, limit=8.0):
        def probe():
            x = 100 + self.sequence % 50
            first, second = self.turn(x)
            time.sleep(0.02)
            self.last = first, second
            return first["route"] == second["route"] == route and first["peer"] and second["peer"]

        try:
            until(f"route {route}", probe, limit)
        except AssertionError as error:
            raise AssertionError(f"{error} {self.last}") from None

    def close(self):
        for player in self.players:
            player("move_close")


def coop(a, b, folder, front):
    rom = bytearray(0x160)
    rom[0xA0:0xAC], rom[0xB2] = b"POKEMON EMER", 0x96
    path = folder / "jeu é.gba"
    path.write_bytes(rom)
    host = {"rom_path": str(path), "game": GAME}
    made = a("coop", action="coop_create", args={**host, "peer": b.me, "nonce": "4" * 32})["session"]
    session = made["id"]
    assert a("coop", action="coop_create", args={**host, "peer": b.me, "nonce": "4" * 32})["session"]["id"] == session
    assert b("coop", action="coop_list", args={})["sessions"]
    assert b.refused("coop", action="coop_join", args={"session": session, "rom_path": str(path), "game": "RUBY"}) == "coop_incompatible_rom"
    b("coop", action="coop_join", args={"session": session, **host})
    state = a("coop", action="coop_state", args={"session": session})["session"]
    link = state["links"][0]["id"]
    for options, route in (({"udp": False, "stream": False}, "HTTPS"), ({"udp": False, "stream": True}, "WSS"),
                           ({"udp": True, "stream": True}, "UDP"), ({"udp": True, "stream": False}, "UDP")):
        moves = Moves(a, b, link, **options)
        moves.meet(route)
        moves.turn(700, battle=True, watching=True)

        def arrived():
            first, second = moves.turn(700, battle=True, watching=True)
            return second if second["battling"] and second["watched"] and second["peer"] and second["peer"]["x"] == 700 else None

        found = until("combat reçu", arrived)
        assert found["peer"] == pose(700, gait=1, battle=True), found
        first, _ = moves.turn(701)
        assert first["peer"] == pose(first["peer"]["x"]), first
        moves.close()
    outage(a, b, link, front)
    return session, link


def outage(a, b, link, front):
    moves = Moves(a, b, link, udp=False, stream=True)
    moves.meet("WSS")
    front.flows = False
    front.cut()
    moves.meet("HTTPS")
    front.flows = True
    moves.meet("WSS", 12)
    front.down = True
    front.cut()
    until("perte", lambda: moves.turn()[0]["route"] is None, 6)
    front.down = False
    moves.meet("WSS", 15)
    front.delay = 0.3
    moves.close()
    moves = Moves(a, b, link, udp=False, stream=False)
    moves.meet("HTTPS", 12)
    front.delay = 0
    moves.close()


def jpeg():
    from PIL import Image
    out = io.BytesIO()
    Image.new("RGB", (256, 192), (30, 90, 200)).save(out, "JPEG")
    return out.getvalue().hex()


def battle(a, b, link):
    scene = {"links": [{"peer": b.me, "link": link, "watched": True}], "battle": 7, "team": [MON], "jpeg": jpeg()}
    view = {"links": [{"peer": a.me, "link": link, "watched": False}], "battle": None}
    a("stage_new", scene=scene)
    b("stage_new", scene=view)
    a("stage")
    assert b.refused("view_open", peer="inconnu") == "spectate_unavailable"
    b("view_open", peer=a.me, order=2)
    assert b.refused("view_open", peer=a.me, order=2) == "spectate_unavailable"
    seq, frames = -1, []
    end = time.monotonic() + 8
    while len(frames) < 12 and time.monotonic() < end:
        a("stage")
        found = b("view_pull", seq=seq)
        if found["frame"]:
            assert found["seq"] > seq
            seq = found["seq"]
            frames.append(base64.b64decode(found["frame"]))
    assert len(frames) == 12, len(frames)
    counts = [int.from_bytes(frame[25:29], "big") for frame in frames]
    assert all(frame[:4] == b"RIFF" and len(frame) == 20_029 for frame in frames) and counts == sorted(set(counts)), counts
    state = until("équipe", lambda: (s := b("view_state"))["team"] and s["room"] and s)
    assert state["sharing"] and state["team"] == [{key: value for key, value in MON.items() if key != "secret"}], state
    assert b("stage")["watched"] == a.me
    b("view_group", body=" à l'attaque ")
    until("salon", lambda: a("stage")["room"])
    until("message reçu", lambda: "à l'attaque" in json.dumps(a("stage_chat"), ensure_ascii=False))
    a("stage_chat", body="reçu 😀")
    until("réponse", lambda: b("view_pull", seq=seq) and "reçu 😀" in json.dumps(b("view_state")["messages"], ensure_ascii=False))
    for bad in ("", "x" * 501, 5):
        assert b.refused("view_group", body=bad) == a.refused("stage_chat", body=bad) == "invalid"
    a("stage", scene={**scene, "team": []})
    until("équipe vide", lambda: b("view_pull", seq=seq) and b("view_state")["team"] == [])
    chat = b("battle_chat", session=link, data={"body": "privé", "nonce": "5" * 32})
    b("view_notify", message=chat["messages"][-1]["id"] if "messages" in chat else 1)
    end = time.monotonic() + 5
    notices = []
    while not notices and time.monotonic() < end:
        b("view_pull", seq=seq)
        notices = a("stage")["notices"]
    assert notices and notices[0]["peer"] == b.me and notices[0]["body"] == "privé", notices
    a("stage", scene={**scene, "battle": None})
    until("fin", lambda: b("view_pull", seq=seq)["ended"])
    b("view_close")
    a("stage_close")
    b("stage_close")


def finish(a, b, session, link):
    a("coop", action="coop_close", args={"session": session})
    a("move_new", session=link, host=True, udp=False, stream=True)
    for number in range(20):
        assert a("move", sequence=number + 1, pose=pose(1))["route"] is None
        time.sleep(0.02)
    a("move_close")
    assert b.ask("delete_account") == {"ok": True, "ready": False}
    assert not b.profile.exists() and b.ask("sync") == {"ok": True, "ready": False}
    assert a.ask("sync")["friends"] == []


def play(relay_kind, kinds, folder, tls=None, env=None):
    with Relay(relay_kind, folder / "relais.db") as relay:
        front = Front(relay, tls)
        a, b = (Player(kind, folder, name, front.url, env) for kind, name in zip(kinds, ("Alice", "Bob")))
        try:
            friends(a, b)
            social(a, b)
            switch(a, b)
            session, link = coop(a, b, folder, front)
            for step in EXTRA:
                step(a, b, session, link, folder, front)
            battle(a, b, link)
            finish(a, b, session, link)
        finally:
            front.close()
            for player in (a, b):
                player.close()


def souls(a, b, session, link, folder, front):
    from net_banc import PKMN
    players = (a, b)
    report = {"encounters": [], "starters": [], "starter": None, "party": [], "teamFree": 6}

    def state(player, *entries, **more):
        return {"party": [4], "report": {**report, "encounters": list(entries)}, "choice": None, "edit": None, **more}

    def entry(area, label, species, status="alive"):
        return {"area": area, "label": label, "species": species, "status": status}

    for player in players:
        player("soul_new", session=session, data=str(PKMN / "data"))
        player("soul_menu", script=state(player), action="join", starter=None, data=None)
    first = a("soul_menu", script=state(a, entry("starter", "Starter", 4)), action="state", starter=None, data=None)["ok"]["soul"]
    assert sorted(first["ready"]) == sorted((a.me, b.me)), first
    met = [(entry("starter", "Starter", 4), entry("z1", "Forêt", 25)), (entry("starter", "Starter", 7), entry("z1", "Forêt", 16))]

    def pulse(player, entries):
        members = {other.me: {"nickname": other.name} for other in players}
        coop = {"members": members, "soulReady": [a.me, b.me], "soulStarted": True}
        return player("soul_pulse", script=state(player, *entries), coop=coop, rush=True)

    def linked():
        for player, entries in zip(players, met):
            pulse(player, entries)
        soul = a("soul_menu", script=state(a, *met[0]), action="state", starter=None, data=None)["ok"]["soul"]
        pairs = {pair["area"]: pair["status"] for pair in soul["pairs"]}
        return soul["started"] and pairs == {"starter": "linked", "z1": "linked"}

    until("liens de l'âme", linked)
    met[0] = (met[0][0], {**met[0][1], "status": "dead"})
    seen = []

    def lost():
        for player, entries in zip(players, met):
            seen.extend(pulse(player, entries)["notices"] if player is b else pulse(player, entries)["log"][:0])
        return seen

    assert "Alice a perdu Pikachu" in until("perte annoncée", lost)[0]["body"], seen
    for player, entries in zip(players, met):
        assert "ok" in player("soul_close", script=state(player, *entries))


def trades(*args):
    import net_trade_cut
    net_trade_cut.step(*args)


EXTRA = [trades, souls]


def secure(folder):
    root = certificate(folder, "autorité", authority=True)
    trusted = folder / "racine.pem"
    trusted.write_bytes(root[0].public_bytes(serialization.Encoding.PEM))
    env = {"SSL_CERT_FILE": str(trusted)}
    good = certificate(folder, issuer=root)
    for relay, kinds in (("rust", ("rust", "python")), ("python", ("rust", "rust"))):
        place = folder / f"tls_{relay}"
        place.mkdir()
        play(relay, kinds, place, server_context(good[2]), env)
        print(f"TLS, relais {relay}, joueurs {kinds} : partie complète", flush=True)
    cases = {
        "autosigné": (certificate(folder)[2], env, None, False),
        "autorité inconnue": (good[2], {"SSL_CERT_FILE": str(certificate(folder, "autre", authority=True)[2])}, None, False),
        "autre nom": (certificate(folder, "exemple.org", issuer=root)[2], env, None, False),
        "expiré": (certificate(folder, days=(-30, -1), issuer=root)[2], env, None, False),
        "pas encore valable": (certificate(folder, days=(1, 30), issuer=root)[2], env, None, False),
        "bon, TLS 1.2": (good[2], env, ssl.TLSVersion.TLSv1_2, True),
        "bon, TLS 1.3": (good[2], env, ssl.TLSVersion.TLSv1_3, True),
        "magasin système seul": (good[2], {}, None, False),
    }
    for number, (label, (path, env, version, valid)) in enumerate(cases.items()):
        place = folder / f"cas_{number}"
        place.mkdir()
        with Relay("rust", place / "relais.db") as relay:
            front = Front(relay, server_context(path, version))
            for kind in ("python", "rust"):
                player = Player(kind, place, kind, front.url, env)
                if valid:
                    assert player.ask("setup", nickname="N") == {"ok": True}
                else:
                    assert player.refused("request", data={"action": "setup", "nickname": "N"}) == "unavailable"
                    player.profile.write_text(json.dumps({"relay": front.url, "nickname": "N", "token": "a" * 43, "share": False, "registered": True}))
                    player("stream_new", session="a" * 32)
                    for _ in range(20):
                        assert not player("stream", packet="00" * 53)["ready"]
                        time.sleep(0.05)
                    player("stream_close")
                    player("view_new", link="a" * 32)
                    try:
                        until("échec du flux", lambda: player("view_pull", seq=-1)["ended"], 4)
                        raise AssertionError("flux de combat accepté")
                    except Broken:
                        pass
                player.close()
            assert valid or front.served == {"http": 0, "flux": 0}, front.served
            front.close()
        print(f"certificat {label} : {'accepté' if valid else 'refusé (HTTPS, flux coop, flux combat)'} par les deux clients", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--sans-tls", action="store_true")
    parser.add_argument("--une", action="store_true")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        folder = Path(folder)
        for relay in ("python", "rust"):
            for kinds in (("python", "python"), ("rust", "rust"), ("python", "rust"), ("rust", "python")):
                if options.une and (relay, kinds) != ("rust", ("rust", "python")):
                    continue
                place = folder / "_".join((relay, *kinds))
                place.mkdir()
                start = time.monotonic()
                play(relay, kinds, place)
                print(f"relais {relay}, joueurs {kinds} : partie complète, {time.monotonic() - start:.1f} s", flush=True)
        if not options.sans_tls:
            secure(folder)
    return 0


if __name__ == "__main__":
    sys.exit(main())

import base64
import json
import os
import struct
import sys
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

APP = Path(__file__).resolve().parents[2] / "app"
if str(APP) not in sys.path:
    sys.path.insert(0, str(APP))

sys.path.append(str(Path(__file__).with_name("relay_site")))
import garde

assert garde.watch
import coop_battle_stream
import coop_direct
import coop_spectator
import crash_report
import net_ame
import net_echange
import social_client
from social_relay import SocialError


class Refused(Exception):
    pass


class Broken(Exception):
    pass


class Scene:
    def __init__(self):
        self.state = {}
        self.count = 0

    @property
    def links(self):
        return {row["peer"]: (row["link"], SimpleNamespace(is_watched=lambda row=row: row["watched"])) for row in self.state.get("links", [])}

    def battle(self):
        return self.state.get("battle")

    def team(self):
        return self.state.get("team", [])

    def frame(self, lossless):
        self.count += 1
        count = struct.pack(">I", self.count)
        if lossless:
            body = b"\x2f\x3f\xc0\x0f\x00" + count + bytes([7]) * 20_000
            return b"RIFF" + struct.pack("<I", len(body) + 12) + b"WEBPVP8L" + struct.pack("<I", len(body)) + body
        return bytes.fromhex(self.state["jpeg"]) + count


coop_spectator.battle_jpeg = lambda image, lossless=False, hint=None: image(lossless)


class Python:
    kind = "python"

    def __init__(self):
        self.clients, self.reporters, self.streams, self.moves = {}, {}, {}, {}
        self.viewers, self.stages, self.souls = {}, {}, {}
        self.trades = {}
        self.do_pose_reset(0)

    def __call__(self, op, id=0, **call):
        try:
            if op.startswith("trade_"):
                return json.loads(json.dumps(self.trades[id].call(op[6:], call)))
            return json.loads(json.dumps(getattr(self, "do_" + op)(id, **call)))
        except SocialError as error:
            raise Refused(str(error)) from None
        except Exception as error:
            raise Broken(repr(error)) from None

    def do_new(self, id, res):
        with patch.object(social_client, "RES_DIR", res):
            self.clients[id] = social_client.SocialClient()

    def do_request(self, id, data, snapshot=None, journal=None):
        return self.clients[id].request(data, snapshot, journal)

    def do_soul_new(self, id, data, session, lang="fr", alone=False):
        self.souls[id] = net_ame.Soul(None if alone else self.clients[id], session, lang)

    def do_soul_pulse(self, id, **call):
        return self.souls[id].call("pulse", **call)

    def do_soul_menu(self, id, **call):
        return self.souls[id].call("menu", **call)

    def do_soul_close(self, id, **call):
        return self.souls[id].call("close", **call)

    def do_cut(self, id, after):
        net_echange.cut(after)

    def do_trades(self, id, folder, res):
        self.trades[id] = net_echange.Trading(self.clients[id], folder, res)

    def do_coop(self, id, action, args):
        return self.clients[id].coop_request(action, **args)

    def do_spectate(self, id, session, what, data):
        return self.clients[id].coop_spectate(session, what, **data)

    def do_watch(self, id, peer):
        return self.clients[id].watch_friend(peer)

    def do_battle_chat(self, id, session, data):
        return self.clients[id].coop_battle_chat(session, **data)

    def do_trade(self, id, what, session, peer, data):
        return self.clients[id].coop_trade(what, session, peer, **data)

    def do_badge(self, id, session, revision, save, game):
        return self.clients[id].confirm_saved_gen5_badge(session, revision, save, game)

    def do_transport(self, id, session, data):
        return self.clients[id].coop_transport(session)(**data)

    def do_seen(self, id):
        c = self.clients[id]
        return {"me": c.me, "friends": c.friend_names, "inbox": c.chat_inbox[1], "watchers": c.watchers[1], "cap": c.coop_cap}

    def do_prepare(self, id, home, username, base, kind, message, stack, secret):
        return crash_report.prepare(kind, message, stack, "1.2.3", "windows", home, username, base, (secret,))

    def do_reporter(self, id, base):
        self.reporters[id] = crash_report.Reporter(base, self.clients[id], lambda: "1.2.3")
        return self.reporters[id].enabled

    def do_crash_enable(self, id, value):
        self.reporters[id].set_enabled(value)

    def do_crash(self, id, kind, message, stack):
        worker = self.reporters[id].submit(kind, message, stack)
        if worker:
            worker.join()
        return worker is not None

    def do_stream_new(self, id, session):
        _, self.streams[id] = self.clients[id].coop_transport(session, websocket=True)
        self.streams[id].start()

    def do_stream(self, id, packet=None, candidates=(), direct=False):
        ready, packet, status = self.streams[id].exchange(packet and bytes.fromhex(packet), [tuple(c) for c in candidates], direct)
        return {"ready": ready, "packet": packet and packet.hex(), "status": status}

    def do_stream_close(self, id):
        self.streams.pop(id).close()

    def do_move_new(self, id, session, host, udp, stream, stun=""):
        def server():
            if not stun:
                raise OSError("stun")
            address, port = stun.split(":")
            return address, int(port)

        coop_direct._stun_server = server
        found = self.clients[id].coop_transport(session, websocket=stream)
        relay, flow = found if stream else (found, None)
        self.moves[id] = coop_direct.AutomaticMovement(session, host, relay, udp=udp, stream=flow)

    def do_move(self, id, sequence, pose=None, battle=False, watching=False):
        move = self.moves[id]
        peer = move.exchange(sequence, pose, battle=battle, watching=watching)
        return {"peer": peer, "route": move.route(), "battling": move.is_battling(), "watched": move.is_watched()}

    def do_move_raw(self, id):
        return self.moves[id].peer

    def do_move_wait(self, id, ms):
        return self.moves[id].wait_for_host(ms / 1000)

    def do_move_close(self, id):
        self.moves.pop(id).close()

    def do_address(self, id):
        return coop_direct.direct_address()

    def do_pose_reset(self, id):
        self.local, self.partner = coop_direct.LocalCoopPose(), coop_direct.PartnerPosition()

    def do_pose_observe(self, id, pose, now):
        self.local.observe(pose, now)

    def do_pose_packet(self, id, now, battle):
        return self.local.packet(now, battle)

    def do_pose_receive(self, id, pose, now):
        self.partner.receive(pose, now, None)

    def do_pose_at(self, id, now):
        return self.partner.at(now)

    def do_team(self, id, snapshot):
        return coop_battle_stream.battle_team_snapshot(snapshot)

    def do_view_new(self, id, link):
        self.viewers[id] = coop_battle_stream.BattleViewer(self.clients[id].coop_battle_connection, link)

    def do_view_open(self, id, peer, order=None):
        self.viewers[id] = self.stages[id][0].open_viewer(peer, order)

    def do_view_pull(self, id, seq):
        seq, frame, ended = self.viewers[id].pull(seq)
        return {"seq": seq, "frame": frame and base64.b64encode(frame).decode(), "ended": ended}

    def do_view_state(self, id):
        v = self.viewers[id]
        return {"team": v.team, "room": v.room, "messages": v.room_messages, "sharing": v.sharing, "closed": v.closed}

    def do_view_group(self, id, body):
        self.viewers[id].send_group(body)

    def do_view_notify(self, id, message):
        self.viewers[id].notify_chat(message)

    def do_view_close(self, id):
        if viewer := self.viewers.pop(id, None):
            viewer.close()

    def do_stage_new(self, id, scene):
        place = Scene()
        place.state = scene
        watch = coop_spectator.BattleSpectator(None, "s", place, self.clients[id], place.battle, lambda: place.frame, place.team)
        self.stages[id] = watch, place

    def do_stage(self, id, scene=None):
        watch, place = self.stages[id]
        if scene is not None:
            place.state = scene
        import time
        watch.sync(time.monotonic(), place.battle())
        notices = []
        while watch.notices:
            notices.append(watch.notices.popleft())
        return {"notices": notices, "room": watch.room_chat_available(), "watched": watch.watched_peer()}

    def do_stage_chat(self, id, body=None):
        return self.stages[id][0].room_chat(body)

    def do_stage_close(self, id):
        self.stages.pop(id)[0].close()


def main():
    python = Python()
    sys.stdin.reconfigure(encoding="utf-8")
    out = os.fdopen(os.dup(1), "w", encoding="utf-8", newline="\n")
    os.dup2(2, 1)
    for line in sys.stdin:
        try:
            answer = {"ok": python(**json.loads(line))}
        except Refused as error:
            answer = {"refused": str(error)}
        except Broken as error:
            answer = {"error": str(error)}
        out.write(json.dumps(answer) + "\n")
        out.flush()


if __name__ == "__main__":
    main()

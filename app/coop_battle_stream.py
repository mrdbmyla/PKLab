import asyncio
from collections import deque
from contextlib import closing
import json
import logging
import re
import secrets
import sqlite3
import threading
import time
from urllib.parse import urlsplit, urlunsplit

from websockets.exceptions import WebSocketException
from websockets.sync.client import connect

from coop_spectate_store import _jpeg_size_ok
from coop_stream import STREAM_PATH, duplex
from social_relay import SocialError, pokemon, text


VIDEO_LIMIT = 96 * 1024
VIDEO_SIZE = (2560, 1440)
VIDEO_INTERVAL = 1 / 60
REAUTH_GRACE = 10
BLOCK_READS = 4
LOG = logging.getLogger("pklab.battle")


BATTLE_TYPES = frozenset(("Normal", "Combat", "Vol", "Poison", "Sol", "Roche", "Insecte", "Spectre",
                          "Acier", "Feu", "Eau", "Plante", "Electrik", "Psy", "Glace", "Dragon", "Tenebres", "Fee"))
BATTLE_STATUSES = frozenset(("slp", "frz", "tox", "psn", "brn", "par"))


def blocked_peers(store, me):
    with closing(store.connect()) as db:
        return {row[0] for row in db.execute(
            "SELECT blocked FROM blocks WHERE blocker = ? UNION SELECT blocker FROM blocks WHERE blocked = ?", (me, me))}


def battle_mon(value):
    result = pokemon(value)
    hp, maximum = value.get("hpCur"), value.get("hpMax")
    if type(hp) is int and type(maximum) is int and 0 <= hp <= maximum <= 999 and maximum > 0:
        result.update(hpCur=hp, hpMax=maximum)
    for key in ("type1", "type2", "status"):
        detail = value.get(key)
        allowed = BATTLE_STATUSES if key == "status" else BATTLE_TYPES
        if isinstance(detail, str) and detail in allowed:
            result[key] = detail
    ability = value.get("abilityId")
    if type(ability) is int and 1 <= ability <= 255:
        result["abilityId"] = ability
    nature = value.get("nature")
    if isinstance(nature, str) and 1 <= len(nature) <= 24:
        result["nature"] = nature
    for key, limit in (("moves", 1000), ("pp", 64), ("ppMaxMoves", 64)):
        values = value.get(key)
        if isinstance(values, list) and len(values) <= 4 and all(type(item) is int and 0 <= item <= limit for item in values):
            result[key] = values
    return result


def battle_team_snapshot(snapshot):
    if not snapshot or not snapshot.get("game") or time.time() - snapshot.get("updated", 0) > 10:
        return []
    team = []
    for mon in snapshot.get("playerMons", [])[:6]:
        try:
            team.append(battle_mon(mon))
        except SocialError:
            continue
    return team


def video_frame_valid(frame):
    if frame[:4] == b"RIFF":
        if (len(frame) < 25 or frame[8:16] != b"WEBPVP8L" or frame[20] != 0x2f
                or int.from_bytes(frame[4:8], "little") + 8 != len(frame)):
            return False
        size = int.from_bytes(frame[21:25], "little")
        width, height = (size & 16383) + 1, ((size >> 14) & 16383) + 1
        return 16 <= width <= VIDEO_SIZE[0] and 16 <= height <= VIDEO_SIZE[1]
    return _jpeg_size_ok(frame, *VIDEO_SIZE)


def battle_connection(endpoint, token, link, role):
    url = urlsplit(endpoint)
    if url.scheme != "https" and not (url.scheme == "http" and url.hostname in ("127.0.0.1", "localhost", "::1")):
        raise ValueError("Insecure battle relay")
    address = urlunsplit(("wss" if url.scheme == "https" else "ws", url.netloc, STREAM_PATH, "", ""))
    headers = {"Authorization": f"Bearer {token}", "X-PKLab-Coop": link, "X-PKLab-Battle": role,
               "X-PKLab-Battle-Chat": "group"}
    if role == "watch":
        headers["X-PKLab-Battle-Format"] = "webp"
    else:
        headers["X-PKLab-Battle-Notifications"] = "chat"
    return connect(address, additional_headers=headers, compression=None, open_timeout=3,
                   close_timeout=0.35, max_size=VIDEO_LIMIT, max_queue=2, proxy=None)


class BattleViewer:
    def __init__(self, connect_video, link):
        self.link = link
        self.ready = threading.Condition()
        self.deadline = time.monotonic() + 2.5
        self.closed = False
        self.failed = False
        self.sharing = False
        self.seq = -1
        self.team = []
        self.frame = None
        self.socket = None
        self.chat_notices = deque(maxlen=8)
        self.room = None
        self.room_messages = []
        self.group_outbox = deque()
        self.group_results = {}
        self.worker = threading.Thread(target=self._receive, args=(connect_video, link),
                                       name="pklab-battle-viewer", daemon=True)
        self.worker.start()

    def pull(self, seq):
        with self.ready:
            self.deadline = time.monotonic() + 2.5
            self.ready.wait_for(lambda: self.closed or self.failed or not self.sharing and self.seq >= 0
                                or self.frame is not None and self.seq != seq, 0.35)
            if self.failed:
                raise ConnectionError("Battle stream disconnected")
            ended = self.closed or not self.sharing and self.seq >= 0
            return self.seq, self.frame if self.seq != seq and not ended else None, ended

    def close(self):
        with self.ready:
            self.closed = True
            self.frame = None
            self.sharing = False
            self.ready.notify_all()

    def notify_chat(self, identifier):
        with self.ready:
            if not self.closed:
                self.chat_notices.append(identifier)

    def send_group(self, body):
        body = text(body, 500)
        with self.ready:
            if not self.room or not self.sharing or self.closed or len(self.group_results) >= 8:
                raise SocialError("battle_group_unavailable")
            nonce = secrets.token_hex(8)
            self.group_results[nonce] = None
            self.group_outbox.append((nonce, self.room, body))
            self.ready.wait_for(lambda: self.closed or self.group_results[nonce] is not None, 2.5)
            status = self.group_results.pop(nonce)
            if status != "sent":
                raise SocialError(status or "battle_group_unavailable")

    def _receive(self, connect_video, link):
        try:
            with connect_video(link, "watch") as socket:
                with self.ready:
                    self.socket = socket
                while True:
                    with self.ready:
                        if self.closed or time.monotonic() >= self.deadline:
                            return
                        notices = tuple(self.chat_notices) if self.sharing else ()
                        if notices:
                            self.chat_notices.clear()
                        outgoing = tuple(item for item in self.group_outbox if item[0] in self.group_results)
                        self.group_outbox.clear()
                    for nonce, room, body in outgoing:
                        socket.send(json.dumps({"group": body, "room": room, "nonce": nonce}))
                    for identifier in notices:
                        socket.send(json.dumps({"chat": identifier}))
                    try:
                        message = socket.recv(timeout=0.1)
                    except TimeoutError:
                        continue
                    with self.ready:
                        if isinstance(message, bytes):
                            if self.sharing:
                                self.seq += 1
                                self.frame = message
                        else:
                            status = json.loads(message)
                            if "team" in status:
                                self.team = status["team"]
                            elif "battle_chat" in status:
                                self.room = status.get("room")
                                self.room_messages = status["battle_chat"]
                            elif (nonce := status.get("battle_ack")) in self.group_results:
                                self.group_results[nonce] = status["result"]
                            elif "sharing" in status:
                                self.sharing = status["sharing"]
                                if not self.sharing:
                                    self.frame = None
                                    self.team = []
                        self.ready.notify_all()
        except (OSError, ValueError, KeyError, WebSocketException):
            with self.ready:
                self.failed = True
                self.frame = None
                self.ready.notify_all()
        finally:
            self.close()


class VideoPeer:
    def __init__(self, socket):
        self.socket = socket
        self.wake = asyncio.Event()
        self.active = None
        self.team = None
        self.pending_team = None
        self.frame = None
        self.closed = False
        self.lossless = False
        self.notices = deque(maxlen=8)
        self.chat_room = None
        self.group_chat = False
        self.pending_chat = None
        self.chat_acks = deque(maxlen=16)
        self.me = None
        self.peer = None
        self.blocked = frozenset()
        self.refresh_blocks = False
        self.publisher = False
        self.offered_room = None
        self.offered_last = 0
        self.room_alias = None

    def offer_group_notice(self, message):
        if message["sender"] not in self.blocked:
            self.offer_notice(dict(message, sender=message["sender"] if message["sender"] == self.me else None),
                              message["sender"])

    def apply_blocks(self, blocked):
        blocked = frozenset(blocked)
        if blocked == self.blocked:
            return
        self.blocked = blocked
        self.notices = deque(((origin, message) for origin, message in self.notices if origin not in blocked), maxlen=8)
        if self.group_chat and self.chat_room is not None:
            self.offer_chat(self.chat_room)

    def offer_chat(self, room):
        if room is not self.offered_room:
            self.offered_room, self.offered_last, self.room_alias = room, 0, None
        messages = [dict(message, sender=message["sender"] if message["sender"] == self.me else None)
                    for message in (room.messages if room else ()) if message["sender"] not in self.blocked]
        if messages:
            messages[-1]["id"] = max(messages[-1]["id"], self.offered_last, room.sequence)
            self.offered_last = messages[-1]["id"]
        elif room is not None and room.sequence and not self.publisher:
            if self.offered_last or self.room_alias is None:
                self.offered_last, self.room_alias = 0, secrets.token_hex(16)
        self.pending_chat = {"battle_chat": messages,
                             "room": (self.room_alias or room.identifier) if room else None}
        self.wake.set()

    def chat_room_matches(self, identifier):
        room = self.chat_room
        return (room is not None and isinstance(identifier, str)
                and (identifier == room.identifier or self.room_alias is not None and identifier == self.room_alias))

    def ack_chat(self, nonce, result):
        self.chat_acks.append({"battle_ack": nonce, "result": result})
        self.wake.set()

    def offer_notice(self, message, origin=None):
        self.notices.append((origin, message))
        self.wake.set()

    def notify(self, active, lossless=False):
        if (self.active, self.lossless) != (active, lossless):
            self.active = active
            self.lossless = lossless
            if not active:
                self.frame = None
            self.wake.set()

    def offer_team(self, team):
        self.pending_team = team
        self.wake.set()

    def close(self):
        self.closed = True
        self.wake.set()

    async def write(self, key):
        last_active = None
        while True:
            await self.wake.wait()
            self.wake.clear()
            if self.closed:
                return
            active, frame = self.active, self.frame
            self.frame = None
            state = (active, self.lossless)
            if state != last_active:
                status = {key: active}
                if self.lossless:
                    status["lossless"] = True
                await asyncio.wait_for(self.socket.send(json.dumps(status)), 0.9)
                last_active = state
            while self.notices:
                await asyncio.wait_for(self.socket.send(json.dumps({"message": self.notices.popleft()[1]})), 0.9)
            if self.pending_team is not None:
                team, self.pending_team = self.pending_team, None
                await asyncio.wait_for(self.socket.send(json.dumps({"team": team})), 0.9)
            if self.pending_chat is not None:
                chat, self.pending_chat = self.pending_chat, None
                await asyncio.wait_for(self.socket.send(json.dumps(chat, ensure_ascii=False)), 0.9)
            while self.chat_acks:
                await asyncio.wait_for(self.socket.send(json.dumps(self.chat_acks.popleft())), 0.9)
            if frame is not None:
                await asyncio.wait_for(self.socket.send(frame), 0.9)


class BattleChatRoom:
    def __init__(self, identifier):
        self.identifier = identifier
        self.publishers = set()
        self.viewers = set()
        self.messages = deque(maxlen=30)
        self.sent_at = {}
        self.sequence = 0

    def post(self, me, author, body):
        now = time.monotonic()
        if now - self.sent_at.get(me, -10.0) < 0.65:
            raise SocialError("slow_down")
        self.sent_at = {peer: sent for peer, sent in self.sent_at.items() if now - sent < 1}
        self.sent_at[me] = now
        self.sequence += 1
        message = {**author, "sender": me, "body": body, "id": self.sequence, "at": time.time()}
        self.messages.append(message)
        for stream in self.viewers | self.publishers:
            if stream.group_chat and me not in stream.blocked:
                stream.offer_chat(self)
        return message


class BattleRelay:
    def __init__(self):
        self.publishers = {}
        self.viewers = {}
        self.rooms = {}
        self.block_version = 0

    def blocks_changed(self, me, other, blocked):
        self.block_version += 1
        for stream in (*self.publishers.values(), *self.viewers.values()):
            if stream.me not in (me, other):
                continue
            target = other if stream.me == me else me
            if blocked and stream.peer == target:
                stream.close()
                continue
            if blocked:
                stream.apply_blocks(stream.blocked | {target})
            stream.refresh_blocks = True

    async def read_access(self, store, token, link, needs_blocks):
        for _ in range(BLOCK_READS):
            version = self.block_version
            pair = await asyncio.to_thread(store.coop_pair, token, link)
            blocked = frozenset(await asyncio.to_thread(blocked_peers, store, pair[0]) if needs_blocks else ())
            if version == self.block_version:
                return pair, blocked
        return pair, None

    @staticmethod
    def attach_viewer(viewer, room):
        if not viewer.group_chat or viewer.chat_room is room:
            return
        if viewer.chat_room is not None:
            viewer.chat_room.viewers.discard(viewer)
        viewer.chat_room = room
        if room is not None:
            room.viewers.add(viewer)
        viewer.offer_chat(room)

    def announce_room(self, player, stream, viewer, identifier):
        if stream.chat_room is not None or not isinstance(identifier, str) or not re.fullmatch(r"[a-f0-9]{32}", identifier):
            return
        key = player, identifier
        if key not in self.rooms:
            self.rooms[key] = BattleChatRoom(identifier)
        room = self.rooms[key]
        room.publishers.add(stream)
        stream.chat_room = room
        if stream.group_chat:
            stream.offer_chat(room)
        if viewer is not None:
            self.attach_viewer(viewer, room)

    async def handle(self, socket, store, admissions, token, link, role):
        if role not in ("publish", "watch") or admissions.locked():
            await socket.close(1008, "Invalid battle role")
            return
        publisher = role == "publish"
        headers = socket.request.headers
        group_chat = headers.get_all("X-PKLab-Battle-Chat") == ["group"]
        accepts_notices = publisher and headers.get_all("X-PKLab-Battle-Notifications") == ["chat"]
        needs_blocks = group_chat or accepts_notices
        try:
            async with admissions:
                (me, peer), blocked = await self.read_access(store, token, link, needs_blocks)
            if blocked is None:
                await socket.close(1013, "Battle relay busy")
                return
        except (ValueError, OSError):
            await socket.close(1008, "Session unavailable")
            return
        except sqlite3.Error as error:
            LOG.warning("battle stream entry storage error: %s", error)
            await socket.close(1011, "Relay storage error")
            return
        key = link, me if publisher else peer
        own, other = (self.publishers, self.viewers) if publisher else (self.viewers, self.publishers)
        if len(own) >= 128 and key not in own:
            await socket.close(1013, "Battle relay busy")
            return
        stream = VideoPeer(socket)
        stream.me, stream.peer, stream.blocked, stream.publisher = me, peer, blocked, publisher
        accepts_lossless = headers.get_all("X-PKLab-Battle-Format") == ["webp"]
        stream.group_chat = group_chat
        if publisher:
            stream.accepts_notices = accepts_notices
        else:
            stream.accepts_lossless = accepts_lossless
        if key in own:
            own[key].close()
        own[key] = stream
        if counterpart := other.get(key):
            if publisher:
                self.attach_viewer(counterpart, None)
            counterpart.notify(True, accepts_lossless and not publisher)
            if not publisher:
                if counterpart.team is not None:
                    stream.offer_team(counterpart.team)
                self.attach_viewer(stream, counterpart.chat_room)
        stream.notify(key in other, publisher and key in other and other[key].accepts_lossless)

        async def receive():
            check_at = time.monotonic() + 2
            last_auth = time.monotonic()
            credits = 6.0
            next_team = 0.0
            last_notice = 0
            author = None
            last_frame = time.monotonic()
            while True:
                try:
                    message = await asyncio.wait_for(socket.recv(), 1)
                except asyncio.TimeoutError:
                    message = None
                now = time.monotonic()
                if (now >= check_at or stream.refresh_blocks) and admissions.locked():
                    if now - last_auth > REAUTH_GRACE:
                        return
                    check_at = now + 0.5
                elif now >= check_at or stream.refresh_blocks:
                    stream.refresh_blocks = False
                    try:
                        async with admissions:
                            pair, current = await self.read_access(store, token, link, needs_blocks)
                        if pair != (me, peer):
                            return
                    except sqlite3.Error as error:
                        LOG.warning("battle stream refresh storage error: %s", error)
                        stream.close()
                        await socket.close(1011, "Relay storage error")
                        return
                    last_auth = now
                    if current is None:
                        stream.refresh_blocks = True
                    elif needs_blocks:
                        stream.apply_blocks(current)
                    check_at = now + 2
                if message is None:
                    continue
                if isinstance(message, str) and len(message) <= 6500:
                    payload = json.loads(message)
                    nonce = payload.get("nonce")
                    if "group" in payload and stream.group_chat and isinstance(nonce, str) and re.fullmatch(r"[a-f0-9]{16}", nonce):
                        try:
                            room = stream.chat_room
                            if not stream.chat_room_matches(payload.get("room")):
                                raise SocialError("battle_group_unavailable")
                            body = text(payload["group"], 500)
                            if author is None:
                                try:
                                    author = await asyncio.to_thread(store.battle_chat_author, me)
                                except sqlite3.Error as error:
                                    LOG.warning("battle chat author storage error: %s", error)
                                    raise SocialError("battle_group_unavailable")
                            fighter = stream if publisher else other.get(key)
                            if own.get(key) is not stream or fighter is None or fighter.chat_room is not room:
                                raise SocialError("battle_group_unavailable")
                            notice = room.post(me, author, body)
                            if not publisher and fighter.accepts_notices:
                                fighter.offer_group_notice(notice)
                            stream.ack_chat(nonce, "sent")
                        except SocialError as error:
                            stream.ack_chat(nonce, str(error))
                        continue
                    if publisher:
                        if len(message) <= 3072 and now >= next_team:
                            team = payload["team"]
                            if not isinstance(team, list) or len(team) > 6:
                                raise ValueError("Invalid team")
                            stream.team = [battle_mon(mon) for mon in team]
                            next_team = now + 0.45
                            if own.get(key) is stream and "room" in payload:
                                self.announce_room(me, stream, other.get(key), payload["room"])
                            if viewer := other.get(key):
                                viewer.offer_team(stream.team)
                    else:
                        identifier = payload.get("chat")
                        if (type(identifier) is int and last_notice < identifier < 2**63
                                and key in other and other[key].accepts_notices):
                            try:
                                notice = await asyncio.to_thread(store.battle_notice, me, peer, identifier)
                            except sqlite3.Error as error:
                                LOG.warning("battle notice storage error: %s", error)
                                notice = None
                            if notice and own.get(key) is stream and key in other and other[key].accepts_notices:
                                other[key].offer_notice(notice, me)
                                last_notice = identifier
                    continue
                if not publisher or not isinstance(message, bytes) or len(message) > VIDEO_LIMIT:
                    await socket.close(1008, "Invalid video frame")
                    return
                credits = min(6.0, credits + (now - last_frame) * 64)
                last_frame = now
                if credits < 1:
                    continue
                credits -= 1
                if not video_frame_valid(message):
                    await socket.close(1008, "Invalid video frame")
                    return
                if viewer := other.get(key):
                    if viewer.accepts_lossless or message[:4] != b"RIFF":
                        viewer.frame = message
                        viewer.wake.set()

        try:
            await duplex(receive(), stream.write("watching" if publisher else "sharing"))
        except (WebSocketException, OSError, ValueError, KeyError, TypeError, AttributeError, asyncio.TimeoutError):
            pass
        finally:
            room = stream.chat_room
            if own.get(key) is stream:
                del own[key]
                if counterpart := other.get(key):
                    counterpart.notify(False)
                    if publisher and counterpart.chat_room is room:
                        self.attach_viewer(counterpart, None)
            if room is not None:
                if publisher:
                    room.publishers.discard(stream)
                    if not room.publishers:
                        self.rooms.pop((me, room.identifier), None)
                else:
                    room.viewers.discard(stream)

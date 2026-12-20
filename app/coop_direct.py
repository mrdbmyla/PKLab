from concurrent.futures import ThreadPoolExecutor
import ipaddress
import re
import secrets
import socket
import struct
import time

from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF


PACKET = struct.Struct("!QiiiiB")
PACKET_SIZE = 12 + PACKET.size + 16
GAIT_SEQUENCE_FLAG = 1 << 63
CAP_SEQUENCE_FLAG = 1 << 62
WATCH_SEQUENCE_FLAG = 1 << 61
WATCH_HOLD = 3.0
BATTLE_CAP = 6
POSE_FIELDS = ("zone", "x", "height", "z", "facing")
POSITION_LIMIT = 0x2000 << 16


def _address(value):
    if not isinstance(value, str):
        raise ValueError("Invalid host address")
    address = ipaddress.IPv4Address(value.strip())
    if address.is_unspecified or address.is_multicast or address.is_link_local or address.is_reserved:
        raise ValueError("Invalid host address")
    return str(address)


def direct_address():
    try:
        for record in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET, socket.SOCK_DGRAM):
            address = ipaddress.IPv4Address(record[4][0])
            if address.is_private and not address.is_loopback and not address.is_link_local:
                return str(address)
    except OSError:
        pass
    return "127.0.0.1"


def _invite_key(session):
    if not isinstance(session, str) or re.fullmatch(r"[a-f0-9]{32}", session) is None:
        raise ValueError("Invalid co-op session")
    return HKDF(algorithm=hashes.SHA256(), length=32, salt=None,
                info=b"PKLab BW2 direct short invitation v2").derive(bytes.fromhex(session))


def _values(pose):
    if pose is None:
        return (0, 0, 0, 0, 0)
    return tuple(pose[key] for key in POSE_FIELDS)


def _pose(values):
    zone, x, height, z, facing = values
    if values == (0, 0, 0, 0, 0):
        return None
    if not (2 <= zone <= 614 and 0 <= x < POSITION_LIMIT and 0 <= z < POSITION_LIMIT
            and -POSITION_LIMIT <= height < POSITION_LIMIT and 0 <= facing <= 3):
        raise ValueError("Invalid co-op pose")
    return dict(zip(POSE_FIELDS, values))


def _automatic_packet_values(sequence, pose, battle=False, watching=False):
    gait = pose.get("gait", 3) if pose else 3
    cap = BATTLE_CAP if battle or pose and pose.get("battle") else pose.get("cap", 7) if pose else 7
    watch = WATCH_SEQUENCE_FLAG if watching else 0
    return GAIT_SEQUENCE_FLAG | CAP_SEQUENCE_FLAG | watch | (sequence << 5) | (cap << 2) | gait, *_values(pose)


def _automatic_received_pose(number, values):
    peer = _pose(values)
    if number & GAIT_SEQUENCE_FLAG:
        gait = number & 3
        number ^= GAIT_SEQUENCE_FLAG
        if number & CAP_SEQUENCE_FLAG:
            cap = (number >> 2) & 7
            number = (number ^ CAP_SEQUENCE_FLAG) >> 5
            if peer is not None:
                if cap == BATTLE_CAP:
                    peer["battle"] = True
                elif cap < BATTLE_CAP:
                    peer["cap"] = cap
        else:
            number >>= 2
        if peer is not None and gait != 3:
            peer["gait"] = gait
    return number, peer


class LocalCoopPose:
    def __init__(self):
        self.pose = None
        self.sampled_at = 0.0
        self.gait = None
        self.battle_pose = None

    def observe(self, pose, now):
        if pose is None:
            return
        if self.pose is None or self.pose["zone"] != pose["zone"]:
            self.gait = None
        self.pose = pose
        self.sampled_at = now
        if "gait" in pose:
            self.gait = pose["gait"] if self.gait is None else max(self.gait, pose["gait"])

    def packet(self, now, battle=False):
        gait, self.gait = self.gait, None
        if battle:
            if self.battle_pose is None and self.pose is not None and now - self.sampled_at < 2:
                self.battle_pose = {**self.pose, "gait": 0, "battle": True}
            return self.battle_pose
        self.battle_pose = None
        if self.pose is None or now - self.sampled_at >= 0.18:
            return None
        if gait is None:
            return self.pose
        return {**self.pose, "gait": gait}


class PartnerPosition:
    axes = ("x", "height", "z")
    tile = 1 << 16
    walk = 3.75
    snap = 12

    def __init__(self):
        self.target = None
        self.current = None
        self.clock = 0.0
        self.rate = None
        self.changed = None
        self.running_until = self.animated_until = 0.0

    def _place(self, pose, now):
        self.current = None if pose is None else {axis: float(pose[axis]) for axis in self.axes}
        self.clock = now

    def _gap(self):
        return max(abs(self.target[axis] - self.current[axis]) for axis in ("x", "z"))

    def _advance(self, now):
        if self.target is None or self.current is None:
            return False
        dt = min(0.25, max(0.0, now - self.clock))
        self.clock = now
        gap = self._gap()
        rise = self.target["height"] - self.current["height"]
        self.current["height"] += rise * min(1.0, dt * 12)
        if gap < 1:
            self.current["x"], self.current["z"] = float(self.target["x"]), float(self.target["z"])
            return False
        rate = self.rate if self.rate and self.changed is not None and now - self.changed <= 0.6 else self.walk * self.tile
        speed = min(4 * max(rate, self.walk * self.tile), max(rate * 1.05, gap / 0.6))
        fraction = min(1.0, speed * dt / gap)
        for axis in ("x", "z"):
            self.current[axis] += (self.target[axis] - self.current[axis]) * fraction
        return True

    def receive(self, pose, now, speed):
        if pose == self.target:
            return
        previous = self.target
        if pose is None or previous is None or pose["zone"] != previous["zone"] or self.current is None:
            self.target = pose
            self.running_until = self.animated_until = 0.0
            self.rate, self.changed = None, now
            self._place(pose, now)
            return
        self._advance(now)
        self.target = pose
        distance = max(abs(pose[key] - previous[key]) for key in ("x", "z"))
        if "gait" in pose:
            if pose["gait"] == 2:
                self.running_until = now + 0.18
            if distance:
                self.animated_until = now + 0.18
            elif self.animated_until > now:
                self.animated_until = min(self.animated_until, now + 0.08)
        if distance:
            if self.changed is not None and now > self.changed and distance <= self.snap * self.tile:
                rate = min(distance / (now - self.changed), 40 * self.tile)
                self.rate = rate if self.rate is None else self.rate * 0.6 + rate * 0.4
            self.changed = now
        if self._gap() > self.snap * self.tile:
            self._place(pose, now)

    def at(self, now):
        pose = self.target
        if pose is None:
            return None
        moving = self._advance(now)
        if self.current is not None:
            pose = {**pose, **{axis: round(self.current[axis]) for axis in self.axes}}
        if "gait" in pose:
            gait = (2 if now < self.running_until else 1) if moving or now < self.animated_until else 0
            if pose["gait"] != gait:
                pose = {**pose, "gait": gait}
        return pose


STUN_HEADER = struct.Struct("!HHI12s")
STUN_COOKIE = 0x2112A442
STUN_XOR_ADDRESS = struct.Struct("!BBHI")


def _mapped_address(packet, transaction):
    if len(packet) < STUN_HEADER.size:
        return None
    kind, length, cookie, received = STUN_HEADER.unpack_from(packet)
    if (kind, cookie, received) != (0x0101, STUN_COOKIE, transaction) or length != len(packet) - STUN_HEADER.size:
        return None
    offset = STUN_HEADER.size
    while offset + 4 <= len(packet):
        attribute, size = struct.unpack_from("!HH", packet, offset)
        offset += 4
        if offset + size > len(packet):
            return None
        if attribute == 0x0020 and size == STUN_XOR_ADDRESS.size:
            _, family, port, address = STUN_XOR_ADDRESS.unpack_from(packet, offset)
            if family == 1:
                return str(ipaddress.IPv4Address(address ^ STUN_COOKIE)), port ^ (STUN_COOKIE >> 16)
        offset += (size + 3) & ~3
    return None


def _stun_server():
    return socket.getaddrinfo("stun.cloudflare.com", 3478, socket.AF_INET, socket.SOCK_DGRAM)[0][4]


def _candidate(value):
    if not isinstance(value, (tuple, list)) or len(value) != 2:
        return None
    address, port = value
    if type(port) is not int or not 1024 <= port <= 65535:
        return None
    try:
        address = _address(address)
    except ValueError:
        return None
    return address, port


class AutomaticMovement:
    def __init__(self, session, host, relay, *, udp=True, stream=None):
        self.host = host
        self.relay = relay
        self.stream = stream
        self.used_stream = False
        self.stream_wait_until = time.monotonic() + (0.45 if stream else 0)
        self.cipher = AESGCM(_invite_key(session))
        scope = b"PKLab BW2 automatic v1" + bytes.fromhex(session)
        self.outgoing = scope + (b"H" if host else b"G")
        self.incoming = scope + (b"G" if host else b"H")
        self.socket = None
        self.worker = ThreadPoolExecutor(max_workers=2, thread_name_prefix="pklab-coop-link")
        self.pending = self.lookup = self.stun = None
        self.transaction = secrets.token_bytes(12)
        self.candidates = []
        self.local_candidates = []
        self.last_udp_sequence = 0
        self.endpoints = ()
        self.endpoint = None
        self.next_relay = self.next_stun = self.received = self.received_udp = 0.0
        self.last_sequence = 0
        self.peer = None
        self.peer_battle = False
        self.peer_watch_seen = 0.0
        self.peer_direct = False
        if udp:
            try:
                self.socket = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
                self.socket.bind(("0.0.0.0", 0))
                self.socket.setblocking(False)
            except OSError:
                if self.socket is not None:
                    self.socket.close()
                self.socket = None
            else:
                self.lookup = self.worker.submit(self._discover)
        if self.stream is not None:
            self.stream.start()

    def _discover(self):
        try:
            stun = _stun_server()
        except OSError:
            stun = None
        addresses = [direct_address()]
        if stun is not None:
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as route:
                try:
                    route.connect(stun)
                    addresses.insert(0, route.getsockname()[0])
                except OSError:
                    pass
        return stun, list(dict.fromkeys(addresses))

    def close(self):
        if self.socket is not None:
            self.socket.close()
        if self.stream is not None:
            self.stream.close()
        self.worker.shutdown(wait=False, cancel_futures=True)

    def _receive(self, packet, now, endpoint=None):
        if len(packet) != PACKET_SIZE:
            return
        try:
            number, *values = PACKET.unpack(self.cipher.decrypt(packet[:12], packet[12:], self.incoming))
            watching = bool(number & WATCH_SEQUENCE_FLAG)
            number &= ~WATCH_SEQUENCE_FLAG
            flags = GAIT_SEQUENCE_FLAG | CAP_SEQUENCE_FLAG
            battle = number & flags == flags and (number >> 2) & 7 == BATTLE_CAP
            number, peer = _automatic_received_pose(number, tuple(values))
        except (InvalidTag, ValueError):
            return
        if endpoint is not None and number > self.last_udp_sequence:
            self.last_udp_sequence = number
            self.endpoint = endpoint
            self.received_udp = now
        if number > self.last_sequence:
            self.last_sequence = number
            self.peer = peer
            self.peer_battle = battle
            if watching:
                self.peer_watch_seen = now
            self.received = now

    def _send_udp(self, packet, address):
        try:
            self.socket.sendto(packet, address)
        except OSError:
            pass

    def _udp(self, packet, now):
        if self.lookup is not None and self.lookup.done():
            self.stun, addresses = self.lookup.result()
            port = self.socket.getsockname()[1]
            self.local_candidates = [(address, port) for address in addresses]
            self.candidates = self.local_candidates
            self.lookup = None
        if self.stun is not None and now >= self.next_stun:
            self.next_stun = now + 1
            self._send_udp(STUN_HEADER.pack(1, 0, STUN_COOKIE, self.transaction), self.stun)
        targets = {self.endpoint} if self._direct(now) else set(self.endpoints)
        for endpoint in targets:
            self._send_udp(packet, endpoint)
        for _ in range(24):
            try:
                received, address = self.socket.recvfrom(1024)
            except BlockingIOError:
                break
            except OSError:
                break
            if address == self.stun:
                mapped = _candidate(_mapped_address(received, self.transaction))
                if mapped is not None:
                    self.candidates = list(dict.fromkeys([*self.local_candidates, mapped]))
                    self.next_stun = now + 20
            else:
                self._receive(received, now, address)

    def _peer_status(self, response):
        self.endpoints = tuple(candidate for value in response["candidates"]
                               if (candidate := _candidate(value)) is not None)
        self.peer_direct = response["direct"]

    def _stream_exchange(self, packet, now):
        udp = self._direct(now)
        ready, incoming, status = self.stream.exchange(
            None if udp and self.peer_direct else packet, self.candidates, udp,
        )
        if status is not None:
            self._peer_status(status)
        if incoming is not None:
            self._receive(incoming, now)
        self.used_stream = ready
        return ready

    def _https(self, packet, now):
        if self.pending is not None and self.pending.done():
            try:
                response = self.pending.result()
            except (OSError, ValueError):
                self.next_relay = now + 0.4
            else:
                self._peer_status(response)
                if response["packet"]:
                    self._receive(bytes.fromhex(response["packet"]), now)
            self.pending = None
        if self.pending is None and now >= self.next_relay:
            udp = self._direct(now)
            direct = udp and self.peer_direct
            self.pending = self.worker.submit(self.relay, candidates=tuple(self.candidates), direct=udp,
                                              packet=None if direct else packet.hex())
            self.next_relay = now + (0.25 if direct else 0.06)

    def exchange(self, sequence, pose, *, battle=False, watching=False):
        now = time.monotonic()
        nonce = secrets.token_bytes(12)
        values = _automatic_packet_values(sequence, pose, battle, watching)
        packet = nonce + self.cipher.encrypt(nonce, PACKET.pack(*values), self.outgoing)
        if self.socket is not None:
            self._udp(packet, now)
        streaming = self.stream is not None and self._stream_exchange(packet, now)
        if streaming and self.pending is not None:
            self.pending.cancel()
            self.pending = None
        elif not streaming and now >= self.stream_wait_until:
            self._https(packet, now)
        return self.last_pose(pose)

    def last_pose(self, local):
        return self.peer if local and self.peer and local["zone"] == self.peer["zone"] and self.connected() else None

    def is_battling(self):
        return self.peer_battle and self.connected()

    def is_watched(self):
        return self.connected() and time.monotonic() - self.peer_watch_seen <= WATCH_HOLD

    def _direct(self, now):
        return self.received_udp > 0 and now - self.received_udp <= 0.6

    def route(self):
        if self.connected():
            if self._direct(time.monotonic()):
                return "UDP"
            return "WSS" if self.used_stream else "HTTPS"
        return None

    def connected(self):
        return self.received > 0 and time.monotonic() - self.received <= 1.5

    def wait_for_host(self, timeout=5.0):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            self.exchange(time.time_ns() // 1000, None)
            if self.connected():
                return True
            time.sleep(0.06)
        return False

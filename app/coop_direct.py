import base64
from concurrent.futures import ThreadPoolExecutor
import hmac
import ipaddress
import re
import secrets
import socket
import struct
import time
from typing import NamedTuple

from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF


PORT = 8733
PACKET = struct.Struct("!QiiiiB")
PACKET_SIZE = 12 + PACKET.size + 16
GAIT_SEQUENCE_FLAG = 1 << 63
CAP_SEQUENCE_FLAG = 1 << 62
WATCH_SEQUENCE_FLAG = 1 << 61
WATCH_HOLD = 3.0
BATTLE_CAP = 6
POSE_FIELDS = ("zone", "x", "height", "z", "facing")
POSITION_LIMIT = 0x2000 << 16
CODE_ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
BASE32_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
CODE_ENCODE = str.maketrans(BASE32_ALPHABET, CODE_ALPHABET)
CODE_DECODE = str.maketrans(CODE_ALPHABET, BASE32_ALPHABET)
CODE_ALIASES = str.maketrans({"I": "1", "L": "1", "O": "0"})
SHARED_ADDRESSES = ipaddress.IPv4Network("100.64.0.0/10")


class DirectConfig(NamedTuple):
    host: bool
    address: str
    key: bytes

    def invitation(self):
        address = ipaddress.IPv4Address(self.address).packed
        code = base64.b32encode(address + _code_check(self.key, address)).decode("ascii").translate(CODE_ENCODE)
        return code[:4] + "-" + code[4:]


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


def _code_check(key, address):
    return hmac.digest(key, b"PKLab BW2 IPv4 code v2" + address, "sha256")[:1]


def host_config(address, session):
    return DirectConfig(True, _address(address), _invite_key(session))


def guest_config(code, session):
    if not isinstance(code, str):
        raise ValueError("Invalid host invitation")
    code = code.strip()
    if re.fullmatch(r"[A-Za-z0-9_-]{48}", code):
        raw = base64.urlsafe_b64decode(code)
        return DirectConfig(False, _address(str(ipaddress.IPv4Address(raw[:4]))), raw[4:])
    short = code.upper().translate(CODE_ALIASES)
    if re.fullmatch(f"[{CODE_ALPHABET}]{{4}}-?[{CODE_ALPHABET}]{{4}}", short) is None:
        raise ValueError("Invalid host invitation")
    raw = base64.b32decode(short.replace("-", "").translate(CODE_DECODE))
    key = _invite_key(session)
    if not hmac.compare_digest(raw[4:], _code_check(key, raw[:4])):
        raise ValueError("Invalid host invitation")
    return DirectConfig(False, _address(str(ipaddress.IPv4Address(raw[:4]))), key)


def _listen_address(advertised):
    address = ipaddress.IPv4Address(advertised)
    if address.is_private or address in SHARED_ADDRESSES:
        return str(address)
    return "0.0.0.0"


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


class DirectMovement:
    def __init__(self, session, config, *, port=PORT, bind=None):
        self.config = config
        self.cipher = AESGCM(config.key)
        scope = b"PKLab BW2 direct v1" + bytes.fromhex(session)
        self.outgoing = scope + (b"H" if config.host else b"G")
        self.incoming = scope + (b"G" if config.host else b"H")
        self.endpoint = (config.address, port)
        self.socket = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.peer = None
        self.received = 0.0
        self.last_sequence = 0
        try:
            if config.host:
                self.socket.bind((bind if bind is not None else _listen_address(config.address), port))
            else:
                self.socket.connect(self.endpoint)
            self.socket.setblocking(False)
        except OSError:
            self.socket.close()
            raise

    def close(self):
        self.socket.close()

    def _packet(self, sequence, pose):
        nonce = secrets.token_bytes(12)
        return nonce + self.cipher.encrypt(nonce, PACKET.pack(sequence, *_values(pose)), self.outgoing)

    def exchange(self, sequence, pose):
        if not self.config.host:
            try:
                self.socket.send(self._packet(sequence, pose))
            except (BlockingIOError, ConnectionResetError, ConnectionRefusedError):
                pass
        for _ in range(16):
            try:
                packet, sender = self.socket.recvfrom(PACKET_SIZE + 1)
            except BlockingIOError:
                break
            except (ConnectionResetError, ConnectionRefusedError):
                continue
            if len(packet) != PACKET_SIZE or (not self.config.host and sender != self.endpoint):
                continue
            try:
                number, *values = PACKET.unpack(self.cipher.decrypt(packet[:12], packet[12:], self.incoming))
                peer = _pose(tuple(values))
            except (InvalidTag, ValueError):
                continue
            if number <= self.last_sequence or (not self.config.host and number > sequence):
                continue
            self.last_sequence = number
            self.received = time.monotonic()
            self.peer = peer
            if self.config.host:
                try:
                    self.socket.sendto(self._packet(number, pose), sender)
                except (BlockingIOError, ConnectionResetError, ConnectionRefusedError):
                    pass
        return self.last_pose(pose)

    def last_pose(self, local):
        return self.peer if local and self.peer and local["zone"] == self.peer["zone"] and self.connected() else None

    def wait_for_host(self, timeout=3.0):
        deadline = time.monotonic() + timeout
        sequence = time.time_ns() // 1000
        while time.monotonic() < deadline:
            self.exchange(sequence, None)
            if self.connected():
                return True
            sequence += 1
            time.sleep(0.10)
        return False

    def connected(self):
        return self.received > 0 and time.monotonic() - self.received <= 1.5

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


IPV6_PROBE = ("2606:4700:4700::1111", 53)
MAX_CANDIDATES = 3


def _address6(value):
    if not isinstance(value, str):
        raise ValueError("Invalid host address")
    address = ipaddress.IPv6Address(value.strip())
    if not address.is_global or address.ipv4_mapped is not None or address.sixtofour is not None or address.teredo:
        raise ValueError("Invalid host address")
    return str(address)


def global_ipv6():
    try:
        with socket.socket(socket.AF_INET6, socket.SOCK_DGRAM) as route:
            route.connect(IPV6_PROBE)
            return _address6(route.getsockname()[0].split("%")[0])
    except (OSError, ValueError):
        return None


def _offer(local, mapped, ipv6):
    ordered = ([mapped] if mapped else []) + ([ipv6] if ipv6 else []) + list(local)
    return list(dict.fromkeys(ordered))[:MAX_CANDIDATES]


def _candidate(value):
    if not isinstance(value, (tuple, list)) or len(value) != 2:
        return None
    address, port = value
    if type(port) is not int or not 1024 <= port <= 65535:
        return None
    try:
        address = _address(address)
    except ValueError:
        try:
            address = _address6(address)
        except ValueError:
            return None
    return address, port


def _endpoint(address):
    host, port = address[:2]
    try:
        return str(ipaddress.ip_address(host.split("%")[0])), port
    except ValueError:
        return host, port


class AutomaticMovement:
    def __init__(self, session, host, relay, *, udp=True, stream=None, ipv6=False):
        self.host = host
        self.relay = relay
        self.stream = stream
        self.used_stream = False
        self.stream_wait_until = time.monotonic() + (0.45 if stream else 0)
        self.cipher = AESGCM(_invite_key(session))
        scope = b"PKLab BW2 automatic v1" + bytes.fromhex(session)
        self.outgoing = scope + (b"H" if host else b"G")
        self.incoming = scope + (b"G" if host else b"H")
        self.socket = self.socket6 = None
        self.ipv6_candidate = self.mapped = None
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
                if ipv6:
                    self._open_ipv6()
                self.lookup = self.worker.submit(self._discover)
        if self.stream is not None:
            self.stream.start()

    def _open_ipv6(self):
        try:
            self.socket6 = socket.socket(socket.AF_INET6, socket.SOCK_DGRAM)
            self.socket6.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
            self.socket6.bind(("::", 0))
            self.socket6.setblocking(False)
        except (OSError, AttributeError):
            if self.socket6 is not None:
                self.socket6.close()
            self.socket6 = None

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
        return stun, list(dict.fromkeys(addresses)), global_ipv6() if self.socket6 is not None else None

    def close(self):
        if self.socket is not None:
            self.socket.close()
        if self.socket6 is not None:
            self.socket6.close()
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
        sender = self.socket6 if ":" in address[0] else self.socket
        if sender is None:
            return
        try:
            sender.sendto(packet, address)
        except OSError:
            pass

    def _offer_candidates(self):
        self.candidates = _offer(self.local_candidates, self.mapped, self.ipv6_candidate)

    def _udp(self, packet, now):
        if self.lookup is not None and self.lookup.done():
            self.stun, addresses, ipv6 = self.lookup.result()
            port = self.socket.getsockname()[1]
            self.local_candidates = [(address, port) for address in addresses]
            if ipv6 is not None and self.socket6 is not None:
                self.ipv6_candidate = (ipv6, self.socket6.getsockname()[1])
            self._offer_candidates()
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
                    self.mapped = mapped
                    self._offer_candidates()
                    self.next_stun = now + 20
            else:
                self._receive(received, now, address)
        if self.socket6 is not None:
            for _ in range(24):
                try:
                    received, address = self.socket6.recvfrom(1024)
                except OSError:
                    break
                self._receive(received, now, _endpoint(address))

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

import base64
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


class PartnerPosition:
    axes = ("x", "height", "z")

    def __init__(self):
        self.target = None
        self.origin = None
        self.started = 0.0
        self.ends = 0.0

    def receive(self, pose, now, speed):
        if pose == self.target:
            return
        previous = self.target
        origin = self.at(now)
        previous_at = self.started
        self.target = pose
        self.started = now
        self.ends = now
        self.origin = pose
        if pose is None or previous is None or pose["zone"] != previous["zone"]:
            return
        distance = max(abs(pose[key] - previous[key]) for key in ("x", "z"))
        if distance > (7 << 16):
            return
        self.origin = origin
        lo, hi = (0.055, 0.10) if speed > 1 else (0.075, 0.15)
        self.ends = now + min(hi, max(lo, now - previous_at))

    def at(self, now):
        if self.target is None or now >= self.ends:
            return self.target
        fraction = max(0.0, now - self.started) / (self.ends - self.started)
        return {**self.target, **{
            axis: round(self.origin[axis] + (self.target[axis] - self.origin[axis]) * fraction)
            for axis in self.axes
        }}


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

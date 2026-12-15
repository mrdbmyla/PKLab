import struct
import time
from threading import Lock
from typing import NamedTuple

from bw2_coop_rom import MOVE_CODE, REMOVE_CODE, SPAWN_CODE, verified_bw2_rom
from nds_mem import MEMORY_ACCESS_ERRORS


ROM_SHA256 = "a21dc750a0a0794d70f4298083a8359182f130bf3e20b805f21ff487f97a3498"
FRAME_CALL = 0x02005342
FRAME_TARGET = 0x02013424
SCRATCH = 0x02003000
REQUEST = SCRATCH + 0x100
PAYLOAD = REQUEST + 0x24
SCRATCH_SIZE = 0x160
GAME_SYSTEM = 0x021DBC9C
ACTOR_TEMPLATE = 0x021CFCF4
SPAWN = 0x021668A5
MOVE = 0x02167BFD
REMOVE = 0x02166971
PARTNER_ID = 0xFD


class BW2Revision(NamedTuple):
    digest: str
    code: bytes
    field_marker: int
    actor_template: int
    spawn: int
    move: int
    remove: int


BW2_REVISIONS = {
    "POKEMON W2": BW2Revision(ROM_SHA256, b"IRDF", 0x021804F8, ACTOR_TEMPLATE, SPAWN, MOVE, REMOVE),
    "POKEMON B2": BW2Revision(
        "693c009dc031e74d01e00385f7156386c457640ebf800e1a04629e1e07aa7d37",
        b"IREF", 0x021804D8, 0x021CFCE0, 0x02166885, 0x02167BDD, 0x02166951,
    ),
}


def coop_rom_game(path):
    revision = verified_bw2_rom(path)
    return revision.game if revision else None


def _thumb_bl(origin, target):
    delta = target - origin - 4
    return struct.pack("<HH", 0xF000 | ((delta >> 12) & 0x7FF), 0xF800 | ((delta >> 1) & 0x7FF))


ORIGINAL_FRAME_CALL = _thumb_bl(FRAME_CALL, FRAME_TARGET)
PARTNER_FRAME_CALL = _thumb_bl(FRAME_CALL, SCRATCH)


def _hook_code(system_address=GAME_SYSTEM):
    code = bytearray()
    labels = {}
    branches = []
    literals = []

    def op(value):
        code.extend(struct.pack("<H", value))

    def branch(condition, label):
        branches.append((len(code), condition, label))
        op(0)

    def literal(register, label):
        literals.append((len(code), register, label))
        op(0)

    def mark(label):
        labels[label] = len(code)

    op(0xB508)
    op(0xB43F)
    literal(4, "request")
    op(0x6825)
    op(0x2D01)
    branch(1, "resume")

    literal(0, "system")
    op(0x6800)
    op(0x2800)
    branch(0, "reject")
    op(0x6940)
    op(0x69E1)
    op(0x4288)
    branch(1, "reject")
    op(0x30E8)
    op(0x6800)
    op(0x6A21)
    op(0x4288)
    branch(1, "reject")

    op(0x2504)
    op(0x6025)
    op(0x6860)
    op(0x68A1)
    op(0x68E2)
    op(0x6923)
    op(0x4798)
    op(0x6160)
    op(0x2502)
    branch(None, "acknowledge")
    mark("reject")
    op(0x2503)
    mark("acknowledge")
    op(0x6025)
    mark("resume")
    op(0xBC3F)
    code.extend(_thumb_bl(SCRATCH + len(code), FRAME_TARGET))
    op(0xBD08)
    if len(code) % 4:
        op(0x46C0)
    mark("request")
    code.extend(struct.pack("<I", REQUEST))
    mark("system")
    code.extend(struct.pack("<I", system_address))

    for offset, register, label in literals:
        delta = labels[label] - ((offset + 4) & ~3)
        struct.pack_into("<H", code, offset, 0x4800 | (register << 8) | (delta >> 2))
    for offset, condition, label in branches:
        delta = (labels[label] - offset - 4) >> 1
        instruction = 0xE000 | (delta & 0x7FF) if condition is None else 0xD000 | (condition << 8) | (delta & 0xFF)
        struct.pack_into("<H", code, offset, instruction)
    return bytes(code)


class BW2PartnerMotion:
    axes = ("x", "height", "z")
    stale_after = 1.5

    def __init__(self):
        self.target = None
        self.origin = None
        self.sequence = None
        self.received_at = None
        self.sample_at = None
        self.segment_start = 0.0
        self.duration = 0.1

    def accept(self, peer, now, speed=1):
        previous_received = self.received_at
        self.received_at = now
        if peer is None:
            self.target = self.origin = self.sequence = self.sample_at = None
            return
        if self.sequence is not None and peer["sequence"] <= self.sequence:
            return

        next_pose = {key: peer[key] for key in ("zone", "facing", *self.axes)}
        current = self.pose(now)
        previous = self.target
        previous_sample = self.sample_at
        self.sample_at = now
        self.sequence = peer["sequence"]
        if next_pose == previous:
            return

        self.segment_start = now
        self.target = next_pose
        if (previous is None or next_pose["zone"] != previous["zone"]
                or now - previous_received >= self.stale_after):
            self.origin = next_pose
            return
        distance = max(abs(next_pose[key] - previous[key]) for key in ("x", "z"))
        fast = speed > 1 or distance > (2 << 16)
        if distance > ((8 if fast else 3) << 16):
            self.origin = next_pose
            return
        self.origin = current
        lower, upper = (0.055, 0.15) if fast else (0.10, 0.35)
        self.duration = max(lower, min(upper, now - previous_sample))

    def pose(self, now):
        if self.target is None or now - self.received_at >= self.stale_after:
            return None
        fraction = min(1.0, max(0.0, (now - self.segment_start) / self.duration))
        return {
            **self.target,
            **{axis: round(self.origin[axis] + (self.target[axis] - self.origin[axis]) * fraction)
               for axis in self.axes},
        }


class BW2Partner:
    scratch_size = SCRATCH_SIZE

    def __init__(self, reader, rom_path):
        self.revision = verified_bw2_rom(rom_path)
        if self.revision is None or self.revision.game != reader.key:
            raise ValueError("The partner adapter requires a compatible Black 2 or White 2 ROM")
        reader.coop_revision = self.revision
        self.reader = reader
        self.actor = None
        self.scene = None
        self.frame_lock = Lock()
        self.installed_hook = None

    def _read(self, address, size):
        if not self.reader.in_ram(address) or not self.reader.in_ram(address + size - 1):
            raise ValueError("Invalid DS address")
        try:
            return self.reader.pm.read_bytes(self.reader.host(address), size)
        except MEMORY_ACCESS_ERRORS as error:
            raise RuntimeError("The BW2 memory read was interrupted") from error

    def _write(self, address, data):
        if not self.reader.in_ram(address) or not self.reader.in_ram(address + len(data) - 1):
            raise ValueError("Invalid DS address")
        try:
            self.reader.pm.write_bytes(self.reader.host(address), data, len(data))
        except MEMORY_ACCESS_ERRORS as error:
            raise RuntimeError("The BW2 memory write was interrupted") from error

    def _word(self, address):
        return struct.unpack("<I", self._read(address, 4))[0]

    def _call(self, scene, function, actor, payload=b"", direction=0):
        with self.frame_lock:
            return self._call_in_frame(scene, function, actor, payload, direction)

    def _clear_frame(self):
        if self.installed_hook is None:
            return
        if self._read(SCRATCH, len(self.installed_hook)) != self.installed_hook:
            self.installed_hook = None
            return
        frame_call = self._read(FRAME_CALL, 4)
        if frame_call == PARTNER_FRAME_CALL:
            self._write(FRAME_CALL, ORIGINAL_FRAME_CALL)
        elif frame_call != ORIGINAL_FRAME_CALL:
            return
        status = self._word(REQUEST)
        if status == 1:
            self._write(REQUEST, bytes(4))
        elif status == 4:
            return
        time.sleep(0.04)
        if self._word(REQUEST) in (1, 4):
            return
        if self._read(SCRATCH, len(self.installed_hook)) == self.installed_hook:
            self._write(SCRATCH, bytes(self.scratch_size))
        self.installed_hook = None

    def _call_in_frame(self, scene, function, actor, payload, direction):
        self._clear_frame()
        if len(payload) > self.scratch_size - (PAYLOAD - SCRATCH):
            raise ValueError("White 2 command is too large")
        if (self.installed_hook is not None or self._read(FRAME_CALL, 4) != ORIGINAL_FRAME_CALL
                or self._read(SCRATCH, self.scratch_size) != bytes(self.scratch_size)):
            raise RuntimeError("The White 2 frame hook is unavailable")
        field, zone = scene
        command = struct.pack("<9I", 0, actor, PAYLOAD, direction, function, 0, 0, field, zone)
        system_address = self.reader.coop_system_address
        if system_address is None or self._word(self._word(system_address) + 0x14) != field:
            raise RuntimeError("The BW2 system pointer changed")
        routines = {
            self.revision.spawn: SPAWN_CODE, self.revision.move: MOVE_CODE, self.revision.remove: REMOVE_CODE,
        }
        if function != PAYLOAD | 1:
            signature = routines.get(function)
            if signature is None or self._read(function & ~1, len(signature)) != signature:
                raise RuntimeError("The BW2 actor routine changed")
        hook = _hook_code(system_address)
        self._write(SCRATCH, hook)
        self.installed_hook = hook
        try:
            self._write(REQUEST, command + payload)
            self._write(FRAME_CALL, PARTNER_FRAME_CALL)
            self._write(REQUEST, struct.pack("<I", 1))
            end = time.monotonic() + 1
            while time.monotonic() < end:
                status = self._word(REQUEST)
                if status == 2:
                    return self._word(REQUEST + 20)
                if status == 3:
                    raise RuntimeError("The White 2 scene changed")
                time.sleep(0.01)
            raise RuntimeError("The White 2 frame hook did not finish")
        finally:
            self._clear_frame()

    def _owned(self):
        return (self.actor is not None
                and self._word(self.actor) & 1
                and struct.unpack("<H", self._read(self.actor + 8, 2))[0] == PARTNER_ID)

    def update(self, pose):
        active = self.reader.read_coop_field()
        if active is None:
            return
        field, local_actor, local_pose = active
        scene = (field, local_pose["zone"])
        if self.scene != scene:
            self.actor = None
        self.scene = scene
        if pose is None or pose["zone"] != scene[1]:
            if self._owned():
                self._call(scene, self.revision.remove, self.actor)
            self.actor = None
            return
        x, height, z, direction = (pose[key] for key in ("x", "height", "z", "facing"))
        if any(type(value) is not int for value in (x, height, z, direction)):
            raise ValueError("Invalid White 2 partner position")
        bound = 0x2000 << 16
        if not (0 <= x < bound and 0 <= z < bound and -bound <= height < bound and 0 <= direction <= 3):
            raise ValueError("Invalid White 2 partner position")
        if not self._owned():
            manager = self._word(local_actor + 0x88)
            if manager != self._word(field + 0x40):
                raise RuntimeError("The White 2 actor manager changed")
            count = struct.unpack("<H", self._read(manager + 4, 2))[0]
            slots = self._word(manager + 0x1C)
            if not 1 <= count <= 64 or not slots <= local_actor < slots + 0x100 * count:
                raise RuntimeError("Invalid White 2 actor slots")
            entries = self._read(slots, count * 0x100)
            actors = [struct.unpack_from("<I4xH", entries, offset) for offset in range(0, len(entries), 0x100)]
            if any(flags & 1 and actor_id == PARTNER_ID for flags, actor_id in actors):
                raise RuntimeError("The White 2 partner slot is already occupied")
            if all(flags & 1 for flags, _ in actors):
                raise RuntimeError("The White 2 actor manager is full")
            descriptor = bytearray(self._read(self.revision.actor_template, 36))
            if descriptor[:4] != bytes.fromhex("ff00e700"):
                raise RuntimeError("The White 2 actor template changed")
            struct.pack_into("<H", descriptor, 0, PARTNER_ID)
            struct.pack_into("<H", descriptor, 0xC, direction)
            struct.pack_into("<HHi", descriptor, 0x1C, x >> 16, z >> 16, height)
            actor = self._call(scene, self.revision.spawn, manager, descriptor)
            if not slots <= actor < slots + 0x100 * count or (actor - slots) % 0x100:
                raise RuntimeError("The White 2 actor could not be created")
            self.actor = actor
            if not self._owned():
                self.actor = None
                raise RuntimeError("The White 2 partner actor was not initialized")
        position = struct.pack("<3i", x, height, z)
        if self._read(self.actor + 0x44, 12) != position or self._read(self.actor + 0x18, 2) != struct.pack("<H", direction):
            self._call(scene, self.revision.move, self.actor, position, direction)


White2Partner = BW2Partner

import struct
import time
from typing import NamedTuple

from bw2_coop_rom import MOVE_CODE, REMOVE_CODE, SPAWN_CODE, verified_bw2_rom
from nds_mem import MEMORY_ACCESS_ERRORS


ROM_SHA256 = "a21dc750a0a0794d70f4298083a8359182f130bf3e20b805f21ff487f97a3498"
FRAME_CALL = 0x02005342
FRAME_TARGET = 0x02013424
SCRATCH = 0x02003000
COMPARE_ADDRESS = SCRATCH + 0x80
SYSTEM_SLOT = SCRATCH + 0xFC
REQUEST = SCRATCH + 0x100
PAYLOAD = REQUEST + 0x24
SCRATCH_SIZE = 0x160
GAME_SYSTEM = 0x021DBC9C
ACTOR_TEMPLATE = 0x021CFCF4
SPAWN = 0x021668A5
MOVE = 0x02167BFD
REMOVE = 0x02166971
PARTNER_ID = 0xFD
PARTY_ACTOR_IDS = range(PARTNER_ID - 3, PARTNER_ID + 1)
IDLE_ANIMATION = 0
WALK_ANIMATION = 1
RUN_ANIMATION = 2
NATIVE_ANIMATIONS = (0, 3, 10)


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
COMPARE_STORE = struct.pack(
    "<18H", 0xB5F0, 0x0003, 0x0014, 0xCBE0, 0x682F, 0x42B7, 0xD107, 0x3C01,
    0xD1F9, 0xC8E0, 0x602F, 0x3A01, 0xD1FB, 0x2001, 0xBDF0, 0x2000, 0xBDF0, 0x46C0,
)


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
    if system_address == SYSTEM_SLOT:
        op(0x6800)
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
    op(0x69A0)
    op(0x2800)
    branch(0, "moved")
    op(0x3801)
    op(0x6861)
    op(0x8548)
    mark("moved")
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


STATIC_CODE = _hook_code(SYSTEM_SLOT).ljust(COMPARE_ADDRESS - SCRATCH, b"\0") + COMPARE_STORE


class BW2Partner:
    scratch_size = SCRATCH_SIZE

    def __init__(self, reader, rom_path, *, partner_id=PARTNER_ID):
        self.revision = verified_bw2_rom(rom_path)
        if self.revision is None or self.revision.game != reader.key:
            raise ValueError("The partner adapter requires a compatible Black 2 or White 2 ROM")
        reader.coop_revision = self.revision
        self.reader = reader
        self.static = getattr(reader, "coop_static", False)
        self.partner_id = partner_id
        self.actor = None
        self.scene = None
        self.installed_hook = None
        self.queued_pose = None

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

    def _resident_hook(self):
        system_address = self.reader.coop_system_address
        if system_address is None or self._read(FRAME_CALL, 4) != PARTNER_FRAME_CALL:
            return None
        hook = STATIC_CODE if self.static else _hook_code(system_address)
        return hook if self._read(SCRATCH, len(hook)) == hook else None

    def _clear_frame(self):
        if self.static:
            return
        if self.installed_hook is None:
            self.installed_hook = self._resident_hook()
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

    def _call(self, scene, function, actor, payload=b"", direction=0):
        self._clear_frame()
        self.queued_pose = None
        if len(payload) > self.scratch_size - (PAYLOAD - SCRATCH):
            raise ValueError("White 2 command is too large")
        if self.static:
            if self._resident_hook() is None or self._word(REQUEST) not in (0, 2, 3):
                raise RuntimeError("The BW2 static frame hook is unavailable")
        elif (self.installed_hook is not None or self._read(FRAME_CALL, 4) != ORIGINAL_FRAME_CALL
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
        if function != (COMPARE_ADDRESS if self.static else PAYLOAD) | 1:
            signature = routines.get(function)
            if signature is None or self._read(function & ~1, len(signature)) != signature:
                raise RuntimeError("The BW2 actor routine changed")
        if self.static:
            self._write(SYSTEM_SLOT, struct.pack("<I", system_address))
        else:
            hook = _hook_code(system_address)
            self._write(SCRATCH, hook)
            self.installed_hook = hook
        try:
            self._write(REQUEST, command + payload)
            if not self.static:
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
            if self.static and self._resident_hook() is not None and self._word(REQUEST) == 1:
                self._write(REQUEST, bytes(4))
            raise RuntimeError("The White 2 frame hook did not finish")
        finally:
            self._clear_frame()

    def _install_move_hook(self, system_address):
        hook = _hook_code(system_address)
        frame_call = self._read(FRAME_CALL, 4)
        if (self.installed_hook is None and frame_call in (ORIGINAL_FRAME_CALL, PARTNER_FRAME_CALL)
                and self._read(SCRATCH, len(hook)) == hook):
            routine = self.revision.move
            if self._read(routine & ~1, len(MOVE_CODE)) != MOVE_CODE:
                raise RuntimeError("The BW2 actor routine changed")
            self.installed_hook = hook
        if self.installed_hook != hook or frame_call != PARTNER_FRAME_CALL:
            self._clear_frame()
            self.queued_pose = None
            if (self.installed_hook is not None or self._read(FRAME_CALL, 4) != ORIGINAL_FRAME_CALL
                    or self._read(SCRATCH, self.scratch_size) != bytes(self.scratch_size)):
                return False
            routine = self.revision.move
            if self._read(routine & ~1, len(MOVE_CODE)) != MOVE_CODE:
                raise RuntimeError("The BW2 actor routine changed")
            self._write(SCRATCH, hook)
            self.installed_hook = hook
            self._write(FRAME_CALL, PARTNER_FRAME_CALL)
        elif self._read(SCRATCH, len(hook)) != hook:
            return False
        return True

    def _queue_move(self, scene, pose):
        x, height, z, direction, *animation = pose
        gait = animation[0] if animation else IDLE_ANIMATION
        native_gait = NATIVE_ANIMATIONS[gait]
        system_address = self.reader.coop_system_address
        if system_address is None or self._word(self._word(system_address) + 0x14) != scene[0]:
            return False
        if self.static:
            if self._resident_hook() is None or self._read(self.revision.move & ~1, len(MOVE_CODE)) != MOVE_CODE:
                return False
        elif not self._install_move_hook(system_address):
            return False
        status = self._word(REQUEST)
        if status not in (0, 2, 3):
            return False
        if status == 2 and pose == self.queued_pose:
            return True
        command = struct.pack("<9I3i", 0, self.actor, PAYLOAD, direction, self.revision.move, 0, native_gait + 1, *scene,
                              x, height, z)
        if self.static:
            self._write(SYSTEM_SLOT, struct.pack("<I", system_address))
        self._write(REQUEST, command)
        self._write(REQUEST, struct.pack("<I", 1))
        self.queued_pose = pose
        return True

    def _actor_slots(self, field, local_actor):
        manager = self._word(local_actor + 0x88)
        if manager != self._word(field + 0x40):
            raise RuntimeError("The White 2 actor manager changed")
        count = struct.unpack("<H", self._read(manager + 4, 2))[0]
        slots = self._word(manager + 0x1C)
        if not 1 <= count <= 64 or not slots <= local_actor < slots + 0x100 * count:
            raise RuntimeError("Invalid White 2 actor slots")
        return manager, slots, count, self._read(slots, count * 0x100)

    def _partner_template(self):
        descriptor = bytearray(self._read(self.revision.actor_template, 36))
        if descriptor[:4] != bytes.fromhex("ff00e700"):
            raise RuntimeError("The White 2 actor template changed")
        return descriptor

    def _is_coop_actor(self, entries, offset, slots, manager, local_actor, template):
        graphics = struct.unpack_from("<H", entries, offset + 0xC)[0]
        renderer, owner = struct.unpack_from("<II", entries, offset + 0x84)
        return (slots + offset != local_actor and graphics == struct.unpack_from("<H", template, 2)[0]
                and owner == manager and self.reader.in_ram(renderer))

    def remove_untracked(self, keep):
        active = self.reader.read_coop_field()
        if active is None:
            return
        field, local_actor, local_pose = active
        scene = field, local_pose["zone"]
        if self._resident_hook() is not None and self._word(REQUEST) in (1, 4):
            return
        manager, slots, _, entries = self._actor_slots(field, local_actor)
        template = self._partner_template()
        seen = set()
        for offset in range(0, len(entries), 0x100):
            if not entries[offset] & 1:
                continue
            actor_id = struct.unpack_from("<H", entries, offset + 8)[0]
            if actor_id not in PARTY_ACTOR_IDS or not self._is_coop_actor(entries, offset, slots, manager,
                                                                         local_actor, template):
                continue
            if actor_id in keep and actor_id not in seen:
                seen.add(actor_id)
                continue
            current = self.reader.read_coop_field()
            if current is None or (current[0], current[2]["zone"]) != scene:
                return
            address = slots + offset
            live = self._read(address, 0x100)
            if (live[0] & 1 and struct.unpack_from("<H", live, 8)[0] == actor_id
                    and self._is_coop_actor(live, 0, address, manager, local_actor, template)):
                self._call(scene, self.revision.remove, address)
                return

    def _owned(self):
        return (self.actor is not None
                and self._word(self.actor) & 1
                and struct.unpack("<H", self._read(self.actor + 8, 2))[0] == getattr(self, "partner_id", PARTNER_ID))

    def update(self, pose):
        active = self.reader.read_coop_field()
        if active is None:
            return False
        field, local_actor, local_pose = active
        scene = (field, local_pose["zone"])
        if self.scene != scene:
            self._clear_frame()
            self.queued_pose = None
            self.actor = None
        self.scene = scene
        if pose is None or pose["zone"] != scene[1]:
            if self._owned():
                self._call(scene, self.revision.remove, self.actor)
            self._clear_frame()
            self.queued_pose = None
            self.actor = None
            return True
        x, height, z, direction = (pose[key] for key in ("x", "height", "z", "facing"))
        if any(type(value) is not int for value in (x, height, z, direction)):
            raise ValueError("Invalid White 2 partner position")
        gait = pose.get("gait", IDLE_ANIMATION)
        if type(gait) is not int or not IDLE_ANIMATION <= gait <= RUN_ANIMATION:
            raise ValueError("Invalid BW2 partner animation")
        bound = 0x2000 << 16
        if not (0 <= x < bound and 0 <= z < bound and -bound <= height < bound and 0 <= direction <= 3):
            raise ValueError("Invalid White 2 partner position")
        if not self._owned():
            manager, slots, count, entries = self._actor_slots(field, local_actor)
            descriptor = self._partner_template()
            offsets = range(0, len(entries), 0x100)
            active = [offset for offset in offsets if entries[offset] & 1]
            partners = [offset for offset in active
                        if struct.unpack_from("<H", entries, offset + 8)[0] == getattr(self, "partner_id", PARTNER_ID)]
            if partners:
                if len(partners) != 1:
                    raise RuntimeError("The White 2 partner slot is ambiguous")
                offset = partners[0]
                actor = slots + offset
                if not self._is_coop_actor(entries, offset, slots, manager, local_actor, descriptor):
                    raise RuntimeError("The White 2 partner slot is already occupied")
                self.actor = actor
                self.queued_pose = None
                return self._queue_move(scene, (x, height, z, direction, gait))
            if len(active) == count:
                raise RuntimeError("The White 2 actor manager is full")
            struct.pack_into("<H", descriptor, 0, getattr(self, "partner_id", PARTNER_ID))
            struct.pack_into("<H", descriptor, 0xC, direction)
            struct.pack_into("<HHi", descriptor, 0x1C, x >> 16, z >> 16, height)
            actor = self._call(scene, self.revision.spawn, manager, descriptor)
            if not slots <= actor < slots + 0x100 * count or (actor - slots) % 0x100:
                raise RuntimeError("The White 2 actor could not be created")
            self.actor = actor
            if not self._owned():
                self.actor = None
                raise RuntimeError("The White 2 partner actor was not initialized")
        return self._queue_move(scene, (x, height, z, direction, gait))


White2Partner = BW2Partner

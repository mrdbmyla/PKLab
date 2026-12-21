import json
import os
from pathlib import Path
import shutil
import struct
import tempfile

from bw2_coop_actor import (
    BW2_REVISIONS, FRAME_CALL, ORIGINAL_FRAME_CALL, PARTNER_FRAME_CALL, SCRATCH, SCRATCH_SIZE, STATIC_CODE, _hook_code,
)
from bw2_coop_rom import _arm9_code, _file_version, verified_bw2_rom
import melonds_states
from nds_rebuild import blz_compress, crc16


LOAD = 0x02004000
AUTOLOAD = struct.pack(
    "<16I", 0x01FF8000, 0x13A0, 0x01FF8000, 0, 0x02FE0000, 0xA0, 0x02FE0000, 0x20,
    0x02400000, 0x20, 0x02400000, 0, 0x06898000, 0x20, 0x06898000, 0,
)


def static_arm9(code, module):
    start, end, source, bss = struct.unpack_from("<4I", code, module)
    call = FRAME_CALL - LOAD
    if (module != 0xFB0 or end != LOAD + len(code) or start != end - len(AUTOLOAD)
            or source != start - 0x1480 or source != bss or code[-64:] != AUTOLOAD
            or code[call:call+4] != ORIGINAL_FRAME_CALL):
        raise ValueError("Unexpected BW2 ARM9 autoload layout")
    result = bytearray(code[:-64])
    result[call:call+4] = PARTNER_FRAME_CALL
    result.extend(STATIC_CODE.ljust(0x100, b"\0"))
    result.extend(AUTOLOAD)
    result.extend(struct.pack("<4I", SCRATCH, 0x100, 0, 0x700))
    struct.pack_into("<II", result, module, start + 0x100, end + 0x110)
    return result


def static_state(ram):
    return bool(ram and ram[0x5342:0x5346] == PARTNER_FRAME_CALL
                and ram[0x3000:0x3000+len(STATIC_CODE)] == STATIC_CODE)


def patched_state(rom, state, read_ram):
    with open(rom, "rb") as source:
        game = source.read(12).rstrip(b"\0 ").decode("ascii", "replace")
    return game in BW2_REVISIONS and static_state(read_ram(state, game))


def _upgraded_state(rom, state):
    state = Path(state)
    if not melonds_states.matches(state):
        return None
    with open(rom, "rb") as source:
        game = source.read(12).rstrip(b"\0 ").decode("ascii", "replace")
    if game not in BW2_REVISIONS:
        return None
    data = bytearray(state.read_bytes())
    if len(data) < 12:
        return None
    magic, major, _, length = struct.unpack_from("<4sHHI", data)
    if magic != b"MELN" or major not in (12, 13) or length != len(data):
        return None
    found = data.find(game.encode() + b"\0", 0x3FFE00, 0x401000)
    ram = found - 0x3FFE00
    if found < 0 or ram > 0x1000 or len(data) < ram + 0x400000:
        return None
    call, scratch = ram + FRAME_CALL - 0x02000000, ram + SCRATCH - 0x02000000
    area = data[scratch:scratch + SCRATCH_SIZE]
    live = _hook_code()[:-4]
    if not (data[call:call + 4] == ORIGINAL_FRAME_CALL and not any(area)
            or data[call:call + 4] == PARTNER_FRAME_CALL and area.startswith(live)):
        return None
    data[scratch:scratch + SCRATCH_SIZE] = STATIC_CODE.ljust(SCRATCH_SIZE, b"\0")
    data[call:call + 4] = PARTNER_FRAME_CALL
    return data


def _write_state(state, data, stamp):
    temp = state.with_name(state.name + ".jit_tmp")
    try:
        with temp.open("wb") as output:
            output.write(data)
            output.flush()
            os.fsync(output.fileno())
        os.utime(temp, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
        os.replace(temp, state)
    finally:
        temp.unlink(missing_ok=True)


def _replace_state(state, data):
    state = Path(state)
    stamp = state.stat()
    backup = state.with_name(state.name + ".avant_jit")
    shutil.copy2(state, backup)
    _write_state(state, data, stamp)
    try:
        melonds_states.seal(state)
    except (OSError, ValueError):
        _write_state(state, backup.read_bytes(), backup.stat())
        raise


def recover_state(state):
    if not state:
        return
    state = Path(state)
    backup = state.with_name(state.name + ".avant_jit")
    try:
        if not backup.is_file() or not state.is_file() or melonds_states.matches(state):
            return
        now, old = state.stat(), backup.stat()
        if (now.st_size, now.st_mtime_ns) != (old.st_size, old.st_mtime_ns):
            return
        manifest = json.loads(melonds_states._metadata(state).read_text(encoding="utf-8"))
        if manifest.get("state") == melonds_states._sha(backup):
            _write_state(state, backup.read_bytes(), backup.stat())
    except (OSError, ValueError, AttributeError):
        pass


def for_launch(rom, base, bw2_coop, state, read_ram):
    if state:
        if patched_state(rom, state, read_ram):
            return prepare(rom, base)
        if not bw2_coop or os.environ.get("PKLAB_BW2_JIT") == "0":
            return None
        try:
            data = _upgraded_state(rom, state)
            if data is None:
                return None
            folder = prepare(rom, base)
        except (OSError, ValueError, IndexError, struct.error, OverflowError):
            return None
        try:
            _replace_state(state, data)
        except (OSError, ValueError):
            folder.cleanup()
            return None
        return folder
    if bw2_coop and os.environ.get("PKLAB_BW2_JIT") != "0":
        try:
            return prepare(rom, base)
        except (OSError, ValueError, IndexError, struct.error, OverflowError):
            return None
    return None


def _patch_copy(path):
    with path.open("r+b") as output:
        image = bytearray(output.read(0x77800))
        offset, entry, load, size = struct.unpack_from("<4I", image, 0x20)
        if ((offset, entry, load) != (0x4000, 0x02004800, LOAD)
                or not 0 < size <= len(image) - offset
                or struct.unpack_from("<I", image, 0x50)[0] != len(image)
                or image[offset+size:] != b"\xff" * (len(image) - offset - size)):
            raise ValueError("Unexpected BW2 ARM9 storage")
        code, module, _, _ = _arm9_code(image)
        expected = static_arm9(code, module)
        packed = blz_compress(expected, min_prefix=0x4000)
        if not packed or offset + len(packed) > len(image):
            raise ValueError("BW2 ARM9 does not fit")
        struct.pack_into("<I", expected, module + 0x14, LOAD + len(packed))
        image[offset:] = packed.ljust(len(image) - offset, b"\xff")
        struct.pack_into("<I", image, offset + module + 0x14, LOAD + len(packed))
        struct.pack_into("<I", image, 0x2C, len(packed))
        struct.pack_into("<H", image, 0x15E, crc16(image[:0x15E]))
        output.seek(0)
        output.write(image)
        output.flush()
        os.fsync(output.fileno())
    with path.open("rb") as source:
        actual = source.read(len(image))
    if actual != image or _arm9_code(actual)[0] != expected:
        raise ValueError("Invalid BW2 ARM9 readback")


def prepare(rom, base):
    rom = Path(rom)
    fingerprint = _file_version(rom.stat())
    revision = verified_bw2_rom(rom)
    if not revision or revision.code != BW2_REVISIONS[revision.game].code:
        raise ValueError("Unsupported BW2 revision")
    folder = tempfile.TemporaryDirectory(prefix="bw2-", dir=base, ignore_cleanup_errors=True)
    try:
        target = Path(folder.name) / rom.name
        shutil.copyfile(rom, target)
        if _file_version(rom.stat()) != fingerprint or verified_bw2_rom(target) != revision:
            raise ValueError("BW2 ROM changed during preparation")
        _patch_copy(target)
        return folder
    except BaseException:
        folder.cleanup()
        raise

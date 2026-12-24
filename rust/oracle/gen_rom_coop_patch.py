import contextlib
import hashlib
import json
import os
import struct
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "app"))

import bw2_coop_actor as A
import bw2_coop_patch as P

GOLDEN = ROOT / "rust" / "crates" / "pklab-rom" / "tests" / "golden" / "coop_patch.json"
WORK = ROOT / "_3dstest" / "rust_proto" / "save"
TITLE = 0x3FFE00
HOOKS = {"live": A._hook_code(), "other": A._hook_code(0x21DBC80), "static": A.STATIC_CODE}


def sha(data):
    return hashlib.sha256(bytes(data)).hexdigest()


def attempt(call):
    try:
        return {"ok": call()}
    except (OSError, ValueError, IndexError, struct.error, OverflowError) as error:
        return {"error": str(error) if type(error) is ValueError else None}


def filler(size, seed):
    out, word = bytearray(), seed
    while len(out) < size:
        word = (word * 1103515245 + 12345) & 0x7FFFFFFF
        out += bytes([word >> 16 & 0xFF]) * (1 + (word >> 24) % 9)
    return out[:size]


def edit(data, edits):
    for at, value in edits:
        at = at + len(data) if at < 0 else at
        data[at:at + len(value) // 2] = bytes.fromhex(value)
    return data


def code_of(size, seed):
    code = filler(size, seed) if seed else bytearray(size)
    table = P.LOAD + size - 64
    struct.pack_into("<8I", code, 0xFB0, table, table + 64, table - 0x1480, table - 0x1480, 0, 0, 0, 0xDEC00621)
    code[-64:] = P.AUTOLOAD
    code[0x1342:0x1346] = A.ORIGINAL_FRAME_CALL
    return code


def image_of(size, seed, total=0x77800):
    code = code_of(size, seed)
    image = bytearray(0x4000) + code
    image += b"\xff" * (total - len(image))
    struct.pack_into("<4I", image, 0x20, 0x4000, 0x2004800, 0x2004000, len(code))
    struct.pack_into("<I", image, 0x50, len(image))
    return image


def word(value):
    return struct.pack("<I", value & 0xFFFFFFFF).hex()


def arm9_cases():
    yield 0x7000, 0, 0xFB0, []
    yield 0x7000, 5, 0xFB0, []
    yield 0x9124, 9, 0xFB0, []
    for module in (0, 0xFAC, 0xFB4, 0x6FF4, 0x7000, 0x10000):
        yield 0x7000, 0, module, []
    for at in (0xFB0, 0xFB4, 0xFB8, 0xFBC):
        for value in (0, 1, 0xFFFFFFFF):
            yield 0x7000, 0, 0xFB0, [(at, word(value))]
    yield 0x7000, 0, 0xFB0, [(-1, "01")]
    yield 0x7000, 0, 0xFB0, [(-64, "01")]
    yield 0x7000, 0, 0xFB0, [(0x1342, A.PARTNER_FRAME_CALL.hex())]
    yield 0x7000, 0, 0xFB0, [(0x1345, "00")]


def copy_cases():
    for size in (0x7000, 0x9124, 0x20000):
        for seed in (0, 7, 21):
            yield size, seed, None, []
    yield 0x73800, 3, None, []
    for cut in (0, 0x2F, 0x30, 0x53, 0x54, 0x4000, 0xB000, 0x777FF, 0x77801):
        yield 0x7000, 0, cut, []
    yield 0x7000, 0, 0x78000, []
    for at in (0x20, 0x24, 0x28, 0x2C, 0x50):
        for value in (0, 1, 0x4001, 0xFFFFFFFF):
            yield 0x7000, 0, None, [(at, word(value))]
    yield 0x7000, 0, None, [(-1, "00")]
    yield 0x7000, 0, None, [(0xB000, "00")]
    yield 0x7000, 0, None, [(0x4FCC, "00")]
    yield 0x7000, 0, None, [(0x4FC4, word(0x2004008))]
    yield 0x7000, 0, None, [(0x5342, "00")]


def state_of(key, major, shift, total, edits, hook, seed, length):
    base = 0x40 + shift
    data = bytearray(filler(0x2000, seed)) if seed else bytearray(0x2000)
    data += bytes(max(0, total - len(data)))
    data = data[:total]
    struct.pack_into("<4sHHI", data, 0, b"MELN", major, 0, len(data) if length is None else length)
    data[base + 0x3000:base + 0x5400] = bytes(0x2400)
    call = A.FRAME_CALL - 0x2000000 + base
    data[call:call + 4] = A.ORIGINAL_FRAME_CALL
    if hook:
        data[call:call + 4] = A.PARTNER_FRAME_CALL
        body = HOOKS[hook]
        data[base + 0x3000:base + 0x3000 + len(body)] = body
    name = key.encode() + b"\0"
    if base + TITLE + len(name) <= len(data):
        data[base + TITLE:base + TITLE + len(name)] = name
    return edit(data, edits)


def state_cases():
    full = 0x400140
    keys = ["POKEMON B2", "POKEMON W2"]
    for key in keys:
        for hook in ("", "live", "other", "static"):
            yield key, key, 13, 0, full, [], hook, 0, None
    b2 = keys[0]
    yield b2, b2, 12, 0, full, [], "", 4, None
    yield b2, keys[1], 13, 0, full, [], "", 0, None
    yield "POKEMON B", "POKEMON B", 13, 0, full, [], "", 0, None
    yield "", b2, 13, 0, full, [], "", 0, None
    for major in (0, 11, 14, 268):
        yield b2, b2, major, 0, full, [], "", 0, None
    for shift in (-0x40, 0xFC0, 0xFC1, 0x11B0, 0x11C0):
        yield b2, b2, 13, shift, full + 0x1400, [], "", 0, None
    for total in (0x400040, 0x40003F, 0x3FFE4B, 0x3FFE4A, 0x2000 + 0x3400):
        yield b2, b2, 13, 0, total, [], "", 0, None
    for length in (0, full + 16, full - 1):
        yield b2, b2, 13, 0, full, [], "", 0, length
    yield b2, b2, 13, 0, full, [(0, "4d454c4d")], "", 0, None
    for at in (0x3040, 0x3140, 0x319F, 0x31A0):
        yield b2, b2, 13, 0, full, [(at, "01")], "", 0, None
    yield b2, b2, 13, 0, full, [(0x5382, "00")], "", 0, None
    yield b2, b2, 13, 0, full, [(0x3040 + 0x20, "00")], "live", 0, None
    yield b2, b2, 13, 0, full, [(0x3140, "02")], "live", 0, None


@contextlib.contextmanager
def folder():
    with tempfile.TemporaryDirectory(dir=WORK) as name:
        yield Path(name)


def main():
    out = {"arm9": [], "copy": [], "state": []}
    hooks = {name: code.hex() for name, code in HOOKS.items()}
    for size, seed, module, edits in arm9_cases():
        code = edit(code_of(size, seed), edits)
        out["arm9"].append([size, seed, module, edits, sha(code), attempt(lambda: sha(P.static_arm9(code, module)))])
    with folder() as work:
        path = work / "copy.nds"
        for size, seed, cut, edits in copy_cases():
            image = image_of(size, seed)
            image = edit(image if cut is None else (image + bytes(0x800))[:cut], edits)
            path.write_bytes(image)
            made = attempt(lambda: P._patch_copy(path))
            out["copy"].append([size, seed, cut, edits, sha(image), made.get("error", "") if "error" in made else "", "ok" in made, sha(path.read_bytes())])
        rom, state = work / "rom.nds", work / "state.ml1"
        P.melonds_states.matches = lambda _: True

        def ram_of(path, key):
            data = Path(path).read_bytes()[:0x401000]
            at = data.find(key.encode() + b"\0", TITLE)
            base = at - TITLE
            return None if at < 0 or base > 0x1000 or len(data) < base + 0x400000 else data[base:base + 0x400000]

        for case in state_cases():
            game, key, major, shift, total, edits, hook, seed, length = case
            rom.write_bytes(game.encode().ljust(12, b"\0") + b"IREF")
            data = state_of(key, major, shift, total, edits, hook, seed, length)
            state.write_bytes(data)
            made = P._upgraded_state(rom, state)
            out["state"].append([*case, sha(data), P.patched_state(rom, state, ram_of), made and sha(made)])
    GOLDEN.write_text(json.dumps({**out, "hooks": hooks}, separators=(",", ":")), encoding="utf-8")
    for name, rows in out.items():
        done = sum("ok" in r[-1] if name == "arm9" else r[-2] is True if name == "copy" else bool(r[-1]) for r in rows)
        print(name, len(rows), "cas", done, "acceptes")


def roms(paths):
    for path in paths:
        with folder() as base:
            made = attempt(lambda: P.prepare(path, base))
            if "ok" in made:
                with open(Path(made["ok"].name) / Path(path).name, "rb") as file:
                    made = {"ok": hashlib.file_digest(file, "sha256").hexdigest()}
            print(json.dumps([str(path), made]), flush=True)


if __name__ == "__main__":
    roms(sys.argv[2:]) if sys.argv[1:2] == ["roms"] else main()
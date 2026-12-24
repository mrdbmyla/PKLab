import json
import ntpath
import os
import struct
import sys
import tempfile
from hashlib import sha256
from pathlib import Path

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))

import melonds_states as MS
from save_ops import dump, sparse

GOLDEN = os.path.join(ROOT, "rust", "crates", "pklab-save", "tests", "golden", "states.json")
WORK = Path(ROOT, "_3dstest", "rust_proto", "save")
HEADER = bytes((i * 7 + 3) % 256 for i in range(0x170))
RAM = 0x3FFE00


def state(cart=(0x1234, 0x5678), at=RAM + 0x200, major=12, magic=b"MELN", length=None, sections=None, header=HEADER, cut=None, total=0x402000):
    raw = bytearray(total)
    raw[at:at + len(header)] = header
    offset = 16
    for tag, size in sections or [(b"NDSG", 64), (b"NDSC", 16455), (b"GPU0", total - 16 - 64 - 16455)]:
        if offset + 8 <= len(raw):
            struct.pack_into("<4sI", raw, offset, tag, size)
        if tag == b"NDSC" and offset + size <= total:
            struct.pack_into("<II", raw, offset + size - 8, *cart)
        offset += max(size, 16)
    del raw[total:]
    struct.pack_into("<4sHHI", raw, 0, magic, major, 1, total if length is None else length)
    return bytes(raw if cut is None else raw[:cut])


STATES = {
    "good": state(),
    "major13": state(major=13),
    "other_cart": state(cart=(0x1234, 0x5679)),
    "major11": state(major=11),
    "major14": state(major=14),
    "magic": state(magic=b"MELM"),
    "length": state(length=0x402001),
    "cut": state(cut=0x401000),
    "tiny": state(cut=11),
    "empty": b"",
    "header_first": state(at=RAM),
    "header_before": state(at=RAM - 1),
    "header_last": state(at=0x400DFF),
    "header_after": state(at=0x400E00),
    "header_missing": state(header=b""),
    "cart_size": state(sections=[(b"NDSC", 16456)]),
    "cart_at_end": state(sections=[(b"NDSG", 0x402000 - 16 - 16455), (b"NDSC", 16455)]),
    "no_cart": state(sections=[(b"NDSG", 0x402000 - 16)]),
    "zero_section": state(sections=[(b"NDSG", 0)]),
    "small_section": state(sections=[(b"NDSG", 15)]),
    "long_section": state(sections=[(b"NDSG", 0x402000 - 15)]),
    "short_file": state(total=0x3000),
}


def legacy(folder, raw, header):
    rom = folder / "Jeu.nds"
    rom.write_bytes(header)
    (folder / "Jeu.ml1").write_bytes(raw)
    return MS.legacy(rom) is not None


def migrate(folder, old, witness):
    rom, source, target = folder / "Jeu.nds", folder / "old.ml1", folder / "Jeu.ml1"
    rom.write_bytes(HEADER)
    source.write_bytes(STATES[old])
    target.write_bytes(STATES[witness])
    done = MS.migrate(source, target, rom)
    sealed = MS._metadata(target)
    out = [done, sha256(target.read_bytes()).hexdigest(), sealed.read_text("utf-8") if sealed.exists() else None, MS.matches(target)]
    sealed.unlink(missing_ok=True)
    return out


def main():
    case = []
    for start in range(0, 0x110000, 0x1000):
        text = "".join(chr(c) for c in range(max(1, start), start + 0x1000) if not 0xD800 <= c < 0xE000)
        case.append(sha256(ntpath.normcase(text).encode()).hexdigest()[:16])
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work, "rom \u00e9")
        folder.mkdir()
        found = {name: legacy(folder, raw, HEADER) for name, raw in STATES.items()}
        short = legacy(folder, STATES["good"], HEADER[:-1])
        moves = [[old, new, migrate(folder, old, new)] for old in STATES for new in ("good", "other_cart", "no_cart")]
    dump(GOLDEN, {"case": case, "header": HEADER.hex(), "states": {name: sparse(raw) for name, raw in STATES.items()},
                  "legacy": found, "short": short, "migrate": moves})
    print(sum(found.values()), "legacy", sum(move[2][0] for move in moves), "migrations", len(moves))
    roms = WORK / "states" / "R\u00e9serve"
    roms.mkdir(parents=True, exist_ok=True)
    rows = []
    for name in ("Pok\u00c9mon Noire.NDS", "\u13a0\u0130\u01c5 \u1e9e.nds", "a.b.c.nds", "sans", ".nds"):
        rom = roms / name
        rom.write_bytes(name.encode())
        for shown in (rom, str(rom).upper(), roms / ".." / roms.name / name):
            if not os.path.exists(shown):
                continue
            rows.append([str(shown), str(MS.slot(WORK / "states", shown, create=True))])
    dump(WORK / "corpus_states.json", rows)


if __name__ == "__main__":
    main()

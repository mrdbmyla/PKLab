import struct
import sys
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "packaging"))
from macos_assembler import MINIMUMS

NAMES = {
    "boxart": "ESSAI_{0}.png",
    "data/fonds": "ESSAI_{0}.jpg",
    "data/snaps": "ESSAI_{0}.png",
    "data/ui": "essai/essai_{0}.png",
}


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def picture(number):
    rows = (b"\0" + number.to_bytes(3, "big") * 8) * 8
    head = struct.pack(">2I5B", 8, 8, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def main(target):
    made = 0
    for folder, least in MINIMUMS.items():
        for index in range(least):
            half = least // 2
            name = f"{index + 1}.png" if index < half else f"shiny/{index + 1 - half}.png"
            path = Path(target) / folder / NAMES.get(folder, name).format(index + 1)
            path.parent.mkdir(parents=True, exist_ok=True)
            made += 1
            path.write_bytes(picture(made))
    print(f"{made} fake images")


main(sys.argv[1])
import ntpath
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
sys.path.insert(0, os.path.join(ROOT, "rust"))

import cargo
import games_gen3
import save_editor as SE
import save_gen2 as G2

OUT = os.path.join(ROOT, "rust", "crates", "pklab-save", "src", "tables.rs")


def text(value):
    return '"' + "".join(c if c.isascii() and c.isprintable() and c not in '"\\' else f"\\u{{{ord(c):x}}}" for c in value) + '"'


def pairs(name, kind, rows):
    return f"pub static {name}: &[{kind}] = &[" + ",".join(rows) + "];"


bmp = [c for c in range(0x10000) if not 0xD800 <= c < 0xE000]
hidden, start = [], None
for c in range(0x10001):
    bad = c < 0x10000 and not chr(c).isprintable()
    if bad and start is None:
        start = c
    elif not bad and start is not None:
        hidden.append((start, c - 1))
        start = None

NEWER_CAPITALS = [0x1C89, *range(0xA7CB, 0xA7CD), 0xA7CE, 0xA7D2, 0xA7D4, 0xA7DA, *range(0xA7DC, 0xA7DE), 0xA7E2, *range(0xAB6C, 0xAB6E), *range(0x10D50, 0x10D66), *range(0x16EA0, 0x16EB9), 0x1DF40, 0x1DF48, 0x1DF4A, 0x1DF4D, 0x1DF51, 0x1DF68, 0x1DF6A, 0x1DF6C, 0x1DF6E, 0x1DF72, 0x1DF74, 0x1DF76, 0x1DF78, 0x1DF7A, 0x1DF7C, 0x1DF7E]
kept = []
for c in (c for c in range(0x110000) if not 0xD800 <= c < 0xE000):
    capital = c in NEWER_CAPITALS or len(chr(c).lower()) == 1 and chr(c).lower() != chr(c)
    if capital and ntpath.normcase(chr(c)) == chr(c):
        if kept and kept[-1][1] == c - 1:
            kept[-1] = (kept[-1][0], c)
        else:
            kept.append((c, c))

lines = [
    pairs("GEN2_CHARS", "(u8, &str)", [f"({k}, {text(v)})" for k, v in G2.CHARS.items()]),
    pairs("GEN3_CHARS", "(u8, &str)", [f"({k}, {text(v)})" for k, v in SE._G3.items()]),
    pairs("GEN3_TO_NATIONAL", "(u16, u16)", [f"({k}, {v})" for k, v in sorted(games_gen3.GEN3_TO_NATIONAL.items())]),
    pairs("GEN5_TAIL_BW", "(usize, usize)", [f"({a:#x}, {b:#x})" for a, b in SE.GEN5_TAIL_BLOCKS["BW"]]),
    pairs("GEN5_TAIL_B2W2", "(usize, usize)", [f"({a:#x}, {b:#x})" for a, b in SE.GEN5_TAIL_BLOCKS["B2W2"]]),
    pairs("NOT_PRINTABLE", "(u16, u16)", [f"({a:#x}, {b:#x})" for a, b in hidden]),
    pairs("KEPT_BY_WINDOWS", "(u32, u32)", [f"({a:#x}, {b:#x})" for a, b in kept]),
    pairs("CASEFOLD", "(u16, &str)", [f"({c:#x}, {text(chr(c).casefold())})" for c in bmp if chr(c).casefold() != chr(c).lower()]),
]
with open(OUT, "w", encoding="utf-8", newline="\n") as f:
    f.write("\n".join(lines) + "\n")
env = cargo.environment()
os.environ["PATH"] = env["PATH"]
subprocess.run(["rustfmt", "--edition", "2021", OUT], env=env, check=True)

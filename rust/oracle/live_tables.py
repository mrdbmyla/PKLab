import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
sys.path.insert(0, os.path.join(ROOT, "rust"))

import cargo
import engine
import gen4_maps
import pokedata as P

OUT = os.path.join(ROOT, "rust", "crates", "pklab-live", "src", "tables.rs")


def text(value):
    if value is None:
        return "None"
    return '"' + "".join(c if c.isascii() and c.isprintable() and c not in '"\\' else f"\\u{{{ord(c):x}}}" for c in value) + '"'


def option(value, show=str):
    return "None" if value is None else f"Some({show(value)})"


def table(name, kind, rows):
    return f"pub static {name}: &[{kind}] = &[" + ",".join(rows) + "];"


def types(row):
    return f"({row[0]}, {row[1] or 0})"


def kept_by_windows():
    with open(os.path.join(ROOT, "rust", "crates", "pklab-save", "src", "tables.rs"), encoding="utf-8") as f:
        source = f.read()
    start = source.index("pub static KEPT_BY_WINDOWS")
    return source[start:source.index("];", start) + 2]


species = sorted(P.SPECIES)
assert species == list(range(1, len(species) + 1)) and sorted(P.ABILITIES) == list(range(1, len(P.ABILITIES) + 1))
assert sorted(P.NATURES) == list(range(1, 26)) and sorted(P.EFF) == list(range(1, 19))
lines = [
    "pub type FormTypes = ((u16, u8), (u8, u8));",
    table("TYPE_NAMES", "&str", map(text, engine.TYPE_NAMES)),
    table("SPECIES", "(&str, u8, u8)", [f"({text(n)}, {a}, {b or 0})" for n, a, b in (P.SPECIES[k] for k in species)]),
    table("ABILITIES", "(&str, Option<&str>)", [f"({text(a)}, {option(b, text)})" for a, b, _ in (P.ABILITIES[k] for k in sorted(P.ABILITIES))]),
    table("NATURES", "&str", [text(P.NATURES[k]) for k in range(1, 26)]),
    table("MODERN_TYPES", "(u16, (u8, u8))", [f"({k}, {types(v)})" for k, v in sorted(P.HACK_SPECIES_OVERRIDE.items())]),
    table("GEN6_TYPES", "(u16, (u8, u8))", [f"({k}, {types(v)})" for k, v in sorted(P.GEN6_TYPES.items())]),
    table("FORM_TYPES", "FormTypes", [f"(({k[0]}, {k[1]}), {types(v)})" for k, v in sorted(P.FORM_TYPES.items())]),
    table("EFFECT", "[u8; 18]", [str(P.EFF[k]) for k in range(1, 19)]),
    table("BUILDINGS", "(&str, &str, &str)", [f"({text(a)}, {text(b)}, {text(c)})" for a, b, c in gen4_maps.BUILDING_LABELS]),
    table("ELITE", "(&str, &str)", [f"({text(a)}, {text(b)})" for a, b in gen4_maps._E4.items()]),
    kept_by_windows(),
]
with open(OUT, "w", encoding="utf-8", newline="\n") as f:
    f.write("\n".join(lines) + "\n")
env = cargo.environment()
os.environ["PATH"] = env["PATH"]
subprocess.run(["rustfmt", "--edition", "2021", OUT], env=env, check=True)

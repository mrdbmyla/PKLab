import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
sys.path.insert(0, os.path.join(ROOT, "rust"))

import azahar_reader
import cargo
import ctr_maps
import engine
import ds_water
import gen4_maps
import gen5_maps
import nds_reader
import pokedata as P
from games import DETECT_ORDER, GAMES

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


def ds_game(key):
    game, new = GAMES[key], GAMES[key]["gen"] == 5
    root = game["addrs"]["player"] if new else game["pointer_addr"]
    places = {k: v - root for k, v in game["addrs"].items()} if new else game["live_offsets"]
    at, skip, last = nds_reader.DEX_REL[key]
    where = game["location_offsets"]
    if new:
        battle = f"Battle::Fixed {{ foes: {places['trainer']}, wild: {places['wild']}, flag: {option(game.get('battle_flag_addr'))} }}"
    else:
        battle = f"Battle::Pointed {{ foes: {game['enemy_ptr_offset']}, inside: {game['enemy_sub_offset']}, flag: {game['battle_flag_offset']} }}"
    balls = ("bag_items", 310) if new else ("bag_balls", 24 if key in ("POKEMON HG", "POKEMON SS") else 15)
    return (f"Game {{ key: {text(key)}, gen: {game['gen']}, slot: {game['slot_size']}, root: {root}, party: {game.get('player_offset', 0)}, battle: {battle}, "
            f"place: ({where['zone']}, {where['x']}, {where['y']}), zones: {game['zone_count']}, money: {places['money']}, items: {places['bag_items']}, "
            f"balls: {option(places.get('bag_balls'))}, medicine: {option(places.get('bag_medicine'))}, repel: {places['repel']}, "
            f"held_balls: ({places[balls[0]]}, {balls[1]}), dex: ({at}, {skip}, {last}) }}")


def edits(rules):
    rows = []
    for pattern, changes in rules:
        assert pattern.flags == nds_reader.re.S
        shown = ", ".join(f"({at}, &{list(new)})" for at, new in changes)
        rows.append(f'(r"(?s-u){pattern.pattern.decode()}", &[{shown}])')
    return "&[" + ", ".join(rows) + "]"


def files(paths):
    return "&[" + ", ".join(f"({text(k)}, {text(v)})" for k, v in paths) + "]"


def map_game(key):
    game = gen4_maps.GAMES[key]
    names, bank = game["names"]
    hashed = [k for k in sorted(game["narcs"]) if k != "enc" or game["kind"] == "dp"]
    return (f"MapGame {{ key: {text(key)}, repo: {text(game['repo'])}, branch: {text(game['branch'])}, kind: Kind::{game['kind'].capitalize()}, "
            f"version: {text(game.get('version', ''))}, files: {files(sorted(game['narcs'].items()))}, hashed: &[{', '.join(map(text, hashed))}], "
            f"names: ({text(names)}, {bank}) }}")


def new_map_game(key):
    game = gen5_maps.GAMES[key]
    trainers, parties, names, classes = gen5_maps._TR_FILES["B2W2" if key in ("POKEMON B2", "POKEMON W2") else "BW"]
    return (f"NewMapGame {{ key: {text(key)}, files: {files(game['narcs'].items())}, names: {game['names_bank']}, "
            f"trainers: ({text(trainers)}, {text(parties)}, {names}, {classes}) }}")


def pattern(value):
    return f'r"{value}"'


def ds_tables():
    water = [f"({text(code)}, {text(matrix)}, {text(land)}, {str(new).lower()})" for code, (matrix, land, new) in ds_water.GEN4.items()]
    rates = {"LAND": gen4_maps.PT_LAND_RATES, "SURF": gen4_maps.PT_SURF_RATES, "FISH": gen4_maps.PT_GOOD_SUPER_ROD_RATES,
             "JOHTO_RODS": gen4_maps.HG_ROD_RATES, "ROCKS": gen4_maps.HG_ROCK_SMASH_RATES}
    same = [("LAND", gen4_maps.HG_LAND_RATES), ("LAND", gen5_maps.GRASS_RATES), ("SURF", gen4_maps.HG_SURF_RATES),
            ("SURF", gen5_maps.SURF_RATES), ("SURF", gen4_maps.PT_OLD_ROD_RATES), ("FISH", gen5_maps.FISH_RATES)]
    assert all(rates[name] == value for name, value in same)
    return [
        "use crate::nds::{Battle, Game};",
        "use crate::nds::maps4::{Kind, MapGame};",
        "use crate::nds::maps5::MapGame as NewMapGame;",
        "pub type Edits = &'static [(&'static str, &'static [(usize, &'static [u8])])];",
        table("DS_GAMES", "Game", map(ds_game, DETECT_ORDER)),
        f"pub static EXP_CODE4: Edits = {edits(nds_reader.EXP_CODE[4])};",
        f"pub static EXP_CODE5: Edits = {edits(nds_reader.EXP_CODE[5])};",
        table("MAP_GAMES", "MapGame", map(map_game, gen4_maps.GAMES)),
        table("NEW_MAP_GAMES", "NewMapGame", map(new_map_game, gen5_maps.GAMES)),
        table("NEW_BUILDINGS", "(&str, Option<(&str, &str)>)",
              [f"({pattern(a)}, {option(b and (b, c), lambda pair: '(' + ', '.join(map(text, pair)) + ')')})" for a, b, c in gen5_maps.GEN5_BUILDING_LABELS]),
        table("PLATINUM_AREAS", "u8", map(str, gen4_maps.PT_FIRST_AREAS)),
        table("WATER_ROMS4", "(&str, &str, &str, bool)", water),
        table("WATER_ROMS5", "&str", map(text, sorted(ds_water.GEN5))),
        table("WATER4", "u8", map(str, sorted(ds_water.GEN4_WATER))),
        table("WATER5", "u16", map(str, sorted(ds_water.GEN5_WATER))),
        *[table(f"{name}_RATES", "u8", map(str, value)) for name, value in rates.items()],
    ]


def spot(pair):
    return f"({pair[0]}, {pair[1]})"


def ctr_game(title, game):
    new = game["battle"][0] >= 0x30000000
    assert (game["stride"], game["stats"], azahar_reader.BATTLE_PK_STATS) == (0x1E4, 0x158, 0x158)
    assert sorted(game["pockets"]) == [1, 50] and all(len(p) == (3 if new else 2) for p in game["pockets"].values())
    dex, skip, last = game["dex"]
    return (f"CtrGame {{ key: {text(game['key'])}, title: 0x{title:016X}, gen: {7 if new else 6}, party: {game['party']}, battle: {spot(game['battle'])}, "
            f"me: {game['me']}, zone: {game['pos'][0]}, money: {game['money']}, items: {spot(game['pockets'][1])}, medicine: {spot(game['pockets'][50])}, "
            f"key_items: {spot(game['keyitems'])}, repel: {spot(game['repel'])}, exp_all: {spot(game['expall'])}, exp_code: {game['expcode']}, "
            f"clock: {option(game.get('clock'))}, dex: ({dex + skip}, {last}) }}")


def ctr_map_game(key):
    game, town = ctr_maps.GAMES[key], ctr_maps.GAMES[key]["townmap"]
    if game.get("worlds"):
        kind = f"CtrKind::Alola {{ worlds: {text(game['worlds'])}, areas: {text(game['areas'])}, islands: {text(town['alola'])} }}"
    else:
        assert game["enc_section"] == 3 and town["pane"] == "0" and all(len(rates) == count for _, count, rates in game["layout"])
        layout = ", ".join(f"({text(name)}, &{rates})" for name, _, rates in game["layout"])
        kind = (f"CtrKind::Kalos {{ encounters: {game['enc_start']}, layout: &[{layout}], archive: {text(town['archive'])}, image: {text(town['image'])}, "
                f"panes: {text(town['blyt'])}, points: {text(town['points'])}, point: {town['rec']} }}")
    return (f"CtrMapGame {{ key: {text(key)}, zones: {text(game['zones'])}, from_end: {option(-game['table'] or None)}, row: {game.get('stride', 0x38)}, "
            f"text: {text(game['text'])}, names: {game['names']}, tag: {text(town['tag'])}, kind: {kind} }}")


def ctr_tables():
    assert ctr_maps.TOWNMAP_VERSION == 1 and azahar_reader.SHINY_THRESHOLD == 16
    return [
        "use crate::ctr::maps::{Kind as CtrKind, MapGame as CtrMapGame};",
        "use crate::ctr::Game as CtrGame;",
        table("CTR_GAMES", "CtrGame", [ctr_game(title, game) for title, game in azahar_reader.GAMES.items()]),
        f'pub static CTR_EXP_CODE: &str = r"(?s-u){azahar_reader.EXP_CHECK.pattern.decode()}";',
        table("CTR_MAPS", "CtrMapGame", map(ctr_map_game, ctr_maps.GAMES)),
    ]


species = sorted(P.SPECIES)
assert species == list(range(1, len(species) + 1)) and sorted(P.ABILITIES) == list(range(1, len(P.ABILITIES) + 1))
assert sorted(P.NATURES) == list(range(1, 26)) and sorted(P.EFF) == list(range(1, 19))
lines = [
    "pub type FormTypes = ((u16, u8), (u8, u8));",
    table("TYPE_NAMES", "&str", map(text, engine.TYPE_NAMES)),
    table("SPECIES", "(&str, u8, u8)", [f"({text(n)}, {a}, {b or 0})" for n, a, b in (P.SPECIES[k] for k in species)]),
    table("ABILITIES", "(&str, Option<&str>, Option<&str>)", [f"({text(a)}, {option(b or None, text)}, {option(c or None, text)})" for a, b, c in (P.ABILITIES[k] for k in sorted(P.ABILITIES))]),
    table("NATURES", "&str", [text(P.NATURES[k]) for k in range(1, 26)]),
    table("MODERN_TYPES", "(u16, (u8, u8))", [f"({k}, {types(v)})" for k, v in sorted(P.HACK_SPECIES_OVERRIDE.items())]),
    table("GEN6_TYPES", "(u16, (u8, u8))", [f"({k}, {types(v)})" for k, v in sorted(P.GEN6_TYPES.items())]),
    table("FORM_TYPES", "FormTypes", [f"(({k[0]}, {k[1]}), {types(v)})" for k, v in sorted(P.FORM_TYPES.items())]),
    table("EFFECT", "[u8; 18]", [str(P.EFF[k]) for k in range(1, 19)]),
    table("BUILDINGS", "(&str, &str, &str)", [f"({text(a)}, {text(b)}, {text(c)})" for a, b, c in gen4_maps.BUILDING_LABELS]),
    table("ELITE", "(&str, &str)", [f"({text(a)}, {text(b)})" for a, b in gen4_maps._E4.items()]),
    kept_by_windows(),
]
lines[:0] = ds_tables() + ctr_tables()
with open(OUT, "w", encoding="utf-8", newline="\n") as f:
    f.write("\n".join(lines) + "\n")
env = cargo.environment()
os.environ["PATH"] = env["PATH"]
subprocess.run(["rustfmt", "--edition", "2021", OUT], env=env, check=True)

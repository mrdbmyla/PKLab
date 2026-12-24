import base64
import gzip
import hashlib
import io
import json
import os
import random
import shutil
import struct
import sys
import tempfile
from multiprocessing import Pool

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
OUT = os.path.join(ROOT, "rust", "crates", "pklab-live", "tests", "data", "live_maps.json.gz")
WORK = os.path.join(ROOT, "_3dstest", "rust_proto", "live", "maps")
ROMS = os.path.join(ROOT, "_3dstest", "statuts", "gb")

import engine
import gen2_maps
import gen3_maps
import randomizer_gen3

PRET = "https://raw.githubusercontent.com/pret/"
B64 = lambda raw: base64.b64encode(raw).decode()


def picture(path):
    with Image.open(path) as image:
        raw = image.convert("RGB").tobytes()
        return [*image.size, hashlib.sha1(raw).hexdigest()]


def log_shape(text):
    for start in ("Erreur rendu minimap", "Rencontres de la ROM"):
        if text.startswith(start):
            return text.split(" : " if start.startswith("Ren") else "): ")[0]
    return text


def listing(folder):
    found = []
    for base, _dirs, files in os.walk(folder):
        found += [os.path.relpath(os.path.join(base, name), folder).replace(os.sep, "/") for name in files]
    return sorted(found)


def run3(case):
    folder = tempfile.mkdtemp(prefix="pklab_maps_", dir=WORK if case.get("cache") else None)
    try:
        cache = os.path.join(folder, "map_cache")
        if case.get("cache"):
            shutil.copytree(case["cache"], cache)
        gen3_maps._BASE_DIR, gen3_maps.CACHE_DIR_ROOT = folder, cache
        for memory in (gen3_maps._map_groups, gen3_maps._layouts_by_id, gen3_maps._tileset_cache, gen3_maps._metatile_img_cache,
                       gen3_maps._species_name_to_id, gen3_maps._encounters_by_map, gen3_maps._place_names, randomizer_gen3._map_cache):
            memory.clear()
        remote = case.get("remote", {})

        def fetch(url):
            return base64.b64decode(remote[url[len(PRET):]])
        gen3_maps._fetch = fetch
        rom, scan = case.get("rompath"), ()
        if case.get("rom"):
            os.makedirs(os.path.join(folder, "jeux"))
            rom = os.path.join(folder, "jeux", "Jeu.GBA")
            with open(rom, "wb") as f:
                f.write(base64.b64decode(case["rom"]))
        if case.get("scan"):
            rom, scan = None, (os.path.join(folder, "absent"), os.path.join(folder, "jeux"))
        gen3_maps.set_rom_path(rom)
        logs, wanted = [], []
        for group, number in case["asks"]:
            logs.clear()
            try:
                bundle = gen3_maps.get_map_bundle(case["game"], group, number, progress=logs.append, scan_dirs=scan)
            except Exception:
                bundle = "erreur"
            shown = None
            if isinstance(bundle, dict) and bundle["image"]:
                shown = picture(os.path.join(folder, bundle["image"][1:]))
            wanted.append([bundle, shown, [log_shape(text) for text in logs]])
        files = None if case.get("cache") else listing(cache)
        return dict(case, wanted=wanted, files=files)
    finally:
        shutil.rmtree(folder, ignore_errors=True)


def run2(case):
    folder = tempfile.mkdtemp(prefix="pklab_maps_")
    try:
        with open(case["rompath"], "rb") if case.get("rompath") else io.BytesIO(base64.b64decode(case["rom"])) as f:
            rom = bytearray(f.read())
        for at, value in case.get("flips", []):
            rom[at] = value
        path = os.path.join(folder, "jeu.gbc")
        with open(path, "wb") as f:
            f.write(rom)
        names = lambda number: (engine.get_species_data(number, False) or (f"#{number}",))[0]
        wanted = [gen2_maps.get_map_bundle(path, *ask, names) for ask in case["asks"]]
        zones = {f"{a}:{b}": name for (a, b), name in gen2_maps.zone_names(bytes(rom)).items() if b < 256}
        return dict(case, wanted=[hashlib.sha1(json.dumps(row, ensure_ascii=False).encode()).hexdigest() if case.get("rompath") else row for row in wanted],
                    zones=zones, known=[sum(bool(row["encounters"]) for row in wanted), sum(not row["displayName"].startswith("Zone ") for row in wanted)])
    finally:
        shutil.rmtree(folder, ignore_errors=True)


def run(case):
    return (run2 if case["gen"] == 2 else run3)(case)


def rom2(rng):
    rom = bytearray(rng.randbytes(0x300) * 0x80)
    bank, table = 0x4000, 0x4000 + rng.randrange(0x40)
    sizes = [rng.randrange(1, 5) for _ in range(25)]
    pointers, at = [], table % 0x4000 + 0x4000 + 52
    for size in [*sizes, 0]:
        pointers.append(at)
        at += 9 * size
    rom[table:table + 52] = struct.pack("<26H", *pointers)
    last = rng.randrange(1, 5)
    for i in range(sum(sizes) + last):
        head = bytes([rng.randrange(1, 0x80), rng.randrange(0x30), 1]) + struct.pack("<H", rng.randrange(0x4000, 0x8000)) + bytes([rng.randrange(20), 1, 2, 3])
        rom[table + 52 + 9 * i:table + 61 + 9 * i] = head
    rom[table + 52 + 9 * (sum(sizes) + last)] = 0
    names = [b"\x81\x8e\x94\x91\x86\x7f\x8f\x80\x8b\x84\x93\x93\x84", b"\x92\xe8\x92\xe8\x7f\x80\x90\x94\x80", b"\x91\x8e\x94\x93\x84\x7f\xf8\x7f\x83\x84\x7f\x8b\x80",
             b"\x8c\x93\xe3\x8c\x8e\x8e\x8d", b"\x85\x8b\x1f\xe6\x84\x82\x87\xff", b"\x82\xe8\x80"]
    start, text = 0x8000 + rng.randrange(0x40), 0xA000
    spots = {0: (0, 0), 1: (0x94, 0x74), 2: (0x88, 0x74), 3: (0x6C, 0x74), 4: (0x6C, 0x60)}
    for i in range(16):
        name = rng.choice(names)
        rom[text:text + len(name) + 1] = name + b"\x50"
        x, y = spots.get(i, (1, 1))
        rom[start + 4 * i:start + 4 * i + 4] = bytes([x, y]) + struct.pack("<H", 0x4000 + text - 0x8000)
        text += len(name) + 1
    rom[start + 66:start + 68] = b"\0\0"
    keys = [(g + 1, n + 1) for g, size in enumerate([*sizes, last]) for n in range(size)]
    at = 0x10000 + rng.randrange(50)
    for size, slots in ((44, 21), (6, 3), (44, 21)):
        for group, number in rng.sample(keys, rng.randrange(4, 12)):
            rates = bytes(rng.randrange(101) for _ in range(3 if slots == 21 else 1))
            row = bytes([group, number]) + rates + b"".join(bytes([rng.randrange(1, 101), rng.randrange(1, 252)]) for _ in range(slots))
            rom[at:at + len(row)] = row
            at += len(row)
        rom[at] = rng.choice([0xFF, 0xFF, 0xFF, 0])
        at += 1 + rng.randrange(9)
    return bytes(rom)


SECTIONS = ["ROUTE_1", "OAK_CITY", "SPECIAL_AREA", "DEEP_CAVE", "SKY_TOWER", "NONE"]
LABELS = ["ROUTE 1", "BOURG-EN-VOL", "ZONE SPECIALE", "GROTTE DE L'EST", "TOUR", "S.A. PC DE LA CT", "Mixte Déjà", "", "ILE\xfcDU\xfcSUD"]
PLACES = ["Route1", "OakCity", "OakCity_PokemonCenter_1F", "OakCity_PokemonCenter_2F", "OakCity_House3", "OakCity_Gym", "DeepCave_B1F", "DeepCave_B2F",
          "SkyTower_10F", "SkyTower_Roof", "OakCity_Elevator", "OakCity_LorelesisRoom", "PokemonLeague_LoreleisRoom", "EverGrandeCity_SidneysRoom",
          "UnknownHouse", "SSTidalLowerDeck", "Underwater1", "OakCity_Mart", "TrainerTower_Lobby", "SecretBase_RedCave1"]


def tiles(rng, count, kind):
    width = rng.choice([32, 128])
    rows = (count + width // 8 - 1) // (width // 8)
    size = (width, 8 * rows)
    if kind == "gris":
        image = Image.frombytes("L", size, bytes(17 * rng.randrange(16) for _ in range(size[0] * size[1])))
        import zlib
        packed = b"".join(b"\0" + bytes((image.getpixel((x, y)) // 17) << 4 | image.getpixel((x + 1, y)) // 17 for x in range(0, width, 2)) for y in range(size[1]))
        chunk = lambda name, raw: struct.pack(">I", len(raw)) + name + raw + struct.pack(">I", zlib.crc32(name + raw))
        return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", *size, 4, 0, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(packed)) + chunk(b"IEND", b"")
    out = io.BytesIO()
    colors = 16 if kind == "p4" else 200
    image = Image.frombytes("P", size, bytes(rng.randrange(colors) if rng.random() < 0.8 else 0 for _ in range(size[0] * size[1])))
    image.putpalette(rng.randbytes(3 * colors))
    image.save(out, "PNG", **({"bits": 4} if kind == "p4" else {}))
    return out.getvalue()


def rom3(rng, game, sections):
    rom = bytearray(rng.randbytes(0x200) * 0x40)
    for i in range(3, len(rom), 4):
        if rom[i] == 8:
            rom[i] = 9
    rom[0xA0:0xAC] = gen3_maps.GEN3_ROM_TITLES[game].encode()
    rom[0xAF] = rng.choice(b"FFE")
    table = [*range(1, 252), *[0] * 25, *(rng.randrange(252, 388) for _ in range(160))]
    rom[0x1000:0x1000 + 2 * len(table)] = struct.pack(f"<{len(table)}H", *table)
    at = 0x2000
    codes = {text: code for code, text in glyphs().items()}
    texts = []
    for _ in sections:
        text = bytes(codes.get(c, 0xFC if c == "\xfc" else 0) for c in rng.choice(LABELS)) + b"\xff"
        rom[at:at + len(text)] = text
        texts.append(0x08000000 + at)
        at += len(text)
    at = (at + 3) // 4 * 4
    if gen3_maps.GEN3_REPO_BY_GAME[game] == "pokefirered":
        named = [i for i, s in enumerate(sections) if "name" in s]
        first = named[0]
        pointers = [texts[i] for i in range(first, len(sections))]
        if rng.random() < 0.2:
            pointers[1] = 0x0A000000
        raw = struct.pack(f"<{len(pointers)}I", *pointers)
        raw += b"".join(struct.pack("<HH", s.get("x", 0), s.get("y", 0)) for s in sections[first:])
    else:
        raw = b"".join(bytes(s.get(k, 0) for k in ("x", "y", "width", "height")) + struct.pack("<I", text) for s, text in zip(sections, texts))
        if rng.random() < 0.3:
            raw = raw[:4] + raw
    rom[at:at + len(raw)] = raw
    at = 0x4000
    heads = b""
    for i in range(rng.randrange(3, 9)):
        infos = []
        for count in (12, 5, 5, 10):
            if rng.random() < 0.3 and infos.count(0) < 3:
                infos.append(0)
                continue
            slots = b"".join(struct.pack("<BBH", low, rng.randrange(low, 101), rng.choice([rng.randrange(1, 252), rng.randrange(277, 412)]))
                             for low in (rng.randrange(1, 101) for _ in range(count)))
            rom[at:at + len(slots)] = slots
            rom[at + len(slots):at + len(slots) + 8] = struct.pack("<II", rng.randrange(1, 101), 0x08000000 + at)
            infos.append(0x08000000 + at + len(slots))
            at += len(slots) + 8
        heads += struct.pack("<BBH4I", rng.randrange(2), rng.randrange(12), 0, *infos)
    rom[at:at + len(heads) + 20] = heads + b"\xff\xff" + b"\0" * 18
    if rng.random() < 0.2:
        rom[0x1000] = 9
    return bytes(rom)


def glyphs():
    out = {0: " ", 0xAD: ".", 0xAE: "-", 0xB4: "'", 0x1B: "é", 0x16: "à"}
    out.update({0xA1 + i: str(i) for i in range(10)})
    out.update({0xBB + i: chr(65 + i) for i in range(26)})
    out.update({0xD5 + i: chr(97 + i) for i in range(26)})
    return out


def case3(rng):
    game = rng.choice(list(gen3_maps.GEN3_REPO_BY_GAME))
    repo = gen3_maps.GEN3_REPO_BY_GAME[game]
    split = gen3_maps.PRIMARY_SPLIT[repo]
    remote = {}
    put = lambda path, raw: remote.__setitem__(f"{repo}/master/{path}", B64(raw if isinstance(raw, bytes) else json.dumps(raw).encode()))
    sections = []
    for i, name in enumerate(SECTIONS * 2 + ["LAST"]):
        entry = {"id": f"MAPSEC_{name}{'' if i < len(SECTIONS) else i}"}
        if i >= 2 or repo != "pokefirered":
            entry.update(name=name, x=rng.randrange(1, 28), y=rng.randrange(15), width=1, height=rng.randrange(1, 4))
        sections.append(entry)
    put("src/data/region_map/region_map_sections.json", {"map_sections": sections})
    lines = "\r\n".join(f"'{text}'  = {code:02X}" for code, text in glyphs().items()) + "\r\nPLAYER = FD 01\r\n'A' = 00\r\n"
    remote["pokeemerald/master/charmap.txt"] = B64(lines.encode())
    names = rng.sample(PLACES, 12)
    put("data/maps/map_groups.json", {"group_order": ["gA", "gB", "gC"], "gA": names[:7], "gB": names[7:]})
    sets = [("gTileset_General", "primary/general"), ("gTileset_Route1", rng.choice(["secondary/route_1", "secondary/route1"])),
            ("gTileset_SecretBaseRedCave", "secondary/secret_base/red_cave"), ("gTileset_SSTidal", "secondary/ss_tidal")]
    for name, folder in sets:
        primary = folder.startswith("primary")
        kind = rng.choice(["p4", "p4", "p8", "gris"])
        put(f"data/tilesets/{folder}/tiles.png", tiles(rng, rng.choice([40, 90]), kind))
        for i in range(16):
            colors = rng.choice([16, 16, 16, 9])
            rows = "".join(f"{rng.randrange(256)} {rng.randrange(256)} {rng.randrange(256)}\r\n" for _ in range(colors))
            put(f"data/tilesets/{folder}/palettes/{i:02d}.pal", f"JASC-PAL\r\n0100\r\n{colors}\r\n{rows}".encode())
        words = []
        for _ in range(8 * rng.choice([30, 60])):
            tile = rng.randrange(100) + (split[0] if rng.random() < 0.5 else 0)
            words.append(min(tile, 1023) | rng.randrange(4) << 10 | rng.randrange(16) << 12)
        place = folder.rsplit("/", 1)[0] if "secret_base" in folder else folder
        put(f"data/tilesets/{place}/metatiles.bin", struct.pack(f"<{len(words)}H", *words))
        assert primary or folder.startswith("secondary")
    layouts, wild, species = [], [], {}
    for i, name in enumerate(names):
        width, height = rng.randrange(1, 9), rng.randrange(1, 9)
        blocks = [rng.choice([rng.randrange(65), split[1] + rng.randrange(65)]) & 0x3FF | rng.randrange(64) << 10 for _ in range(width * height)]
        if rng.random() < 0.1:
            blocks.pop()
        path = f"data/layouts/{name}/map.bin"
        put(path, struct.pack(f"<{len(blocks)}H", *blocks))
        second = rng.choice([*(s[0] for s in sets[1:]), "gTileset_Absent" if rng.random() < 0.3 else "gTileset_Route1"])
        layouts.append({"id": f"LAYOUT_{i}", "width": width, "height": height, "primary_tileset": "gTileset_General",
                        "secondary_tileset": second, "blockdata_filepath": path})
        info = {"id": f"MAP_{i}", "name": name, "layout": f"LAYOUT_{i}", "map_type": rng.choice(
            ["MAP_TYPE_INDOOR", "MAP_TYPE_INDOOR", "MAP_TYPE_ROUTE", "MAP_TYPE_UNDERWATER"])}
        if rng.random() < 0.95:
            info["region_map_section"] = rng.choice([s["id"] for s in sections] + ["MAPSEC_INCONNUE"])
        if rng.random() < 0.95:
            put(f"data/maps/{name}/map.json", info)
        entry = {"map": f"MAP_{i}"}
        for key, count in (("land_mons", 12), ("water_mons", 5), ("rock_smash_mons", 5), ("fishing_mons", rng.choice([10, 4]))):
            if rng.random() < 0.6:
                mons = []
                for _ in range(count):
                    number = rng.choice([rng.randrange(1, 252), rng.randrange(252, 412)])
                    species[f"SPECIES_N{number}"] = number
                    mons.append({"min_level": rng.randrange(1, 50), "max_level": rng.randrange(50, 101),
                                 "species": rng.choice([f"SPECIES_N{number}"] * 20 + ["SPECIES_PERDUE"])})
                entry[key] = {"encounter_rate": 20, "mons": mons}
        if rng.random() < 0.8:
            wild.append(entry)
    put("data/layouts/layouts.json", {"layouts": layouts + [{}]})
    put("src/data/wild_encounters.json", {"wild_encounter_groups": [{"label": "a", "for_maps": True, "encounters": wild},
                                                                   {"label": "b", "for_maps": False, "encounters": [{"map": "MAP_1"}]}]})
    header = "".join(f"#define {name} {number}\n" for name, number in species.items()) + "#define SPECIES_FIN (SPECIES_N1 + 1)\n"
    put("include/constants/species.h", header.encode())
    case = {"gen": 3, "game": game, "remote": remote, "asks": [[g, n] for g in range(4) for n in range(8)] + [[0, 0]]}
    if rng.random() < 0.8:
        case["rom"] = B64(rom3(rng, game if rng.random() < 0.9 else rng.choice(list(gen3_maps.GEN3_REPO_BY_GAME)), sections))
        case["scan"] = rng.random() < 0.2
    return case


def real():
    shutil.rmtree(WORK, ignore_errors=True)
    os.makedirs(WORK)
    cases, rng = [], random.Random(1)
    for repo in ("pokeemerald", "pokefirered", "pokeruby"):
        base = os.path.join(WORK, "base", repo)
        source = os.path.join(ROOT, "map_cache", repo)
        shutil.copytree(source, os.path.join(base, repo), ignore=lambda folder, names: ["images", "_anciennes_images"] if folder == source else [])
        if repo != "pokeemerald":
            os.makedirs(os.path.join(base, "pokeemerald"))
            shutil.copy(os.path.join(ROOT, "map_cache", "pokeemerald", "charmap.txt"), os.path.join(base, "pokeemerald"))
        with open(os.path.join(base, repo, "layouts.json"), encoding="utf-8") as f:
            layouts = [entry for entry in json.load(f)["layouts"] if "id" in entry]
        pairs = set()
        for entry in sorted(layouts, key=lambda e: e["width"] * e["height"]):
            pair = entry["primary_tileset"], entry["secondary_tileset"]
            path = os.path.join(base, repo, "assets", entry["blockdata_filepath"].replace("/", os.sep))
            if not os.path.exists(path) and pair not in pairs:
                os.makedirs(os.path.dirname(path), exist_ok=True)
                with open(path, "wb") as f:
                    f.write(rng.randbytes(2 * entry["width"] * entry["height"]))
            pairs.add(pair)
        with open(os.path.join(base, repo, "map_groups.json"), encoding="utf-8") as f:
            groups = json.load(f)
        asks = [[g, n] for g, name in enumerate(groups["group_order"]) for n in range(len(groups[name]) + 1)] + [[len(groups["group_order"]), 0]]
        for game, rom in (("EMERALD", "em"), ("FIRERED", "rf"), ("LEAFGREEN", "vf"), ("RUBY", "ru"), ("SAPPHIRE", "sa")):
            if gen3_maps.GEN3_REPO_BY_GAME[game] == repo:
                for path in (os.path.join(ROMS, rom + ".gba"), None):
                    cases += [{"gen": 3, "game": game, "cache": base, "rompath": path, "asks": asks[i::4]} for i in range(4)]
    asks = [[g, n, t] for g in range(28) for n in range(0, 122) for t in range(4)]
    for name in ("or", "ag", "cr"):
        path = os.path.join(ROMS, name + ".gbc")
        for seed in range(4):
            flips = [[rng.randrange(os.path.getsize(path)), rng.randrange(256)] for _ in range(4000 * seed)]
            cases.append({"gen": 2, "rompath": path, "flips": flips, "asks": asks})
    return cases


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "vrai":
        cases, out = real(), os.path.join(WORK, "real.json.gz")
    else:
        rng = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 20261224)
        amount = int(sys.argv[1]) if len(sys.argv) > 1 else 10
        out = sys.argv[3] if len(sys.argv) > 3 else OUT
        cases = [case3(rng) for _ in range(amount)]
        for _ in range(amount // 2):
            rom = rom2(rng)
            flips = [[rng.randrange(len(rom)), rng.randrange(256)] for _ in range(rng.choice([0, 200, 2000]))]
            cases.append({"gen": 2, "rom": B64(rom), "flips": flips, "asks": [[g, n, rng.randrange(4)] for g in range(28) for n in range(6)]})
    with Pool(8) as pool:
        cases = pool.map(run, cases, 1)
    with open(out, "wb") as f:
        f.write(gzip.compress(json.dumps(cases, ensure_ascii=False, separators=(",", ":")).encode("utf-8"), 9, mtime=0))
    three = [row for case in cases if case["gen"] == 3 for row in case["wanted"]]
    print(len(cases), "cas,", os.path.getsize(out), "octets; 3G :", len(three), "zones,", sum(row[1] is not None for row in three), "images,",
          sum(row[0] == "erreur" for row in three), "erreurs,", sum(isinstance(row[0], dict) and row[0]["encounters"] is not None for row in three), "rencontres")
    print("noms :", sorted({row[0]["displayName"] for row in three if isinstance(row[0], dict)})[:60:3])
    print("journaux :", {text.split("(")[0][:32] for row in three for text in row[2]})
    print("2G :", [(len(case["zones"]), case["known"]) for case in cases if case["gen"] == 2])


if __name__ == "__main__":
    main()

import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "app"))
OUT = os.path.join(ROOT, "rust", "crates", "pklab-rom", "src", "tables")


def quoted(text):
    return json.dumps(text, ensure_ascii=False).replace("\\u001b", "\\x1b")


def raw(data):
    return 'b"' + "".join(f"\\x{b:02x}" for b in data) + '"'


def lit(value):
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, str):
        return quoted(value)
    if isinstance(value, (bytes, bytearray)):
        return raw(value)
    if isinstance(value, dict):
        return lit(tuple(value.items()))
    if isinstance(value, (set, frozenset)):
        return "&[" + ", ".join(lit(x) for x in sorted(value)) + "]"
    if isinstance(value, (list, tuple, range)):
        return "&[" + ", ".join(lit(x) for x in value) + "]"
    return repr(value)


def row(*values):
    return "(" + ", ".join(values) + ")"


class File:
    def __init__(self, name, *uses):
        self.name, self.out = name, [f"use {u};" for u in uses]

    def const(self, name, kind, text):
        self.out.append(f"pub const {name}: {kind} = {text};")

    def ids(self, name, values, kind="u16"):
        self.const(name, f"&[{kind}]", lit(values))

    def num(self, name, value, kind="u16"):
        self.const(name, kind, repr(value))

    def texts(self, name, values):
        self.const(name, "&[&str]", lit(list(values)))

    def text(self, name, value):
        self.const(name, "&str", lit(value))

    def data(self, name, value):
        self.const(name, "&[u8]", lit(value))

    def pairs(self, name, values, kind, make=lambda k, v: row(lit(k), lit(v))):
        self.const(name, f"&[{kind}]", "&[" + ", ".join(make(k, v) for k, v in values.items()) + "]")

    def pattern(self, name, regex):
        body, backs = pattern(regex.pattern if hasattr(regex, "pattern") else regex)
        self.const(name, "Pattern", f"Pattern {{ text: {quoted(body)}, backs: &[{', '.join(row(lit(a), lit(b)) for a, b in backs)}] }}")

    def struct(self, name, kind, value, fields):
        self.const(name, kind, struct(kind, value, fields))

    def save(self):
        path = os.path.join(OUT, self.name + ".rs")
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(self.out) + "\n")
        cargo = os.path.join(os.path.expanduser("~"), ".cargo", "bin", "rustfmt")
        subprocess.run([cargo, "--edition", "2021", path], check=True)


def struct(kind, value, fields):
    parts = []
    for field in fields:
        optional = field.endswith("?")
        field = field.rstrip("?")
        name = field.strip("_")
        if optional:
            parts.append(f"{field}: " + (f"Some({lit(value[name])})" if name in value else "None"))
        else:
            parts.append(f"{field}: {lit(value[name])}")
    return kind + " { " + ", ".join(parts) + " }"


def pattern(source):
    text = source.decode("latin-1")
    out, names, backs, i = [], [], [], 0
    while i < len(text):
        c = text[i]
        if c == "\\":
            if text[i + 1].isdigit() and text[i + 1] != "0":
                name = f"b{len(backs)}"
                backs.append((name, names[int(text[i + 1]) - 1]))
                out.append(f"(?P<{name}>.)")
                i += 2
            else:
                size = 4 if text[i + 1] == "x" else 2
                raw = size == 2 and (text[i + 1].isspace() or not text[i + 1].isascii() or not text[i + 1].isprintable())
                out.append(f"\\x{ord(text[i + 1]):02x}" if raw else text[i:i + size])
                i += size
        elif c == "[":
            end = text.index("]", i + 2) + 1
            out.append(text[i:end])
            i = end
        elif c == "(" and text[i + 1] != "?":
            names.append(f"g{len(names) + 1}")
            out.append(f"(?P<{names[-1]}>")
            i += 1
        elif c == "(" and text[i:i + 4] == "(?P<":
            end = text.index(">", i) + 1
            names.append(text[i + 4:end - 1])
            out.append(text[i:end])
            i = end
        else:
            out.append(c if c.isascii() and c.isprintable() else f"\\x{ord(c):02x}")
            i += 1
    return "(?s-u)" + "".join(out), backs


def common():
    import hardcore as H
    import pokedata
    import randomizer as R
    f = File("common")
    f.text("DEFAULTS_JSON", json.dumps(R.DEFAULTS))
    f.texts("STRING_DEFAULTS", [k for k, v in R.DEFAULTS.items() if isinstance(v, str)])
    f.texts("TYPE_FR", R.TYPE_FR)
    f.texts("IMPORTANT_CLASSES", sorted(R.IMPORTANT_CLASSES))
    for name in ("LEGENDARIES", "GAME_BREAKING_MOVES", "ALWAYS_BANNED_ABILITIES", "TRAPPING_ABILITIES", "NEGATIVE_ABILITIES",
                 "USELESS_ABILITIES", "HELD_ITEMS", "BERRIES", "LEVEL_METHODS"):
        f.ids(name, getattr(R, name))
    for name in ("STRUGGLE", "METRONOME", "WONDER_GUARD"):
        f.num(name, getattr(R, name))
    f.num("WATER", R.WATER, "u8")
    f.pairs("EXP_CURVES", R.EXP_CURVES, "(&str, u8)")
    f.save()
    f = File("hardcore", "crate::hardcore::Chart")
    f.const("CHART", "&[Chart]", "&[" + ", ".join(
        row(lit(k), *(lit(list(x)) for x in v)) for k, v in H.CHART.items()) + "]")
    for name in ("BANNED", "NEVER", "PHYS_BOOST", "SPEC_BOOST", "SLEEP", "CRIPPLE", "RECOVER", "FIELD", "ATTACK_ONLY", "BAD_ITEMS",
                 "ORB_ABILITIES"):
        f.ids(name, getattr(H, name))
    f.pairs("FACTOR", {k: float(v) for k, v in H.FACTOR.items()}, "(u16, f64)")
    f.pairs("FIXED", H.FIXED, "(u16, u8)")
    f.const("ACC_POWER", "[f64; 101]", "[" + ", ".join(repr((a / 100) ** 1.5) for a in range(101)) + "]")
    f.texts("NATURES", [pokedata.NATURES[i] for i in range(1, 26)])
    f.save()


def caps():
    import level_cap_ds as D
    import level_cap_gb as G
    import nature_ds as N
    f = File("caps", "crate::rx::Pattern")
    steps = {**{k: v for k, v in D.STEPS.items()}, **{k: v for k, v in G.STEPS.items() if k in G.GAMES3},
             **{k: [[c << 8 | i for c, i in s] for s in v] for k, v in G.STEPS.items() if k in G.GAMES2}}
    f.pairs("STEPS", steps, "(&str, &[&[usize]])")
    f.pairs("OVERLAYS", D.OVERLAYS, "(&str, usize)")
    for name in ("EXP4", "BADGES4", "TRAINER4", "BASE_EXP4", "END5", "BADGES5", "LEVEL5"):
        f.pattern(name, getattr(D, name))
    for name in ("COUNT4", "COUNT4_JOHTO", "CLEARED4", "CODE4", "MEMBER5", "CODE5", "KEPT5"):
        f.data(name, getattr(D, name))
    f.const("START5", "&[&[u8]]", lit(D.START5))
    for name in ("BW", "B2W2"):
        f.const(f"NAMES5_{name}", "&[&[u8]]", lit(D.NAMES5[name]))
    f.save()
    f = File("natures", "crate::rx::Pattern")
    for name in ("CREATE4", "FINISH5", "NATURE5", "SERVICE"):
        f.pattern(name, getattr(N, name))
    for name in ("CODE4", "GENDER5", "GENDER5_NEW", "CODE5"):
        f.data(name, getattr(N, name))
    f.const("COOP_FILLER", "&[(&[u8], &[u8])]", "&[" + ", ".join(row(lit(k), lit(v)) for k, v in N.COOP_FILLER.items()) + "]")
    f.save()


def gen5():
    import gen5_maps
    import randomizer as R
    f = File("gen5", "crate::gen5::rom::Paths5")
    fields = ("personal", "learn", "evo", "moves", "trdata", "trpoke", "classes", "scripts", "starter_files", "trainer_names",
              "species_names", "story_text", "starter_text", "trades", "static_op", "item_script", "monkey_script?",
              "starter_overlay", "starter_gfx", "zones", "text", "enc", "names_bank")
    for family, key in (("BW", "POKEMON B"), ("B2W2", "POKEMON B2")):
        game = gen5_maps.GAMES[key]
        f.struct(f"PATHS_{family}", "Paths5", dict(R.PATHS[family], names_bank=game["names_bank"], **{
            k: game["narcs"][k] for k in ("zones", "text", "enc")}), fields)
    f.ids("STARTERS", R.STARTERS)
    f.const("SLOT_GROUPS", "&[(usize, usize, bool)]", "&[" + ", ".join(row(*map(lit, x)) for x in R.SLOT_GROUPS) + "]")
    f.num("SEASON_SIZE", R.SEASON_SIZE, "usize")
    f.const("TUTOR_GROUPS5", "&[(usize, usize)]", "&[" + ", ".join(row(*map(lit, x)) for x in R.TUTOR_GROUPS5) + "]")
    f.texts("TM_TABLE_ORDER", R.TM_TABLE_ORDER)
    f.texts("FIELD_TMS", sorted(R.FIELD_TMS))
    for name in ("HM_MOVES", "FIELD_ITEM_POOL", "TM_ITEMS", "HM_ITEMS", "MONKEYS", "FOSSILS"):
        f.ids(name, getattr(R, name))
    f.ids("SHOP5_BW_SIZES", R.SHOP5_BW_SIZES, "usize")
    f.const("SHOP5_BW_SETS", "&[&[usize]]", lit(R.SHOP5_BW_SETS))
    f.save()


def gen4():
    import randomizer_gen4 as R
    f = File("gen4", "crate::gen4::rom::Paths4", "crate::rx::Pattern")
    fields = ("learn", "evo", "moves", "trdata", "trpoke", "seal", "enc_kind", "msg", "personal", "enc", "scripts", "trades",
              "texts", "starter_places", "statics", "gifts", "eggs", "shop_count", "shops", "shop_first", "hidden")
    rows = []
    for key, p in R.PATHS4.items():
        shop = R.SHOPS4[key]
        value = dict(p, scripts=R.SCRIPTS4[key], trades=R.TRADES4[key], hidden=R.HIDDEN4[key], shop_count=shop[0], shops=shop[1],
                     eggs=R.EGGS4[key])
        text = struct("Paths4", value, [x for x in fields if x not in ("texts", "starter_places", "statics", "gifts", "shop_first")])
        couples = lambda v: "&[" + ", ".join(row(*map(lit, x)) for x in sorted(v)) + "]"
        text = text[:-1] + (f", texts: {row(*map(lit, R.TEXTS4[key]))}, starter_places: &["
                            + ", ".join("None" if x is None else f"Some({x})" for x in R.STARTER_TABLES4[key])
                            + f"], statics: {couples(R.STATICS4[key])}, gifts: {couples(R.GIFTS4[key])}, "
                            + f"shop_first: {lit(shop[2])}, sprite_code: "
                            + (f"Some({R.SPRITE_CODE4[key]})" if key in R.SPRITE_CODE4 else "None") + " }")
        rows.append(row(lit(key), text))
    f.const("PATHS4", "&[(&str, Paths4)]", "&[" + ", ".join(rows) + "]")
    f.ids("STARTERS_DP", R.STARTERS4["dp"])
    f.ids("STARTERS_HGSS", R.STARTERS4["hgss"])
    f.data("FOSSIL_TABLE4", R.FOSSIL_TABLE4)
    f.data("DOUBLES_CODE", R.DOUBLES_CODE)
    f.data("DOUBLES_MAGIC", R.DOUBLES_MAGIC)
    f.pattern("DOUBLES_TAIL", R.DOUBLES_TAIL)
    f.pattern("TWO_READY", R.TWO_READY)
    f.texts("LANG_DIRS4", R.LANG_DIRS4)
    f.text("TUTOR_FILE_HGSS", R.TUTOR_FILE_HGSS)
    f.texts("TM_ORDER4", R.TM_ORDER4)
    f.save()


def gen3():
    import level_cap_gb as G
    import nature_gb as N
    import randomizer as M
    import randomizer_gen3 as R
    f = File("gen3", "crate::rx::Pattern")
    couples = lambda v: "&[" + ", ".join(row(*map(lit, x)) for x in sorted(v)) + "]"
    f.const("CHARS", "&[(u8, &str)]", "&[" + ", ".join(row(lit(k), lit(v)) for k, v in R.CHARS.items()) + "]")
    f.texts("BOSS_MARKERS3", R.BOSS_MARKERS3)
    f.texts("BOSS_CLASSES3", sorted(R.BOSS_CLASSES3))
    f.texts("TYPE_WORDS3", R.TYPE_WORDS3)
    f.texts("TM_ORDER3", R.TM_ORDER3)
    f.ids("FOSSILS3", R.FOSSILS3)
    f.ids("FIXED_DAMAGE3", R.FIXED_DAMAGE3)
    for name, kind in (("STARTERS3", "u16"), ("EGGS3", "u16")):
        for fam in ("RS", "E", "FRLG"):
            f.ids(f"{name}_{fam}", getattr(R, name)[fam], kind)
    for name in ("GIFTS3", "STATICS3", "EVENTMONS3"):
        for fam in ("RS", "E", "FRLG"):
            f.const(f"{name}_{fam}", "&[(u16, u8)]", couples(getattr(R, name)[fam]))
    for fam in ("RS", "E", "FRLG"):
        f.const(f"TRADES3_{fam}", "(u16, u16, usize)", row(*map(lit, R.TRADES3[fam])))
    f.pairs("TITLES", {k: v.decode() for k, v in G.TITLES.items()}, "(&str, &str)")
    f.pairs("GEN3_UNSUPPORTED", M.GEN3_UNSUPPORTED, "(&str, &str)")
    for name in ("G3_LOOP",):
        f.data(name, getattr(G, name))
    f.pattern("G3_LEVEL", G.G3_LEVEL)
    f.pattern("G3_SITE", G.G3_SITE[False])
    f.pattern("G3_SITE_RS", G.G3_SITE[True])
    f.pattern("G3_FLAG", G.G3_FLAG)
    f.ids("EXP_TOP", G.EXP_TOP, "u32")
    f.pairs("FLAGS3", G.FLAGS3, "(&str, (u32, u32))", lambda k, v: row(lit(k), row(*map(lit, v))))
    f.pattern("NATURE_SITE", N.SITE)
    f.pattern("NATURE_PID", N.PID)
    f.pattern("NATURE_CALL", N.CALL)
    f.data("NATURE_HOOK", G._asm3(N.HOOK, {}))
    for fam in ("RS", "E", "FRLG"):
        f.data(f"RUN_SIG3_{fam}", R.RUN_SIG3[fam])
    f.data("TEXT_SIG3", R.TEXT_SIG3)
    for name in ("G2_SITE", "G2_EXP", "G2_JOHTO"):
        f.pattern(name, getattr(G, name))
    f.save()


def gen2():
    import randomizer_gen2 as R
    import save_gen2 as G2
    f = File("gen2", "crate::rx::Pattern")
    f.const("CHARS2", "&[(u8, &str)]", "&[" + ", ".join(row(lit(k), lit(v)) for k, v in G2.CHARS.items()) + "]")
    f.const("TYPE_MAP", "&[(u8, u8)]", "&[" + ", ".join(row(lit(k), lit(v)) for k, v in R.TYPE_MAP.items()) + "]")
    f.ids("STARTERS2", R.STARTERS)
    for name in ("BOSS_CLASSES", "RIVAL_CLASSES"):
        f.ids(name, getattr(R, name), "usize")
    f.pairs("UNSUPPORTED", R.UNSUPPORTED, "(&str, &str)")
    for name in ("STONES", "HELD2", "BERRIES2", "HM_MOVES2"):
        f.ids(name, getattr(R, name))
    f.texts("FIELD_TMS2", sorted(R.FIELD_TMS2))
    f.data("ELM_TAIL", R.ELM_TAIL)
    f.const("TYPE_WORDS2", "&[&[u8]]", lit([R._type_word(i) for i in range(17)]))
    for name in ("TM_SIG", "MART_SIG", "DV_SIG", "ATTR_SIG"):
        f.data(name, getattr(R, name))
    f.ids("CLASS_CHARS", R.CLASS_CHARS, "u8")
    f.ids("NAME_CHARS", R.NAME_CHARS, "u8")
    f.const("CLASS_FIRST", "&[&[u8]]", lit([G2.encode(w, len(w) + 1)[:len(w)] + b"\x50" for w in R.CLASS_FIRST]))
    for name in ("GOLD", "CRYSTAL"):
        f.struct(f"OPS_{name}", "crate::gen2::rom::Ops", R.OPS[name], ("load", "start", "cry", "pic", "sound", "wait", "give"))
    for name in ("TYPE1_RE", "TYPE2_RE"):
        f.pattern(name, getattr(R, name))
    f.ids("MOVE_TIERS", R.MOVE_TIERS, "u8")
    f.save()


def hook(source):
    import level_cap_ctr as L
    lines = [x for x in source.split("\n") if x and not x.startswith("@") and not x.endswith(":")]
    near = {name: 0x1000 for name in ("egg", "grow", "minexp", "getflag")}
    slots = {name: 0 for name in ("@flags", "@flag", "@obey")}
    every = [x for x in source.split("\n") if x and not x.endswith(":")]
    blob = L.assemble(source, 0x1000, {**near, **slots}, b"")
    words = [int.from_bytes(blob[i:i + 4], "little") for i in range(0, len(blob), 4)]
    out = []
    for i, w in enumerate(words):
        x = every[i].split(" ") if i < len(every) else [""]
        if x[0].startswith("@"):
            out.append(f"Slot({lit(x[0][1:])})")
        elif x[0] in L.COND and x[1] in near:
            out.append(f"Jump({L.COND[x[0]]}, {lit(x[1])})")
        else:
            out.append(f"Raw({w:#010x})")
    assert len(lines) <= len(words)
    return "&[" + ", ".join(out) + "]"


def ctr():
    import ctr_maps
    import level_cap_ctr as L
    import nature_ctr as N
    import randomizer as R
    import randomizer_ctr as C
    import randomizer_gen6 as G6
    import randomizer_gen7 as G7
    import shiny_patch as S
    f = File("ctr", "crate::ctr::family::{Family, Layout6, Layout7, Shared, StarterText}", "crate::level_cap_ctr::Word::{self, Jump, Raw, Slot}",
             "crate::rx::Pattern")
    rows = []
    for fam in ("XY", "ORAS", "SM", "USUM"):
        pref, langs, tn, cn = C.NAME_TEXTS[fam]
        value = {"moves": C.MOVES[fam], "max_ability": C.MAX_ABILITY[fam], "hm_count": C.HM_COUNT[fam], "max_item": C.MAX_ITEM[fam],
                 "tm_order": C.TM_ORDER[fam], "field_tms": sorted(C.FIELD_TMS[fam]), "shop_sig": list(C.SHOP_SIG[fam]),
                 "names": pref, "langs": list(langs), "name_texts": [tn, cn], "steps": L.STEPS[fam], "text_end": L.TEXT_END[fam]}
        rows.append(f.name and f"(Family::{fam.capitalize()}, " + struct("Shared", value, list(value)) + ")")
    f.const("SHARED", "&[(Family, Shared)]", "&[" + ", ".join(rows) + "]")
    rows = []
    for fam in ("XY", "ORAS"):
        z, t, s = G6.ZONES[fam], G6.TRAINERS[fam], G6.STARTER_TEXT[fam]
        value = {"personal": G6.PERSONAL[fam][0], "personal_size": G6.PERSONAL[fam][1], "evolution": G6.EVOLUTION[fam],
                 "learnsets": G6.LEARNSETS[fam], "zones": z["garc"], "zone_table": -z["table"], "zone_start": z["start"],
                 "text": z["text"], "zone_names": z["names"], "tr_data": t["data"], "tr_poke": t["poke"], "tr_count": t["count"],
                 "tr_class": t["cls"], "class_names": t["names"], "battle_type": G6.BATTLE_TYPE[fam], "starters": list(G6.STARTERS[fam]),
                 "gift_size": G6.GIFT_SIZE[fam], "trade_first": list(G6.TRADE_FIRST[fam]), "scripts": C.FIELD_SCRIPTS[fam]}
        body = struct("Layout6", value, list(value))[:-2]
        body += ", slots: &[" + ", ".join(row(*map(lit, x)) for x in G6.LAYOUT[fam]) + "]"
        body += f", static_anchor: {lit(__import__('struct').pack('<HBB', *G6.STATIC_ANCHOR[fam]))}"
        edits = "&[" + ", ".join(row(lit(a), lit(list(b))) for a, b in s["edits"]) + "]"
        body += (f", starter_text: StarterText {{ text: {lit(s['text'])}, game: {lit(s['game'])}, species: {s['species']}, "
                 f"types: {s['types']}, edits: {edits} }} }}")
        rows.append(f"(Family::{fam.capitalize()}, {body})")
    f.const("LAYOUTS6", "&[(Family, Layout6)]", "&[" + ", ".join(rows) + "]")
    rows = []
    for fam, game in (("SM", "POKEMON S"), ("USUM", "POKEMON US")):
        g, m = G7.GARCS[fam], ctr_maps.GAMES[game]
        value = {"max": G7.MAX[fam], "personal": g["personal"], "evolution": g["evo"], "learnsets": g["learn"], "tr_data": g["trdata"],
                 "tr_poke": g["trpoke"], "statics": g["static"], "class_names": g["classes"], "story": list(G7.STORY[fam]),
                 "zones": m["zones"], "zone_table": m["table"], "stride": m["stride"], "text": m["text"], "zone_names": m["names"],
                 "worlds": m["worlds"]}
        rows.append(f"(Family::{fam.capitalize()}, {struct('Layout7', value, list(value))})")
    f.const("LAYOUTS7", "&[(Family, Layout7)]", "&[" + ", ".join(rows) + "]")
    f.texts("AREAS", G7.AREAS)
    f.ids("STARTERS7", G7.STARTERS)
    f.ids("LEGENDARIES_6", G6.LEGENDARIES_6)
    f.ids("LEGENDARIES_7", G7.LEGENDARIES_7)
    f.ids("LEVEL_IN_BYTE7", G6.LEVEL_IN_BYTE7)
    f.texts("BOSS_WORDS6", G6.BOSS_WORDS)
    f.texts("BOSS_WORDS7", G7.BOSS_WORDS)
    f.texts("BOSS_CLASSES", C.BOSS_CLASSES)
    f.texts("IMPORTANT_CLASSES", C.IMPORTANT_CLASSES)
    for name in ("HM_MOVES", "FORM_ABILITIES", "Z_MOVES", "TUTOR_HEAD", "FOSSILS", "CTR_TM_ITEMS", "CTR_HM_ITEMS"):
        f.ids(name, getattr(C, name))
    for gen, module in ((6, G6), (7, G7)):
        f.pairs(f"UNSUPPORTED{gen}", {k: C.LABELS[k] for k in R.DEFAULTS if k not in module.SUPPORTED}, "(&str, &str)")
    for name in ("SETUP", "EGG", "GETFLAG"):
        f.pattern(name, getattr(L, name))
    for gen in (6, 7):
        f.pattern(f"GROW{gen}", L.GROW[gen])
        f.pattern(f"MINEXP{gen}", L.MINEXP[gen])
        f.const(f"HOOK{gen}", "&[Word]", hook(getattr(L, f"HOOK{gen}")))
    for fam in ("XY", "ORAS"):
        f.pattern(f"PROGRESS_{fam}", L.PROGRESS[fam])
        f.const(f"FLAG_{fam}", "(u32, u32)", row(*map(lit, L.FLAG[fam])))
    for fam in ("SM", "USUM"):
        f.num(f"OBEY_{fam}", L.OBEY[fam], "u32")
    f.data("OBEY_LEVELS", L.OBEY_LEVELS)
    f.ids("NATURE_ENTRY", N.ENTRY, "u32")
    f.ids("NATURE_DRAW", N.DRAW + N.STORE + N.TAIL, "u32")
    f.num("NATURE_STORE", 4 * len(N.DRAW), "usize")
    f.ids("NATURE_PATCHED", N.PATCHED, "u32")
    for name in ("CTR_ROLL", "CTR_LOOP", "CTR_TEST"):
        f.data(name, getattr(S, name))
    f.save()


def finder():
    import rom_finder as F
    f = File("finder")
    f.const("CTR_TITLES", "&[(u64, &str)]", "&[" + ", ".join(f"({k:#018x}, {lit(v)})" for k, v in F.CTR_TITLES.items()) + "]")
    f.texts("NDS_TITLES", sorted(F.NDS_TITLES))
    for name in ("NDS_CODES", "GBA_TITLES", "GBC_TITLES", "GBA_CODES"):
        f.pairs(name, getattr(F, name), "(&str, &str)")
    f.texts("CTR_EXTS", sorted(F.CTR_EXTS))
    f.texts("ROM_EXTS", sorted(F.ROM_EXTS))
    f.texts("SKIP_DIRS", sorted(F.SKIP_DIRS))
    for name in ("MIN_SIZE", "MAX_SIZE", "MAX_SIZE_CTR", "FULL_SCAN_MAX_AGE"):
        f.num(name, getattr(F, name), "u64")
    f.save()


def coop():
    import bw2_coop_rom as C
    f = File("coop")
    f.const("ROM_LAYOUTS", "&[(&[u8], usize, usize, &str, usize)]", "&[" + ", ".join(row(lit(k), *map(lit, v)) for k, v in C.ROM_LAYOUTS.items()) + "]")
    f.texts("RANDOMIZER_DATA", C.RANDOMIZER_DATA)
    f.ids("GYM_SCRIPTS", C.GYM_SCRIPTS, "usize")
    f.num("SHINY_WINDOW", C.SHINY_WINDOW, "usize")
    f.pairs("GAME_CODES", C.GAME_CODES, "(&str, &[u8])")
    f.pairs("MAP_DIGESTS", C.MAP_DIGESTS, "(&str, &str)")
    f.text("GYM_DIGEST", C.GYM_DIGEST)
    for name in ("LOCALIZED_CODES", "FIELD_MARKER", "ACTOR_TEMPLATE", "SPAWN_CODE", "MOVE_CODE", "REMOVE_CODE"):
        f.data(name, getattr(C, name))
    source = open(C.__file__, encoding="utf-8").read()
    for name, slot in (("FRAME_CODE", "0x1342:0x134A"), ("TIMER_CODE", "0xF424:0xF436")):
        f.data(name, bytes.fromhex(re.search(re.escape(f"arm9[{slot}]") + r' != bytes\.fromhex\("(\w+)"', source).group(1)))
    f.save()


def coop_patch():
    import bw2_coop_actor as A
    import bw2_coop_patch as P
    f = File("coop_patch")
    for name in ("FRAME_CALL", "SCRATCH", "SCRATCH_SIZE"):
        f.num(name, getattr(A, name), "usize")
    f.data("ORIGINAL_FRAME_CALL", A.ORIGINAL_FRAME_CALL)
    f.data("PARTNER_FRAME_CALL", A.PARTNER_FRAME_CALL)
    f.data("STATIC_CODE", A.STATIC_CODE)
    f.data("LIVE_HOOK", A._hook_code()[:-4])
    f.data("AUTOLOAD", P.AUTOLOAD)
    f.pairs("REVISIONS", {game: r.code for game, r in A.BW2_REVISIONS.items()}, "(&str, &[u8])")
    f.save()


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    wanted = sys.argv[1:] or ["common", "caps", "gen5", "gen4", "gen3", "gen2", "ctr", "finder", "coop", "coop_patch"]
    for name in wanted:
        globals()[name]()

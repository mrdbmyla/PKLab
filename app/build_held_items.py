import csv
import io
import json
import re
import sys
import unicodedata
import urllib.request
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from difflib import SequenceMatcher
from pathlib import Path

from PIL import Image

CSV = "https://raw.githubusercontent.com/PokeAPI/pokeapi/acf7a9d3a061c6865648e8dc6ce970ae664962fc/data/v2/csv/"
SPRITES = "https://raw.githubusercontent.com/PokeAPI/sprites/98a4cf94388cbe17071e060640be8a217a1c7a93/sprites/items/"
ROOT = Path(__file__).resolve().parents[1]
LANGS = {"fr": "5", "en": "9", "es": "7"}
GENERATIONS = {3: 2, 4: 2, 5: 3, 6: 3, 7: 3, 8: 4, 9: 4, 10: 4, 11: 5, 14: 5, 15: 6, 16: 6, 17: 7, 18: 7, 19: 8}
CELL, COLUMNS = 32, 32
BROKEN_PICTURES = {"tm40": "tm-flying", "pewter-crunchies": None,
                   **{f"{kind}-candy": f"{kind}-candy-l" for kind in ("courage", "health", "mighty", "quick", "smart", "tough")}}
MACHINE = {
    "fr": "Apprend une capacité à un Pokémon.",
    "en": "Teaches a move to a Pokémon.",
    "es": "Enseña un movimiento a un Pokémon.",
}
POCKET = {
    "fr": "Sert à ranger des objets.",
    "en": "Used to store items.",
    "es": "Sirve para guardar objetos.",
}
NO_EFFECT = {
    "fr": "Aucun effet en combat dans cette version.",
    "en": "Has no effect in battle in this version.",
    "es": "No tiene ningún efecto en combate en esta versión.",
}
DRAGON = {
    "fr": "Objet tenu montant la puissance des attaques Dragon.",
    "en": "A hold item that raises the power of Dragon-type moves.",
    "es": "Objeto equipado que potencia los ataques de tipo Dragón.",
}
OWN = {("dragon-fang", 2): NO_EFFECT, ("dragon-scale", 2): DRAGON}
SHIFTED = {"es": {15, 16}}
CLEARER = {("thick-club", 3): 7, ("stick", 3): 7}
OTHER_ITEM = {("park-ball", 2): "sport-ball"}
MARKS = {"[PKMN]": "POKéMON", "[POKEBLOCK]": "{pokeblock}", "[SUPER_ER]": "er", "[SUPER_E]": "e", "⑩": "er", "⒅": "e", "\u200b": "",
         "un[VAR (00FF,0B09)] Dresseure Dresseuse": "un Dresseur ou une Dresseuse"}
POKEBLOCK = {"fr": "POKéBLOC", "en": "POKéBLOCK", "es": "POKéCUBO"}
SPACES = re.compile(r"[ \t\r\n\f]+")
BROKEN = re.compile(r"((?:[^\W\d_]+-)*[^\W\d_]+)-\s+([^\W\d_]+)")


def flat(name):
    text = unicodedata.normalize("NFD", name.lower().replace("œ", "oe").replace("♀", "-f").replace("♂", "-m"))
    return re.sub(r"[^a-z0-9]", "", text.encode("ascii", "ignore").decode())


class Source:
    def __init__(self, folder):
        self.folder = Path(folder)

    def get(self, base, name):
        path = self.folder / name
        if not path.is_file():
            path.parent.mkdir(parents=True, exist_ok=True)
            with urllib.request.urlopen(base + name, timeout=120) as reply:
                path.write_bytes(reply.read())
        return path.read_bytes()

    def rows(self, name):
        return list(csv.DictReader(io.StringIO(self.get(CSV, name + ".csv").decode("utf-8"))))


class Cleaner:
    def __init__(self, raw, lang):
        self.lang = lang
        self.words = Counter(word.lower() for text in raw for word in re.findall(r"[^\W\d_]+(?:-[^\W\d_]+)*", text.replace("\u00ad", "")))
        self.joined = {}

    def rejoin(self, match):
        left, right = match.groups()
        if right in ("and", "or"):
            return f"{left}- {right}"
        whole, split = (left + right).lower(), f"{left}-{right}".lower()
        keep = self.words[split] > self.words[whole] or self.lang == "en" and not self.words[whole]
        self.joined[f"{left}-{right}"] = keep
        return f"{left}-{right}" if keep else left + right

    def clean(self, text):
        text = re.sub(r"\u00ad\s*", "", text)
        text = BROKEN.sub(self.rejoin, text)
        for mark, word in MARKS.items():
            text = text.replace(mark, word)
        return SPACES.sub(" ", text.replace("{pokeblock}", POKEBLOCK[self.lang])).strip()


def nearest(texts, group, english):
    wanted = GENERATIONS[group]
    same = [other for other in texts if GENERATIONS.get(other) == wanted]
    if not same and group in english:
        close = {other: SequenceMatcher(None, english[other], english[group]).ratio() for other in texts if other in english}
        texts = [other for other in close if close[other] == max(close.values())] or texts

    def far(other):
        known = GENERATIONS.get(other, 9)
        return abs(known - wanted), -other if wanted == 2 and known == 3 else abs(other - group), other
    return min(texts, key=far)


def choose(item, group, texts):
    wanted = GENERATIONS[group]
    if (item, wanted) in OWN:
        return {lang: (text, True) for lang, text in OWN[item, wanted].items()}
    chosen = {}
    for lang in LANGS:
        known = texts[OTHER_ITEM.get((item, wanted), item), lang]
        if not known:
            chosen[lang] = POCKET[lang], True
            continue
        origin = nearest(known, CLEARER.get((item, wanted), group), texts[item, "en"])
        same = GENERATIONS.get(origin) == wanted
        machine = re.fullmatch(r"(tm|hm)\d+", item) and not same
        chosen[lang] = (MACHINE[lang], True) if machine else (known[origin], same)
    return chosen


def sheet(pictures):
    rows = -(-len(pictures) // COLUMNS)
    out = Image.new("RGBA", (COLUMNS * CELL, rows * CELL))
    for index, data in enumerate(pictures):
        image = Image.open(io.BytesIO(data)).convert("RGBA")
        if max(image.size) > CELL - 2:
            image = image.crop(image.getbbox())
        if max(image.size) > CELL - 2:
            image.thumbnail((CELL - 2, CELL - 2), Image.LANCZOS)
        left = index % COLUMNS * CELL + (CELL - image.width) // 2
        top = index // COLUMNS * CELL + (CELL - image.height) // 2
        out.paste(image, (left, top))
    return out


def main(cache, data_out, sheet_out):
    source = Source(cache)
    slugs = {row["id"]: row["identifier"] for row in source.rows("items")}
    by_name = {}
    for row in source.rows("item_names"):
        if row["local_language_id"] == LANGS["fr"]:
            by_name.setdefault(flat(row["name"]), slugs[row["item_id"]])
    by_name.update({"bonbonnidoranf": "nidoran-f-candy", "bonbonnidoranm": "nidoran-m-candy"})
    flavors = [row for row in source.rows("item_flavor_text") if row["language_id"] in LANGS.values()]
    texts = defaultdict(dict)
    joined = {}
    for lang, number in LANGS.items():
        mine = [row for row in flavors if row["language_id"] == number]
        cleaner = Cleaner([row["flavor_text"] for row in mine], lang)
        for row in mine:
            group, text = int(row["version_group_id"]), cleaner.clean(row["flavor_text"])
            if group not in SHIFTED.get(lang, ()) and re.search(r"\w", text):
                texts[slugs[row["item_id"]], lang][group] = text
        joined[lang] = cleaner.joined
    used = defaultdict(list)
    for path in sorted((ROOT / "data" / "fiche").glob("vg_*.json"), key=lambda path: int(path.stem[3:])):
        for name in json.loads(path.read_text("utf-8"))["items"].values():
            if int(path.stem[3:]) not in used[name]:
                used[name].append(int(path.stem[3:]))
    missing = [name for name in used if flat(name) not in by_name]
    if missing:
        sys.exit(f"Objets inconnus : {missing}")
    drawn = {name: BROKEN_PICTURES.get(by_name[flat(name)], by_name[flat(name)]) for name in used}
    pictures = sorted({slug for slug in drawn.values() if slug})
    with ThreadPoolExecutor(12) as pool:
        images = list(pool.map(lambda slug: source.get(SPRITES, slug + ".png"), pictures))
    unique = sorted(set(images), key=images.index)
    items, borrowed = {}, Counter()
    for name in sorted(used):
        slug = by_name[flat(name)]
        entry = {"pic": unique.index(images[pictures.index(drawn[name])]) if drawn[name] else None, **{lang: [] for lang in LANGS}}
        other = defaultdict(list)
        for group in used[name]:
            for lang, (text, same) in choose(slug, group, texts).items():
                if not entry[lang] or entry[lang][-1][1] != text:
                    entry[lang].append([group, text])
                if not same:
                    other[lang].append(group)
                    borrowed[GENERATIONS[group], lang] += 1
        items[name] = entry | ({"other": other} if other else {})
    picture = sheet(unique)
    picture.quantize(256, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE).save(sheet_out, optimize=True)
    head = {"source": [CSV, SPRITES], "columns": COLUMNS, "rows": picture.height // CELL}
    lines = ",\n".join(f"{json.dumps(name, ensure_ascii=False)}:{json.dumps(entry, ensure_ascii=False, separators=(',', ':'))}" for name, entry in items.items())
    body = json.dumps(head, separators=(",", ":"))[:-1] + ',"items":{\n' + lines + "\n}}\n"
    Path(data_out).write_bytes(body.encode("utf-8"))
    print(f"{len(items)} objets, {len(unique)} images, planche {picture.size}, {Path(sheet_out).stat().st_size} octets, textes {len(body.encode('utf-8'))} octets")
    print("textes d'une autre génération :", dict(sorted(borrowed.items())))
    return joined


if __name__ == "__main__":
    main(*sys.argv[1:4])

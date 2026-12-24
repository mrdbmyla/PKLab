import json
import os
import sys

from PIL import ImageFont

ROOT = r"C:\pkmn"
sys.path.insert(0, os.path.join(ROOT, "app"))
FONTS = {"tahoma": r"C:\Windows\Fonts\tahoma.ttf", "bold": r"C:\Windows\Fonts\tahomabd.ttf",
         "jersey": os.path.join(ROOT, "data", "fonts", "Jersey10-Regular.ttf")}
LETTERS = [chr(c) for c in range(33, 127)] + list("ÀÂÇÉÈÊËÎÏÔÙÛÜàâçéèêëîïôùûüœŒæÆ–—…’·×₽♥♂♀«»°€ñöäß")
WORDS = ["Tu t’approches de Mourad.", "Qu’est-ce qu’on fait ?", "Toi : Pikachu ✦", "Ta P. r. LTAVA To. Voy.",
         "Pokémon ×12", "Confirmer l’échange", "WWWiiilll...", "Montant : 9 999 999 ₽"]


def record(name, size, mode, text, stroke=0):
    font = ImageFont.truetype(FONTS[name], size)
    mask, _ = font.getmask2(text, mode, stroke_width=stroke, stroke_filled=True)
    box = font.getbbox(text, mode, stroke_width=stroke, anchor="ls")
    return [name, size, mode or "L", stroke, text, font.getlength(text), list(box), list(mask.size), bytes(mask).hex()]


def main():
    out = []
    for name, size in (("tahoma", 11), ("tahoma", 9), ("bold", 8), ("bold", 13), ("bold", 11), ("jersey", 18), ("jersey", 11)):
        for mode in ("", "1"):
            for text in LETTERS + WORDS:
                out.append(record(name, size, mode, text))
    for text in LETTERS + WORDS + ["Mourad", "gaby", "ÉÀgjp"]:
        out.append(record("jersey", 18, "", text, 2))
    path = sys.argv[1]
    with open(path, "w", encoding="utf-8") as file:
        json.dump(out, file)
    print(len(out), os.path.getsize(path))


main()

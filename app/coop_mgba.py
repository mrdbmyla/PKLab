import hashlib
import os
import time

import coop_collision
from bw2_coop_nameplate import trade_icon_tiles

from PIL import Image, ImageDraw, ImageFont

from coop_sprites import gen2_sprite_table, gen3_look_sheet, gen3_sheet_path


DEFAULT_COLOR = (246, 245, 240)
OUTLINE = (24, 24, 32)


def _color(value):
    if isinstance(value, str) and len(value) == 7 and value.startswith("#"):
        try:
            return tuple(bytes.fromhex(value[1:]))
        except ValueError:
            pass
    return DEFAULT_COLOR


def _font():
    fonts = os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "Fonts")
    for name in ("tahoma.ttf", "verdana.ttf", "arial.ttf"):
        try:
            return ImageFont.truetype(os.path.join(fonts, name), 11)
        except OSError:
            continue
    try:
        return ImageFont.load_default(size=10)
    except TypeError:
        return ImageFont.load_default()


def trade_image(frame, folder):
    path = os.path.join(folder, f"coop_trade_{int(frame)}.png")
    if os.path.isfile(path):
        return path
    image = Image.new("RGBA", (25, 21), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    for (x1, y1, x2, y2), color in trade_icon_tiles(int(frame)):
        draw.rectangle((x1, y1, x2 - 1, y2 - 1), fill=(*color, 255))
    os.makedirs(folder, exist_ok=True)
    temporary = path + ".tmp"
    image.save(temporary, "PNG")
    os.replace(temporary, path)
    return path


def name_image(name, color, folder):
    rgb = _color(color)
    key = hashlib.sha256(f"2\0{name}\0{rgb}".encode()).hexdigest()[:16]
    path = os.path.join(folder, f"coop_name_{key}.png")
    if os.path.isfile(path):
        return path
    font = _font()
    canvas = Image.new("RGBA", (16 * len(name) + 32, 48), (0, 0, 0, 0))
    draw = ImageDraw.Draw(canvas)
    draw.fontmode = "1"
    for dx in (-1, 0, 1):
        for dy in (-1, 0, 1):
            if dx or dy:
                draw.text((8 + dx, 8 + dy), name, font=font, fill=(*OUTLINE, 255))
    draw.text((8, 8), name, font=font, fill=(*rgb, 255))
    box = canvas.getbbox() or (0, 0, 1, 1)
    image = canvas.crop(box)
    os.makedirs(folder, exist_ok=True)
    temporary = path + ".tmp"
    image.save(temporary, "PNG")
    os.replace(temporary, path)
    return path


class MgbaPartners:
    def __init__(self, base_dir, gen, rom_path):
        self.base_dir = base_dir
        self.path = os.path.join(base_dir, "mgba_coop_partners.txt")
        self.folder = os.path.join(base_dir, "map_cache")
        self.sheet = None
        self.gen, self.rom_path = gen, rom_path
        self.table = None
        self.looks = {}
        if gen == 3:
            try:
                self.sheet = gen3_sheet_path(rom_path, self.folder)
            except (OSError, ValueError, KeyError, IndexError):
                self.sheet = None
        elif gen == 2:
            try:
                self.table = gen2_sprite_table(rom_path)
            except OSError:
                self.table = None
        self.text = None

    def _look_sheet(self, look):
        if self.gen != 3 or not look:
            return "", 16
        if look not in self.looks:
            try:
                path, width = gen3_look_sheet(self.rom_path, look, self.folder)
            except (OSError, ValueError):
                path, width = None, 16
            self.looks[look] = (path or "").replace(os.sep, "/"), width
        return self.looks[look]

    def take_talk(self):
        path = os.path.join(self.base_dir, "mgba_coop_talk.txt")
        try:
            with open(path, encoding="utf-8") as file:
                peer = file.read().strip()
            os.remove(path)
        except OSError:
            return None
        return peer or None

    @staticmethod
    def _clean(value):
        return str(value).replace("\t", " ").replace("\n", " ").replace("\r", " ")

    def write(self, partners, map_key, visible):
        lines = []
        if visible and map_key is not None:
            lines.append(f"M\t{int(map_key[0])}\t{int(map_key[1])}")
            if self.sheet:
                lines.append(f"S\t{self.sheet.replace(os.sep, '/')}")
            if self.table is not None:
                lines.append(f"T\t{int(self.table)}")
            if coop_collision.enabled(self.base_dir):
                lines.append("C\t1")
            for partner in partners:
                if not partner.get("here") or partner.get("x") is None or partner.get("y") is None:
                    continue
                try:
                    if partner.get("invited") is not None and not partner.get("battle"):
                        label = trade_image(partner["invited"], self.folder)
                    else:
                        label = name_image(partner.get("nickname") or "?", partner.get("color"), self.folder)
                except OSError:
                    label = ""
                look = int(partner.get("look") or 0)
                sheet, width = self._look_sheet(look)
                lines.append("\t".join(("P", self._clean(partner["peer"]), str(int(partner["x"])), str(int(partner["y"])),
                                        "1" if partner.get("battle") else "0", label.replace(os.sep, "/"),
                                        str(look), str(int(partner.get("face") or 0)), str(int(partner.get("gait") or 0)),
                                        sheet, str(width))))
        text = "\n".join(lines) + "\n" if lines else ""
        if text == self.text:
            return
        temporary = self.path + ".tmp"
        with open(temporary, "w", encoding="utf-8", newline="\n") as file:
            file.write(text)
        for attempt in range(3):
            try:
                os.replace(temporary, self.path)
                break
            except PermissionError:
                if attempt == 2:
                    raise
                time.sleep(0.005)
        self.text = text

    def close(self):
        self.text = None
        try:
            os.remove(self.path)
        except OSError:
            pass

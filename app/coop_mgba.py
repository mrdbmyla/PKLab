import hashlib
import os

from PIL import Image, ImageDraw, ImageFont

from coop_sprites import gen3_sheet_path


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
        self.path = os.path.join(base_dir, "mgba_coop_partners.txt")
        self.folder = os.path.join(base_dir, "map_cache")
        self.sheet = None
        if gen == 3:
            try:
                self.sheet = gen3_sheet_path(rom_path, self.folder)
            except (OSError, ValueError, KeyError, IndexError):
                self.sheet = None
        self.text = None

    @staticmethod
    def _clean(value):
        return str(value).replace("\t", " ").replace("\n", " ").replace("\r", " ")

    def write(self, partners, map_key, visible):
        lines = []
        if visible and map_key is not None:
            lines.append(f"M\t{int(map_key[0])}\t{int(map_key[1])}")
            if self.sheet:
                lines.append(f"S\t{self.sheet.replace(os.sep, '/')}")
            for partner in partners:
                if not partner.get("here") or partner.get("x") is None or partner.get("y") is None:
                    continue
                try:
                    label = name_image(partner.get("nickname") or "?", partner.get("color"), self.folder)
                except OSError:
                    label = ""
                lines.append("\t".join(("P", self._clean(partner["peer"]), str(int(partner["x"])), str(int(partner["y"])),
                                        "1" if partner.get("battle") else "0", label.replace(os.sep, "/"))))
        text = "\n".join(lines) + "\n" if lines else ""
        if text == self.text:
            return
        self.text = text
        temporary = self.path + ".tmp"
        with open(temporary, "w", encoding="utf-8", newline="\n") as file:
            file.write(text)
        os.replace(temporary, self.path)

    def close(self):
        self.text = None
        try:
            os.remove(self.path)
        except OSError:
            pass

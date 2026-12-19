import os

from PIL import Image, ImageDraw, ImageFont


PILL = (16, 18, 28, 170)
TEXT = (255, 255, 255, 255)
DOT = (105, 169, 252)
_FONT = None


def _font():
    global _FONT
    if _FONT is None:
        fonts = os.path.join(os.environ.get("WINDIR", r"C:\Windows"), "Fonts")
        for name in ("tahoma.ttf", "verdana.ttf", "arial.ttf", "DejaVuSans.ttf"):
            try:
                _FONT = ImageFont.truetype(os.path.join(fonts, name), 9)
                break
            except OSError:
                continue
        else:
            try:
                _FONT = ImageFont.truetype("DejaVuSans.ttf", 9)
            except OSError:
                _FONT = ImageFont.load_default()
    return _FONT


def dot_color(value):
    if isinstance(value, str) and len(value) == 7 and value.startswith("#"):
        try:
            rgb = tuple(bytes.fromhex(value[1:]))
            if len(rgb) == 3:
                return rgb
        except ValueError:
            pass
    if isinstance(value, (tuple, list)) and len(value) == 3:
        return tuple(int(v) for v in value)
    return DOT


def name_tag(name, color=None):
    name = (name or "?")[:16]
    font = _font()
    box = font.getbbox(name)
    width, height = box[2] - box[0], box[3] - box[1]
    pill_w, pill_h = width + 13, max(height, 7) + 5
    image = Image.new("RGBA", (pill_w + 1, pill_h + 1), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    draw.fontmode = "1"
    draw.rounded_rectangle((0, 0, pill_w, pill_h), 5, fill=PILL)
    middle = pill_h // 2
    draw.ellipse((3, middle - 2, 7, middle + 2), fill=(*dot_color(color), 255))
    draw.text((10 - box[0], 2 - box[1] + (pill_h - 5 - height) // 2), name, font=font, fill=TEXT)
    return image

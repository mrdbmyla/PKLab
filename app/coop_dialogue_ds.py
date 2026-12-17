from functools import lru_cache
import os
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

from bw2_coop_nameplate import TRANSPARENT_KEY


DS_SIZE = (256, 192)
INK = (89, 81, 81)
INK_SHADOW = (162, 162, 170)
PAPER = (251, 251, 251)
LIGHT = (227, 227, 227)
LIGHT_SHADOW = (138, 138, 138)
PANEL = (65, 65, 65)
BULLET = (206, 120, 206)
FIELD_EDGES = ((41, 49, 49), (106, 139, 189), (106, 90, 115), (106, 90, 115), (222, 213, 222))
PANEL_EDGES = ((195, 195, 195), (121, 121, 121), (56, 56, 56), PANEL)
CHOSEN_EDGES = ((106, 139, 189), (160, 190, 230), (40, 64, 104), (52, 84, 136))
ROW_HEIGHT = 30
VISIBLE_ROWS = 4


@lru_cache(maxsize=6)
def _font(size, bold=False):
    fonts = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"
    try:
        return ImageFont.truetype(str(fonts / ("tahomabd.ttf" if bold else "tahoma.ttf")), size)
    except OSError:
        return ImageFont.load_default(size=size)


def _trim(text, width, font):
    if font.getlength(text) <= width:
        return text
    buffer = ""
    for char in text:
        if font.getlength(buffer + char + "…") > width:
            break
        buffer += char
    return buffer.rstrip() + "…"


def _wrap(text, width, font):
    words = text.split()
    if not words:
        return [""]
    output = []
    line = ""
    for word in words:
        if line and font.getlength(line + " " + word) > width:
            output.append(line)
            line = ""
        while font.getlength(word) > width:
            end = 1
            while font.getlength(word[:end + 1]) <= width:
                end += 1
            output.append(word[:end])
            word = word[end:]
        line = f"{line} {word}" if line else word
    return [*output, line]


def _dialogue_lines(subtitle, body, limit):
    font = _font(11)
    paragraphs = (subtitle, *body)
    lines = []
    for index, value in enumerate(paragraphs):
        reserved = min(len(paragraphs) - index - 1, limit - 1)
        available = max(1, limit - len(lines) - reserved)
        wrapped = _wrap(value, 224, font)
        if len(wrapped) > available:
            wrapped = wrapped[:available]
            wrapped[-1] = _trim(wrapped[-1], 216, font).removesuffix("…") + "…"
        if len(lines) >= limit:
            lines[-1] = _trim(value, 224, font)
        else:
            lines.extend(wrapped)
    return lines


def _text(draw, xy, value, font, ink=INK, shadow=INK_SHADOW):
    x, y = xy
    for dx, dy in ((1, 0), (0, 1), (1, 1)):
        draw.text((x + dx, y + dy), value, font=font, fill=shadow, anchor="lt")
    draw.text((x, y), value, font=font, fill=ink, anchor="lt")


def _field_box(draw, box):
    x0, y0, x1, y1 = box
    for inset, color in enumerate(FIELD_EDGES):
        draw.rounded_rectangle((x0 + inset, y0 + inset, x1 - inset, y1 - inset), radius=max(1, 4 - inset), fill=color)
    draw.rectangle((x0 + 5, y0 + 5, x1 - 5, y1 - 5), fill=(255, 255, 255))


def _header_box(draw, box):
    x0, y0, x1, y1 = box
    draw.rectangle(box, fill=(0, 0, 0))
    draw.rectangle((x0 + 1, y0 + 1, x1 - 1, y1 - 1), fill=(195, 195, 195))
    draw.rectangle((x0 + 2, y0 + 2, x1 - 2, y1 - 2), fill=PAPER)


def _panel(draw, box, chosen=False):
    x0, y0, x1, y1 = box
    for inset, color in enumerate(CHOSEN_EDGES if chosen else PANEL_EDGES):
        draw.rounded_rectangle((x0 + inset, y0 + inset, x1 - inset, y1 - inset), radius=5 - inset, fill=color)


def _arrow(draw, x, y, color=(82, 82, 90), up=False):
    points = ((x, y + 4), (x + 6, y + 4), (x + 3, y)) if up else ((x, y), (x + 6, y), (x + 3, y + 4))
    draw.polygon(points, fill=color)


def _key(draw, x, y, label):
    draw.ellipse((x, y, x + 10, y + 10), fill=(250, 250, 250), outline=(56, 56, 56))
    draw.text((x + 5, y + 5), label, font=_font(8, True), fill=(56, 56, 56), anchor="mm")


def _lower_background():
    image = Image.new("RGB", DS_SIZE)
    draw = ImageDraw.Draw(image)
    for y in range(168):
        draw.line((0, y, 255, y), fill=(219, 219, 219) if y % 2 else (195, 195, 195))
    for y, value in enumerate((0, 97, 89, 81, 73, 65, 56, 48, 40, 32, 24, 16, 16, 8)):
        draw.line((0, 168 + y, 255, 168 + y), fill=(value,) * 3)
    return image


def project_head(head):
    if head is None:
        return None
    return round(head[0] * DS_SIZE[0]), round(head[1] * DS_SIZE[1])


def _rows(draw, choices, selected, top, left=14, right=241, row=ROW_HEIGHT):
    hits = []
    for index, option in enumerate(choices):
        y = top + index * row
        chosen = index == selected
        _panel(draw, (left, y, right, y + row - 5), chosen)
        draw.rectangle((left + 12, y + 11, left + 14, y + 13), fill=BULLET)
        label = _trim(option, right - left - 34, _font(11))
        _text(draw, (left + 20, y + 6), label, _font(11), LIGHT, LIGHT_SHADOW)
        hits.append((left, y, right + 1, y + row - 4, index))
    return hits


def _footer(draw, pages, hits, menu=True):
    _key(draw, 14, 176, "A")
    _text(draw, (28, 175), "Choisir" if menu else "Suite", _font(9), LIGHT, LIGHT_SHADOW)
    _key(draw, 82, 176, "B")
    _text(draw, (96, 175), "Retour", _font(9), LIGHT, LIGHT_SHADOW)
    for enabled, x, up, action in ((pages[0], 214, True, "previous"), (pages[1], 232, False, "next")):
        if enabled:
            draw.rounded_rectangle((x, 174, x + 13, 186), radius=3, fill=(80, 80, 80))
            _arrow(draw, x + 4, 178, LIGHT, up)
            hits.append((x - 2, 172, x + 16, 189, action))


def draw_upper(content, head):
    image = Image.new("RGB", DS_SIZE, TRANSPARENT_KEY)
    draw = ImageDraw.Draw(image)
    draw.fontmode = "1"
    _, subtitle, body, choices, _, _ = content
    lines = _dialogue_lines(subtitle, body, 4)
    count = max(2, len(lines))
    top = 189 - (15 * count + 13)
    _field_box(draw, (2, top, 253, 189))
    for index, line in enumerate(lines):
        _text(draw, (12, top + 7 + index * 15), line, _font(11))
    if not choices:
        _arrow(draw, 238, 178)
    text_box = (2, top, 254, 190)
    return image, text_box


def draw_lower(content):
    image = _lower_background()
    draw = ImageDraw.Draw(image)
    draw.fontmode = "1"
    title, _, _, choices, selected, pages = content
    _header_box(draw, (2, 2, 253, 24))
    _text(draw, (10, 7), _trim(title, 232, _font(11)), _font(11))
    hits = _rows(draw, choices, selected, 32)
    _footer(draw, pages, hits)
    return image, hits


def draw_dialogue(content, head):
    image = Image.new("RGB", DS_SIZE, TRANSPARENT_KEY)
    draw = ImageDraw.Draw(image)
    draw.fontmode = "1"
    _, subtitle, body, choices, selected, pages = content
    menu_height = 8 + 19 * len(choices)
    menu_y = 186 - menu_height
    text_lines = _dialogue_lines(subtitle, body, max(2, (menu_y - 24) // 15))
    count = max(2, len(text_lines))
    box_bottom = 4 + 15 * count + 13
    _field_box(draw, (2, 4, 253, box_bottom))
    for index, line in enumerate(text_lines):
        _text(draw, (12, 11 + index * 15), line, _font(11))
    hits = []
    if not choices:
        _arrow(draw, 238, box_bottom - 11)
        return image, hits
    font = _font(11)
    menu_width = min(170, max(96, int(max(map(font.getlength, choices))) + 34))
    menu_x = 252 - menu_width
    for index, option in enumerate(choices):
        y = menu_y + 4 + index * 19
        chosen = index == selected
        _panel(draw, (menu_x, y, 252, y + 17), chosen)
        draw.rectangle((menu_x + 8, y + 7, menu_x + 10, y + 9), fill=BULLET)
        label = _trim(option, menu_width - 22, font)
        _text(draw, (menu_x + 15, y + 3), label, font, LIGHT, LIGHT_SHADOW)
        hits.append((menu_x, y, 253, y + 18, index))
    for enabled, x, up, action in ((pages[0], menu_x - 34, True, "previous"), (pages[1], menu_x - 17, False, "next")):
        if enabled:
            draw.rounded_rectangle((x, menu_y + 4, x + 13, menu_y + 16), radius=3, fill=(80, 80, 80))
            _arrow(draw, x + 4, menu_y + 8, LIGHT, up)
            hits.append((x - 2, menu_y + 2, x + 16, menu_y + 19, action))
    return image, hits

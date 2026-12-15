from functools import lru_cache
import os
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

from bw2_coop_nameplate import TRANSPARENT_KEY


DS_SIZE = (256, 192)
FILL = (251, 248, 238)
EDGE = (84, 86, 101)
TRIM = (165, 169, 174)
SHADOW = (40, 51, 68)
INK = (52, 56, 70)
SELECTED = (228, 236, 232)
CURSOR = (74, 117, 111)


@lru_cache(maxsize=3)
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


def _panel(draw, box):
    x, y, w, h = box

    def shape(x0, y0, width, height, cut):
        r, b = x0 + width - 1, y0 + height - 1
        return [(x0 + cut, y0), (r - cut, y0), (r, y0 + cut), (r, b - cut),
                (r - cut, b), (x0 + cut, b), (x0, b - cut), (x0, y0 + cut)]

    draw.polygon(shape(x, y + 3, w, h, 5), fill=SHADOW)
    draw.polygon(shape(x, y, w, h, 5), fill=EDGE)
    draw.polygon(shape(x + 1, y + 1, w - 2, h - 2, 4), fill=TRIM)
    draw.polygon(shape(x + 3, y + 3, w - 6, h - 6, 3), fill=FILL)
    draw.line((x + 7, y + 3, x + w - 8, y + 3), fill="white")


def project_head(head):
    if head is None:
        return None
    return round(head[0] * DS_SIZE[0]), round(head[1] * DS_SIZE[1])


def draw_dialogue(content, head):
    image = Image.new("RGB", DS_SIZE, TRANSPARENT_KEY)
    draw = ImageDraw.Draw(image)
    draw.fontmode = "1"
    _, subtitle, body, choices, selected, pages = content
    menu_height = 27 + 17 * len(choices)
    menu_y = 183 - menu_height
    text_lines = _dialogue_lines(subtitle, body, max(2, (menu_y - 31) // 14))
    panel_height = 48 + 14 * (max(2, len(text_lines)) - 2)
    if head is not None and head[1] > 6 + panel_height + 7:
        x = max(10, min(246, head[0]))
        y = head[1] - 2
        base = max(24, min(232, x - 5))
        edge_y = 6 + panel_height - 5
        draw.polygon(((base - 13, edge_y), (base + 13, edge_y), (x, y)), fill=EDGE)
        draw.polygon(((base - 10, edge_y), (base + 11, edge_y), (x, y - 4)), fill=FILL)

    _panel(draw, (4, 6, 248, panel_height))
    for index, line in enumerate(text_lines):
        draw.text((14, 15 + index * 14), line, font=_font(11), fill=INK, anchor="lt")
    if len(text_lines) < 3:
        y = panel_height - 10
        draw.polygon(((233, y), (242, y), (240, y + 3), (237, y + 5), (235, y + 3)), fill=EDGE)

    hits = []
    if not choices:
        return image, hits
    font = _font(10, True)
    menu_width = min(170, max(89, int(max(map(font.getlength, choices))) + 29))
    menu_x = 251 - menu_width
    _panel(draw, (menu_x, menu_y, menu_width, menu_height))
    for i, option in enumerate(choices):
        y = menu_y + 8 + i * 17
        if selected == i:
            draw.rectangle((menu_x + 6, y - 1, 244, y + 13), fill=SELECTED)
            draw.polygon(((menu_x + 8, y + 2), (menu_x + 8, y + 10), (menu_x + 14, y + 6)), fill=CURSOR)
        label_font = _font(10, i == selected)
        label = _trim(option, menu_width - 27, label_font)
        draw.text((menu_x + 19, y + 1), label, font=label_font, fill=INK, anchor="lt")
        hits.append((menu_x + 4, y - 1, 247, y + 15, i))
    footer_y = 171
    if any(pages):
        for enabled, x, direction in zip(pages, (220, 234), (-1, 1)):
            if not enabled:
                continue
            draw.rectangle((x, footer_y - 1, x + 11, footer_y + 8), fill=SELECTED)
            draw.polygon(((x + 2, footer_y + 3 - 2 * direction),
                          (x + 9, footer_y + 3 - 2 * direction), (x + 6, footer_y + 3 + 2 * direction)), fill=CURSOR)
            hits.append((x, footer_y - 1, x + 12, footer_y + 9, "previous" if direction < 0 else "next"))
        draw.text((menu_x + 12, footer_y), "A   B", font=_font(8, True), fill=CURSOR, anchor="lt")
    else:
        draw.text((menu_x + menu_width - 57, footer_y), "A", font=_font(8, True), fill=CURSOR, anchor="lt")
        draw.text((menu_x + menu_width - 30, footer_y), "B", font=_font(8, True), fill=CURSOR, anchor="lt")
    return image, hits

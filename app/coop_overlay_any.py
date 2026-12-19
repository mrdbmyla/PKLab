import configparser
from functools import partial
import math
import os
from pathlib import Path
import time

from PIL import Image

import azahar_screens
from bw2_coop_nameplate import BattleChatToast, PartnerNameplate, battle_icon_frame, trade_icon_frame
from coop_ds_walk import NameTag, SpriteWindow


TILE = 16
SCREENS = {2: (160, 144, 72, 60), 3: (240, 160, 120, 64)}
NDS_HEADS = {4: (128, 84, 16, 13), 5: (128, 80, 16, 13)}


def mgba_config(exe):
    exe = Path(exe)
    if exe.with_name("portable.ini").exists():
        return exe.with_name("config.ini")
    return Path(os.environ.get("APPDATA") or "") / "mGBA" / "config.ini"


def mgba_layout(path):
    parser = configparser.ConfigParser(strict=False, interpolation=None)
    try:
        parser.read(path, encoding="utf-8")
    except (OSError, UnicodeError, configparser.Error):
        return True, False
    section = parser["ports.qt"] if parser.has_section("ports.qt") else {}
    return section.get("lockAspectRatio", "1").strip() != "0", section.get("lockIntegerScaling", "0").strip() == "1"


def fit_screen(width, height, native_w, native_h, lock, integer):
    if not lock:
        return 0, 0, width, height
    scale = min(width / native_w, height / native_h)
    if integer and scale >= 1:
        scale = math.floor(scale)
    shown_w, shown_h = native_w * scale, native_h * scale
    return (width - shown_w) / 2, (height - shown_h) / 2, shown_w, shown_h


def project(engine, gen, dx, dy):
    if engine == "mgba" and gen in SCREENS:
        width, height, head_x, head_y = SCREENS[gen]
        x, y = head_x + dx * TILE, head_y + dy * TILE
    elif engine == "melonds" and gen in NDS_HEADS:
        head_x, head_y, step_x, step_y = NDS_HEADS[gen]
        width, height = 256, 192
        x, y = head_x + dx * step_x, head_y + dy * step_y
    else:
        return None
    if 0 < x < width and 0 < y < height:
        return x / width, y / height
    return None


class GameNameplate(PartnerNameplate):
    def __init__(self, emulator, engine, gen):
        super().__init__(emulator)
        self.engine, self.gen = engine, gen
        self.mgba_path = mgba_config(emulator)
        self.mgba_time = 0.0
        self.mgba = True, False
        self.azahar = azahar_screens.Layout(emulator) if engine == "azahar" else None

    def _mgba_layout(self):
        now = time.monotonic()
        if now >= self.mgba_time:
            self.mgba_time = now + 1.0
            self.mgba = mgba_layout(self.mgba_path)
        return self.mgba

    def _top_matrix(self, width, height):
        if self.engine == "melonds":
            return super()._top_matrix(width, height)
        return None

    def _game_viewport(self, canvas):
        if self.azahar is not None:
            return azahar_screens.find_viewport(self.win, canvas), 0
        return super()._game_viewport(canvas)

    def _top_screen(self, width, height):
        if self.azahar is not None:
            return self.azahar.top(width, height)
        if self.engine == "melonds":
            return super()._top_screen(width, height)
        if self.engine == "mgba" and self.gen in SCREENS:
            native_w, native_h = SCREENS[self.gen][:2]
            return fit_screen(width, height, native_w, native_h, *self._mgba_layout())
        return None


SPRITE_BOXES = {2: (-8, -2, 16, 18), 3: (-8, -4, 16, 30)}


class MgbaClickZone(SpriteWindow):
    def __init__(self, emulator, gen):
        super().__init__(emulator)
        self.gen = gen
        self.mgba_path = mgba_config(emulator)
        self.mgba_time = 0.0
        self.mgba = True, False

    def _top_matrix(self, width, height):
        return None

    def _top_screen(self, width, height):
        now = time.monotonic()
        if now >= self.mgba_time:
            self.mgba_time = now + 1.0
            self.mgba = mgba_layout(self.mgba_path)
        native_w, native_h = SCREENS[self.gen][:2]
        return fit_screen(width, height, native_w, native_h, *self.mgba)

    def show_zone(self, owner, canvas, dx, dy):
        width, height, head_x, head_y = SCREENS[self.gen]
        left, top, box_w, box_h = SPRITE_BOXES[self.gen]
        x, y = head_x + dx * TILE + left, head_y + dy * TILE + top
        scale_x, scale_y = 256 / width, 192 / height
        size = (max(1, round(box_w * scale_x)), max(1, round(box_h * scale_y)))
        image = Image.new("RGBA", size, (0, 0, 0, 1))
        image.info["key"] = ("zone",) + size
        return self.show_sprite(owner, canvas, x * scale_x, y * scale_y, image)


class GenericOverlay:
    def __init__(self, exe, engine, gen, talk, watch, drawer=None, walker=None, locate=None):
        self.exe, self.engine, self.gen = exe, engine, gen
        self.drawer = drawer
        self.walker, self.locate = walker, locate
        self.talk, self.watch = talk, watch
        self.labels = {}
        self.tags = {}
        self.zones = {}
        self.toast = BattleChatToast(exe)
        self.invited = None
        self.closed = False

    def _mark(self, now, partners):
        try:
            invited = self.invited() if self.invited is not None else ()
        except Exception:
            invited = ()
        if not invited:
            return partners
        frame = trade_icon_frame(now)
        return [dict(partner, invited=frame) if partner.get("peer") in invited and not partner.get("battle") else partner
                for partner in partners]

    def _label(self, peer):
        label = self.labels.get(peer)
        if label is None:
            label = self.labels[peer] = GameNameplate(self.exe, self.engine, self.gen)
        return label

    def _drop(self, peer):
        label = self.labels.pop(peer, None)
        if label is not None:
            label.close()

    def _tag(self, owner, canvas, peer, head, partner, action):
        label = self.labels.get(peer)
        if label is not None:
            label.hide()
        tag = self.tags.get(peer)
        if tag is None:
            tag = self.tags[peer] = NameTag(self.exe)
        try:
            return tag.show_tag(owner, canvas, head, partner.get("nickname") or "", partner.get("color"), action)
        except tag.win.error:
            tag.close()
            self.tags.pop(peer, None)
            return False

    def _zone(self, owner, canvas, peer, dx, dy):
        zone = self.zones.get(peer)
        if zone is None:
            zone = self.zones[peer] = MgbaClickZone(self.exe, self.gen)
        try:
            if not zone.show_zone(owner, canvas, dx, dy):
                return False
        except zone.win.error:
            zone.close()
            self.zones.pop(peer, None)
            return False
        zone.clickable(partial(self.talk, peer))
        return True

    def partners(self, now, owner, canvas, partners, local, visible):
        shown = set()
        zoned = set()
        tagged = set()
        if visible and local is not None:
            for partner in partners:
                if not partner.get("here") or partner.get("x") is None or partner.get("y") is None:
                    continue
                dx, dy = partner["x"] - local[0], partner["y"] - local[1]
                peer = partner["peer"]
                fighting = bool(partner.get("battle"))
                head = self.walker.heads.get(peer) if self.walker is not None else None
                if head is None and (self.walker is None or fighting):
                    head = project(self.engine, self.gen, dx, dy)
                if head is None:
                    continue
                if self.drawer is not None and not fighting:
                    if self.engine == "mgba" and self.gen in SPRITE_BOXES and self._zone(owner, canvas, peer, dx, dy):
                        zoned.add(peer)
                    continue
                action = partial(self.watch if fighting else self.talk, peer)
                if self.walker is not None:
                    self.walker.set_action(peer, action)
                if self.engine == "melonds" and not fighting and partner.get("invited") is None:
                    if self._tag(owner, canvas, peer, head, partner, action):
                        tagged.add(peer)
                    continue
                tag = self.tags.get(peer)
                if tag is not None:
                    tag.hide()
                label = self._label(peer)
                try:
                    label.show(owner, canvas, head, partner.get("nickname") or "", 0, 0, action,
                               invitation_frame=None if fighting else partner.get("invited"),
                               battle_frame=battle_icon_frame(now) if fighting else None,
                               plain_name=True, name_color=partner.get("color"))
                except label.win.error:
                    self._drop(peer)
                    continue
                if label.visible:
                    shown.add(peer)
        for peer, label in tuple(self.labels.items()):
            if peer not in shown:
                label.hide()
        for peer, zone in tuple(self.zones.items()):
            if peer not in zoned:
                zone.hide()
        for peer, tag in tuple(self.tags.items()):
            if peer not in tagged:
                tag.hide()

    def frame(self, now, owner, canvas, partners, local, visible):
        partners = self._mark(now, partners)
        if self.walker is not None:
            found = self.locate() if self.locate is not None and visible else None
            reader, place = found if found else (None, None)
            if place is not None and not isinstance(place, dict):
                local = place[:2]
            try:
                self.walker.animate(now, owner, canvas, partners, place, visible and place is not None, reader)
            except Exception:
                self.walker.close()
                self.walker = None
        self.partners(now, owner, canvas, partners, local, visible)

    def update(self, now, owner, canvas, partners, local, visible, in_battle, spectator=None, soul=None, map_key=None):
        partners = self._mark(now, partners)
        self.frame(now, owner, canvas, partners, local, visible and not in_battle)
        if self.drawer is not None:
            try:
                self.drawer.write(partners, map_key, local is not None and not in_battle)
            except OSError:
                pass
            peer = self.drawer.take_talk() if hasattr(self.drawer, "take_talk") else None
            if peer is not None and visible and not in_battle:
                self.talk(peer)
        notices = spectator.notices if spectator is not None and visible and in_battle else None
        self.toast.show_pending(now, owner, canvas, notices, self.talk if notices is not None else None)
        if soul is not None and soul.toast is not None:
            soul.toast.show_pending(now, owner, canvas, soul.notices if visible and not in_battle else None)
        self.toast.win.PumpWaitingMessages()

    def close(self):
        if self.closed:
            return
        self.closed = True
        if self.drawer is not None:
            self.drawer.close()
        if self.walker is not None:
            self.walker.close()
        for peer in tuple(self.labels):
            self._drop(peer)
        for tag in self.tags.values():
            tag.close()
        self.tags = {}
        for zone in self.zones.values():
            zone.close()
        self.zones = {}
        self.toast.close()

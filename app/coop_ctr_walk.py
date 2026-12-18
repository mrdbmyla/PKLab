import math

import numpy

import azahar_screens
import ctr_field
from coop_ds_walk import SpriteWindow
from ctr_avatar import SPAN, SIZE, Avatars, foot_offset
from ctr_hero import Heroes

NATIVE_W, NATIVE_H = azahar_screens.TOP
SNAP_TILES = 12.0
STRIDE = 1.1
FRAMES = 4
SPEEDS = {6: (86.0, 150.0, 300.0, 150.0, 300.0), 7: (395.0, 625.0, 1000.0, 600.0, 1000.0)}
TALK_RANGE = {6: 30, 7: 60}
HEAD_RISE = {2: 0.12, 3: 0.12, 4: 0.3}


def _color(value):
    if isinstance(value, (list, tuple)) and len(value) >= 3:
        return tuple(int(v) for v in value[:3])
    if isinstance(value, str) and len(value) == 7 and value.startswith("#"):
        try:
            return tuple(int(value[i:i + 2], 16) for i in (1, 3, 5))
        except ValueError:
            return None
    return None


class Walker:
    def __init__(self, point):
        self.point = numpy.array(point, dtype=float)
        self.yaw = 0.0
        self.travel = 0.0
        self.target = None
        self.target_at = None
        self.rate = None

    def _track(self, now, target, gen):
        key = (float(target[0]), float(target[2]))
        if key == self.target:
            return
        if self.target is not None and self.target_at is not None and now > self.target_at:
            moved = math.hypot(key[0] - self.target[0], key[1] - self.target[1])
            if moved <= SNAP_TILES * ctr_field.TILE[gen]:
                rate = min(moved / (now - self.target_at), SPEEDS[gen][2] * 3.0)
                self.rate = rate if self.rate is None else self.rate * 0.6 + rate * 0.4
        self.target, self.target_at = key, now

    def step(self, dt, target, gait, gen, now=None):
        target = numpy.array(target, dtype=float)
        if now is not None:
            self._track(now, target, gen)
        delta = target - self.point
        distance = math.hypot(delta[0], delta[2])
        tile = ctr_field.TILE[gen]
        if distance > SNAP_TILES * tile:
            self.point = target
            return False
        self.point[1] += (target[1] - self.point[1]) * min(1.0, dt * 10)
        if distance < 0.05 * tile:
            self.point[0], self.point[2] = target[0], target[2]
            return False
        speed = SPEEDS[gen][gait if gait in (0, 1, 2, 3, 4) else 0]
        if now is not None and self.rate and now - self.target_at <= 0.6:
            pace = min(speed * 3.0, max(self.rate * 1.05, distance / 0.6))
        elif now is not None:
            pace = min(speed * 3.0, max(speed, distance / 0.6))
        else:
            pace = max(speed * 1.15, min(distance * 4.0, speed * 3.0))
        move = min(distance, pace * dt)
        self.point[0] += delta[0] / distance * move
        self.point[2] += delta[2] / distance * move
        self.yaw = math.atan2(delta[0], delta[2])
        self.travel += move
        return move > 1e-3

    def frame(self, moving, gen):
        if not moving:
            return 0
        return int(self.travel / (STRIDE * ctr_field.TILE[gen]) * FRAMES) % FRAMES


class CtrSpriteWindow(SpriteWindow):
    def __init__(self, emulator, layout):
        super().__init__(emulator)
        self.layout = layout

    def show_native(self, owner, canvas, sx, sy, image, size):
        win, flags = self.win, self.constants
        if not (owner and canvas and win.IsWindowVisible(canvas) and win.IsWindowVisible(owner)
                and not win.IsIconic(owner)):
            self.hide()
            return False
        viewport = azahar_screens.find_viewport(win, canvas)
        _, _, width, height = win.GetClientRect(viewport)
        origin_x, origin_y = win.ClientToScreen(viewport, (0, 0))
        screen = self.layout.top(width, height)
        if screen is None:
            self.hide()
            return False
        left, top, top_w, top_h = screen
        scale_x, scale_y = top_w / NATIVE_W, top_h / NATIVE_H
        x0, y0 = max(0.0, sx), max(0.0, sy)
        x1, y1 = min(float(NATIVE_W), sx + image.width * size), min(float(NATIVE_H), sy + image.height * size)
        if x1 - x0 < 2 or y1 - y0 < 2:
            self.hide()
            return False
        box = tuple(round(v) for v in ((x0 - sx) / size, (y0 - sy) / size, (x1 - sx) / size, (y1 - sy) / size))
        if box[2] <= box[0] or box[3] <= box[1]:
            self.hide()
            return False
        px_left, px_top = left + x0 * scale_x, top + y0 * scale_y
        pixel_size = (max(1, round((x1 - x0) * scale_x)), max(1, round((y1 - y0) * scale_y)))
        key = (image.info.get("key", id(image)), box, pixel_size)
        changed = key != self.sprite_key
        if changed:
            self.bitmap = self._bitmap(image, box, pixel_size, 0)
            self.sprite_key = key
        self._open()
        position = (round(origin_x + px_left), round(origin_y + px_top))
        bounds = (*position, *pixel_size)
        after, placed = self._stack(owner)
        if changed or bounds != self.bounds or not self.visible:
            if not self._present(self.bitmap, pixel_size, position):
                self.hide()
                return False
            self.bounds = bounds
        if not self.visible or not placed:
            win.SetWindowPos(self.hwnd, after, 0, 0, 0, 0,
                             flags.SWP_NOACTIVATE | flags.SWP_SHOWWINDOW | flags.SWP_NOMOVE | flags.SWP_NOSIZE)
        self.visible = True
        return True


class CtrWalk:
    def __init__(self, emulator, game_key, rom_path=None):
        self.emulator = emulator
        self.gen = ctr_field.gen_of(game_key)
        self.layout = azahar_screens.Layout(emulator)
        self.avatars = Heroes(rom_path, game_key) if rom_path else Avatars()
        self.walkers = {}
        self.windows = {}
        self.heads = {}
        self.clock = None
        self.talk_range = TALK_RANGE[self.gen]

    @classmethod
    def create(cls, emulator, game_key, rom_path=None):
        return cls(emulator, game_key, rom_path)

    def _window(self, peer):
        window = self.windows.get(peer)
        if window is None:
            window = self.windows[peer] = CtrSpriteWindow(self.emulator, self.layout)
        return window

    def hide(self):
        self.heads = {}
        for window in self.windows.values():
            window.hide()

    def sprite(self, partner, walker, moving, view, camera):
        gait = partner.get("gait") if partner.get("gait") in (1, 2, 3, 4) else 0
        point = walker.point
        offset = camera - point
        flat = math.hypot(offset[0], offset[2])
        pitch = math.atan2(offset[1], flat) if flat > 1e-6 else math.pi / 2
        pitch = min(math.radians(80), max(math.radians(5), pitch))
        relative = walker.yaw - math.atan2(offset[0], offset[2])
        frame = walker.frame(moving, self.gen)
        if gait in (2, 3, 4) and not moving:
            frame = 0
        image = self.avatars.get(1 if partner.get("gender") else 0, gait, frame, pitch, relative,
                                 _color(partner.get("color")))
        return image, pitch

    def animate(self, now, owner, canvas, partners, local, visible, reader=None):
        dt = 0.0 if self.clock is None else min(0.1, max(0.0, now - self.clock))
        self.clock = now
        self.heads = {}
        if not visible or not isinstance(local, dict) or local.get("view") is None:
            self.hide()
            return
        view = local["view"]
        rotation, translation = view[:, :3], view[:, 3]
        camera = -rotation.T @ translation
        shown = set()
        order = []
        for partner in partners:
            peer = partner.get("peer")
            if not partner.get("here") or partner.get("x") is None or partner.get("y") is None:
                continue
            x, h, z, yaw, gender = ctr_field.decode(self.gen, partner, local["point"][1])
            gait = partner.get("gait") if partner.get("gait") in (1, 2, 3, 4) else 0
            walker = self.walkers.get(peer)
            if walker is None:
                walker = self.walkers[peer] = Walker((x, h, z))
            moving = walker.step(dt, (x, h, z), gait, self.gen, now)
            if not moving and yaw is not None:
                walker.yaw = yaw
            projected = ctr_field.project(view, self.gen, walker.point)
            if projected is None:
                continue
            sx, sy, per_unit = projected
            image, pitch = self.sprite(dict(partner, gender=gender), walker, moving, view, camera)
            size = per_unit * ctr_field.HEIGHT[self.gen] * SPAN / SIZE
            foot_x, foot_y = foot_offset(pitch)
            rise = 1.05 + HEAD_RISE.get(gait, 0.0)
            head = ctr_field.project(view, self.gen, walker.point + numpy.array([0.0, ctr_field.HEIGHT[self.gen] * rise, 0.0]))
            order.append((projected[2], peer, sx - foot_x * size, sy - foot_y * size, image, size, head))
        order.sort()
        for _, peer, draw_x, draw_y, image, size, head in order:
            window = self._window(peer)
            try:
                if window.show_native(owner, canvas, draw_x, draw_y, image, size):
                    shown.add(peer)
                    if head is not None:
                        self.heads[peer] = (head[0] / NATIVE_W, head[1] / NATIVE_H)
            except window.win.error:
                window.close()
                self.windows.pop(peer, None)
        for peer, window in self.windows.items():
            if peer not in shown:
                window.hide()
        for peer in tuple(self.walkers):
            if not any(partner.get("peer") == peer and partner.get("here") for partner in partners):
                self.walkers.pop(peer, None)

    def set_action(self, peer, action):
        window = self.windows.get(peer)
        if window is not None:
            window.clickable(action)

    def close(self):
        for window in self.windows.values():
            window.close()
        self.windows = {}
        closer = getattr(self.avatars, "close", None)
        if closer is not None:
            closer()

import math
from collections import OrderedDict

import numpy
from PIL import Image

SIZE = 120
SCALE = 2
SPAN = 1.8
ANCHOR_Y = 0.62
LIGHT = numpy.array([-0.45, 0.8, 0.55])
SKIN = (238, 196, 160)
CACHE = 400

BOY = {"hat": (196, 44, 56), "shirt": (52, 74, 128), "pants": (44, 46, 58), "shoes": (72, 72, 84),
       "hair": (66, 44, 34), "band": (236, 236, 236)}
GIRL = {"hat": (226, 104, 150), "shirt": (246, 244, 240), "pants": (204, 58, 78), "shoes": (110, 46, 52),
        "hair": (132, 86, 54), "band": (40, 40, 48)}
MOUNT = (74, 140, 214)
BELLY = (214, 226, 236)
LAND = (150, 104, 66)
LAND_BELLY = (222, 196, 160)
BIKE = (190, 40, 46)
TIRE = (36, 36, 42)


def _rx(angle):
    c, s = math.cos(angle), math.sin(angle)
    return numpy.array([[1, 0, 0], [0, c, -s], [0, s, c]], dtype=float)


def _ry(angle):
    c, s = math.cos(angle), math.sin(angle)
    return numpy.array([[c, 0, s], [0, 1, 0], [-s, 0, c]], dtype=float)


class Part:
    def __init__(self, center, radii, color, turn=None, clip=()):
        self.center = numpy.array(center, dtype=float)
        self.radii = numpy.array(radii, dtype=float)
        self.color = numpy.array(color, dtype=float)
        self.turn = numpy.eye(3) if turn is None else turn
        self.clip = clip

    def swung(self, pivot, turn):
        pivot = numpy.array(pivot, dtype=float)
        return Part(pivot + turn @ (self.center - pivot), self.radii, self.color, turn @ self.turn,
                    tuple((turn @ numpy.array(n), k + float(numpy.dot(turn @ numpy.array(n), pivot) - numpy.dot(n, pivot)))
                          for n, k in self.clip))

    def moved(self, offset):
        offset = numpy.array(offset, dtype=float)
        return Part(self.center + offset, self.radii, self.color, self.turn,
                    tuple((numpy.array(n), k + float(numpy.dot(n, offset))) for n, k in self.clip))


def _limb(side, top, length, radius, color, swing, pivot_z=0.0):
    pivot = (side, top, pivot_z)
    part = Part((side, top - length / 2, pivot_z), (radius, length / 2 + radius * 0.4, radius), color)
    return part.swung(pivot, _rx(swing))


def figure(gender, gait, phase, colors=None, rider=True):
    palette = dict(GIRL if gender else BOY)
    if colors is not None:
        palette["hat"] = colors
    wave = math.sin(2 * math.pi * phase)
    leg = {0: 0.42, 1: 0.75}.get(gait, 0.0) * wave
    arm = -{0: 0.35, 1: 0.8}.get(gait, 0.0) * wave
    bob = (0.012 if gait == 0 else 0.03 if gait == 1 else 0.0) * abs(math.cos(2 * math.pi * phase))
    parts = []
    lower = []
    hip = 0.4
    legs_color = SKIN if gender else palette["pants"]
    if gait == 2:
        pedal = 2 * math.pi * phase
        for side, sign in ((-0.06, 1), (0.06, -1)):
            angle = -1.1 + 0.45 * sign * math.sin(pedal)
            lower.append(_limb(side, hip, 0.36, 0.05, legs_color, angle))
            lower.append(Part((side, hip - 0.36 * math.cos(angle) + 0.02, 0.36 * -math.sin(angle) + 0.04),
                              (0.045, 0.035, 0.07), palette["shoes"]))
    elif gait in (3, 4):
        for side in (-0.07, 0.07):
            lower.append(_limb(side, hip, 0.34, 0.05, legs_color, -1.35))
            lower.append(Part((side, hip - 0.03, 0.36), (0.045, 0.07, 0.035), palette["shoes"]))
    else:
        for side, sign in ((-0.06, 1), (0.06, -1)):
            angle = leg * sign
            lower.append(_limb(side, hip, 0.36, 0.05, legs_color, angle))
            foot = numpy.array([side, hip - 0.37 * math.cos(angle), -0.37 * math.sin(angle) + 0.025])
            lower.append(Part(foot, (0.045, 0.035, 0.07), palette["shoes"]))
    parts += lower
    parts.append(Part((0, hip + 0.02, 0), (0.12, 0.075, 0.085), palette["pants"]))
    if gender:
        parts.append(Part((0, hip - 0.02, 0), (0.16, 0.11, 0.13), palette["pants"], clip=((numpy.array([0, 1.0, 0]), hip - 0.12),)))
    upper = [Part((0, 0.54, 0), (0.125, 0.15, 0.085), palette["shirt"])]
    arm_swing = arm if gait in (0, 1) else -1.0 if gait == 2 else -0.5
    for side, sign in ((-0.16, -1), (0.16, 1)):
        a = arm_swing * sign if gait in (0, 1) else arm_swing
        upper.append(_limb(side, 0.66, 0.27, 0.04, palette["shirt"] if not gender else SKIN, a))
        hand = numpy.array([side, 0.66 - 0.29 * math.cos(a), -0.29 * math.sin(a)])
        upper.append(Part(hand, (0.035, 0.035, 0.035), SKIN))
    upper.append(Part((0, 0.71, 0), (0.04, 0.04, 0.04), SKIN))
    head = 0.82
    upper.append(Part((0, head, 0), (0.13, 0.135, 0.12), SKIN))
    upper.append(Part((0, head + 0.01, -0.012), (0.137, 0.14, 0.128), palette["hair"],
                      clip=((numpy.array([0, 0.55, -0.85]), 0.4),)))
    for side in (-0.045, 0.045):
        upper.append(Part((side, head - 0.005, 0.112), (0.018, 0.03, 0.012), (34, 30, 40)))
    if gender:
        upper.append(Part((0, head - 0.16, -0.075), (0.13, 0.2, 0.06), palette["hair"]))
        upper.append(Part((0, head + 0.06, 0), (0.22, 0.016, 0.22), palette["hat"]))
        upper.append(Part((0, head + 0.08, 0), (0.125, 0.085, 0.125), palette["hat"], clip=((numpy.array([0, 1.0, 0]), head + 0.06),)))
        upper.append(Part((0, head + 0.085, 0), (0.128, 0.022, 0.128), palette["band"]))
    else:
        upper.append(Part((0, head + 0.05, -0.005), (0.142, 0.1, 0.142), palette["hat"], clip=((numpy.array([0, 1.0, 0]), head + 0.04),)))
        upper.append(Part((0, head + 0.045, 0.1), (0.11, 0.014, 0.09), palette["hat"], clip=((numpy.array([0, 0, 1.0]), 0.06),)))
        upper.append(Part((0, head + 0.06, -0.005), (0.145, 0.018, 0.145), palette["band"]))
    lean = 0.18 if gait == 1 else 0.3 if gait == 2 else 0.0
    if lean:
        upper = [p.swung((0, hip, 0), _rx(lean)) for p in upper]
    parts += upper
    lift = 0.0
    if gait == 2:
        lift = 0.2
        parts = [p.moved((0, lift, -0.04)) for p in parts] if rider else []
        for z in (-0.3, 0.3):
            parts.append(Part((0, 0.17, z), (0.018, 0.17, 0.17), TIRE))
            parts.append(Part((0, 0.17, z), (0.022, 0.05, 0.05), (200, 200, 206)))
        parts.append(Part((0, 0.36, 0.0), (0.025, 0.035, 0.3), BIKE, _rx(0.25)))
        parts.append(Part((0, 0.3, -0.12), (0.025, 0.16, 0.03), BIKE, _rx(-0.3)))
        parts.append(Part((0, 0.62, 0.27), (0.17, 0.018, 0.022), (60, 60, 66)))
        parts.append(Part((0, 0.6, -0.06), (0.06, 0.02, 0.08), (40, 40, 44)))
    elif gait == 3:
        lift = 0.2
        sway = 0.015 * math.sin(2 * math.pi * phase)
        parts = [p.moved((0, lift + sway, -0.08)) for p in parts] if rider else []
        parts.append(Part((0, 0.1 + sway, -0.05), (0.3, 0.15, 0.46), MOUNT))
        parts.append(Part((0, 0.06 + sway, -0.05), (0.27, 0.1, 0.42), BELLY, clip=((numpy.array([0, -1.0, 0]), -0.05 - sway),)))
        parts.append(Part((0, 0.28 + sway, 0.44), (0.12, 0.13, 0.13), MOUNT))
        for side in (-0.05, 0.05):
            parts.append(Part((side, 0.31 + sway, 0.555), (0.018, 0.026, 0.01), (30, 30, 40)))
        for side in (-0.3, 0.3):
            parts.append(Part((side, 0.06 + sway, 0.12), (0.14, 0.025, 0.1), MOUNT, _ry(0.5 if side > 0 else -0.5)))
    elif gait == 4:
        stride = 0.5 * math.sin(2 * math.pi * phase)
        lift = 0.42
        parts = [p.moved((0, lift + 0.02 * abs(stride), -0.06)) for p in parts] if rider else []
        parts.append(Part((0, 0.42, -0.04), (0.2, 0.17, 0.42), LAND))
        parts.append(Part((0, 0.36, -0.04), (0.17, 0.11, 0.36), LAND_BELLY, clip=((numpy.array([0, -1.0, 0]), -0.33),)))
        parts.append(Part((0, 0.6, 0.44), (0.11, 0.12, 0.15), LAND, _rx(0.3)))
        for side in (-0.04, 0.04):
            parts.append(Part((side, 0.65, 0.58), (0.016, 0.024, 0.01), (30, 30, 40)))
        for side in (-0.12, 0.12):
            parts.append(Part((side, 0.74, 0.4), (0.03, 0.06, 0.03), (236, 226, 206), _rx(-0.6)))
        for x_side, z_side, sign in ((-0.12, 0.25, 1), (0.12, 0.25, -1), (-0.12, -0.3, -1), (0.12, -0.3, 1)):
            parts.append(_limb(x_side, 0.36, 0.33, 0.055, LAND, stride * sign, z_side))
    else:
        parts = [p.moved((0, bob, 0)) for p in parts] if rider else []
    return parts


def _trace(parts, pitch, yaw):
    n = SIZE * SCALE
    span = SPAN
    coords = (numpy.arange(n) + 0.5) / n * span - span / 2
    cp, sp = math.cos(pitch), math.sin(pitch)
    inverse = _ry(-yaw)
    right = inverse @ numpy.array([1.0, 0.0, 0.0])
    up = inverse @ numpy.array([0.0, cp, -sp])
    forward = inverse @ numpy.array([0.0, -sp, -cp])
    anchor = numpy.array([0.0, ANCHOR_Y, 0.0])
    depth = numpy.full((n, n), numpy.inf)
    color = numpy.zeros((n, n, 3))
    light = inverse @ (LIGHT / numpy.linalg.norm(LIGHT))
    for part in parts:
        offset = part.center - anchor
        cx, cy = float(offset @ right), float(offset @ up)
        reach = float(part.radii.max()) * 1.05
        c0 = max(0, int((cx - reach + span / 2) / span * n))
        c1 = min(n, int((cx + reach + span / 2) / span * n) + 2)
        r0 = max(0, int((span / 2 - cy - reach) / span * n))
        r1 = min(n, int((span / 2 - cy + reach) / span * n) + 2)
        if c0 >= c1 or r0 >= r1:
            continue
        sx, sy = numpy.meshgrid(coords[c0:c1], -coords[r0:r1])
        origin = anchor + sx[..., None] * right + sy[..., None] * up - 4.0 * forward
        rot = part.turn
        local_o = ((origin - part.center) @ rot) / part.radii
        local_d = (rot.T @ forward) / part.radii
        a = float(local_d @ local_d)
        b = 2 * (local_o @ local_d)
        c = numpy.einsum("ijk,ijk->ij", local_o, local_o) - 1
        disc = b * b - 4 * a * c
        hit = disc >= 0
        if not hit.any():
            continue
        root = numpy.sqrt(numpy.where(hit, disc, 0))
        t = (-b - root) / (2 * a)
        point = origin + t[..., None] * forward
        for normal, limit in part.clip:
            hit &= point @ normal >= limit
        window = depth[r0:r1, c0:c1]
        hit &= t < window
        if not hit.any():
            continue
        local = (local_o + t[..., None] * local_d) / part.radii
        normal = local @ rot.T
        normal /= numpy.linalg.norm(normal, axis=-1, keepdims=True) + 1e-9
        shade = normal @ light
        tone = numpy.where(shade > 0.35, 1.0, numpy.where(shade > -0.15, 0.8, 0.62))
        rim = numpy.clip(1 - numpy.abs(normal @ forward), 0, 1) ** 4 * 0.12
        value = part.color[None, None, :] * (tone + rim)[..., None]
        depth[r0:r1, c0:c1] = numpy.where(hit, t, window)
        color[r0:r1, c0:c1] = numpy.where(hit[..., None], value, color[r0:r1, c0:c1])
    return depth, color


def _shadow(alpha_shape, pitch, gait):
    n = SIZE * SCALE
    coords = (numpy.arange(n) + 0.5) / n * SPAN - SPAN / 2
    sx, sy = numpy.meshgrid(coords, -coords)
    cp, sp = math.cos(pitch), math.sin(pitch)
    ground_y = (sy + ANCHOR_Y * cp) / max(0.05, sp)
    width = 0.42 if gait == 3 else 0.3 if gait == 4 else 0.2
    depth = 0.55 if gait in (3, 4) else 0.17 if gait != 2 else 0.4
    inside = (sx / width) ** 2 + (ground_y / depth) ** 2
    return numpy.clip(1.2 - inside, 0, 1) * 0.42


def render(gender, gait, phase, pitch, yaw, colors=None):
    depth, color = _trace(figure(gender, gait, phase, colors), pitch, yaw)
    return compose(depth, color, pitch, gait)


def compose(depth, color, pitch, gait):
    solid = numpy.isfinite(depth)
    edge = numpy.zeros_like(solid)
    finite = numpy.where(solid, depth, 1e9)
    for dy, dx in ((0, 1), (1, 0), (0, -1), (-1, 0)):
        other = numpy.roll(numpy.roll(finite, dy, 0), dx, 1)
        edge |= solid & ((other - finite) > 0.06)
    color = numpy.where(edge[..., None], color * 0.32, color)
    ring = numpy.zeros_like(solid)
    for dy, dx in ((0, 2), (2, 0), (0, -2), (-2, 0), (1, 1), (-1, -1), (1, -1), (-1, 1)):
        ring |= numpy.roll(numpy.roll(solid, dy, 0), dx, 1)
    ring &= ~solid
    shadow = _shadow(solid, pitch, gait)
    rgba = numpy.zeros(solid.shape + (4,))
    rgba[..., 3] = numpy.where(solid, 255, numpy.where(ring, 230, shadow * 255))
    rgba[..., :3] = numpy.where(solid[..., None], color, numpy.where(ring[..., None], 24, 0))
    if gait == 3:
        coords = (numpy.arange(SIZE * SCALE) + 0.5) / (SIZE * SCALE) * SPAN - SPAN / 2
        sx, sy = numpy.meshgrid(coords, -coords)
        ground_y = (sy + ANCHOR_Y * math.cos(pitch)) / max(0.05, math.sin(pitch))
        foam = ((sx / 0.5) ** 2 + (ground_y / 0.62) ** 2)
        band = (foam > 0.8) & (foam < 1.0) & ~solid & ~ring
        rgba[..., :3] = numpy.where(band[..., None], 236, rgba[..., :3])
        rgba[..., 3] = numpy.where(band, 200, rgba[..., 3])
    premultiplied = rgba.copy()
    premultiplied[..., :3] *= rgba[..., 3:4] / 255
    image = Image.fromarray(numpy.clip(premultiplied, 0, 255).astype(numpy.uint8), "RGBA")
    small = image.resize((SIZE, SIZE), Image.BOX)
    pixels = numpy.asarray(small).astype(float)
    alpha = pixels[..., 3:4]
    pixels[..., :3] = numpy.where(alpha > 0, pixels[..., :3] * 255 / numpy.maximum(alpha, 1), 0)
    return Image.fromarray(numpy.clip(pixels, 0, 255).astype(numpy.uint8), "RGBA")


def foot_offset(pitch):
    ground = -ANCHOR_Y * math.cos(pitch)
    return SIZE / 2, SIZE / 2 - ground / SPAN * SIZE


def pixels_per_unit():
    return SIZE / SPAN


class Avatars:
    def __init__(self):
        self.cache = OrderedDict()

    def get(self, gender, gait, frame, pitch, yaw, colors=None):
        key = (gender, gait, frame, round(math.degrees(pitch) / 5), int(round(yaw / (math.pi / 8))) % 16, colors)
        image = self.cache.get(key)
        if image is None:
            image = render(gender, gait, frame / 4, math.radians(key[3] * 5), key[4] * math.pi / 8, colors)
            image.info["key"] = key
            self.cache[key] = image
            while len(self.cache) > CACHE:
                self.cache.popitem(last=False)
        else:
            self.cache.move_to_end(key)
        return image

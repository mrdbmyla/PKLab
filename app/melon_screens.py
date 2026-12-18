import math

ASPECTS = {0: 1.0, 4: (5 / 3) / (4 / 3), 1: (16 / 9) / (4 / 3), 2: (21 / 9) / (4 / 3)}


def _apply(m, x, y):
    return m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]


def _mul(a, b):
    return (a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1],
            a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3],
            a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5])


def _then(m, other):
    return _mul(other, m)


def _translate(x, y):
    return 1.0, 0.0, 0.0, 1.0, float(x), float(y)


def _scale(x, y):
    return float(x), 0.0, 0.0, float(y), 0.0, 0.0


ROTATIONS = {0: (1.0, 0.0, 0.0, 1.0, 0.0, 0.0), 1: (0.0, 1.0, -1.0, 0.0, 0.0, 0.0),
             2: (-1.0, 0.0, 0.0, -1.0, 0.0, 0.0), 3: (0.0, -1.0, 1.0, 0.0, 0.0, 0.0)}


def _aspect(value, width, height):
    if value == 3:
        return (width / height) / (4 / 3) if height else 1.0
    return ASPECTS.get(value, 1.0)


def screen_matrices(width, height, settings):
    layout = int(settings.get("ScreenLayout", 0))
    rotation = int(settings.get("ScreenRotation", 0)) % 4
    sizing = int(settings.get("ScreenSizing", 0))
    gap = max(0, min(500, int(settings.get("ScreenGap", 0))))
    integer = bool(settings.get("IntegerScaling", False))
    swapped = bool(settings.get("ScreenSwap", False))
    if width <= 0 or height <= 0 or layout not in (0, 1, 2) or sizing not in (0, 1, 2, 4, 5):
        return None
    if layout == 0:
        layout = 1 if rotation % 2 == 0 else 2
    top_aspect = _aspect(int(settings.get("ScreenAspectTop", 0)), width, height)
    bottom_aspect = _aspect(int(settings.get("ScreenAspectBot", 0)), width, height)
    base = _translate(-128, -96)
    top = _then(_then(base, _scale(top_aspect, 1)), ROTATIONS[rotation])
    bottom = _then(_then(base, _scale(bottom_aspect, 1)), ROTATIONS[rotation])
    points = [list(_apply(top, 0, 0)), list(_apply(top, 256, 192)),
              list(_apply(bottom, 0, 0)), list(_apply(bottom, 256, 192))]
    first, count = 0, 4
    if sizing in (4, 5):
        primary = 0 if sizing == 4 else 2
        span_x = abs(points[primary][0] - points[primary + 1][0])
        span_y = abs(points[primary][1] - points[primary + 1][1])
        factor = min(width / span_x, height / span_y)
        if integer and factor >= 1:
            factor = math.floor(factor)
        if sizing == 4:
            top = _then(top, _scale(factor, factor))
        else:
            bottom = _then(bottom, _scale(factor, factor))
        for point in points[primary:primary + 2]:
            point[0] *= factor
            point[1] *= factor
        first, count = primary, 2
    else:
        axis = 1 if layout == 1 else 0
        narrow = (layout == 1 and rotation % 2 == 0) or (layout == 2 and rotation % 2 == 1)
        offset = ((192.0 if narrow else 256.0) + gap) / 2
        if (rotation in (1, 2)) ^ swapped:
            offset = -offset
        shift_top = (-offset if axis == 0 else 0.0, -offset if axis == 1 else 0.0)
        shift_bottom = (offset if axis == 0 else 0.0, offset if axis == 1 else 0.0)
        top = _then(top, _translate(*shift_top))
        bottom = _then(bottom, _translate(*shift_bottom))
        points[0][axis] -= offset
        points[1][axis] -= offset
        points[2][axis] += offset
        points[3][axis] += offset
        if sizing == 0:
            xs, ys = [p[0] for p in points], [p[1] for p in points]
            factor = min(width / (max(xs) - min(xs)), height / (max(ys) - min(ys)))
            if integer and factor >= 1:
                factor = math.floor(factor)
            top = _then(top, _scale(factor, factor))
            bottom = _then(bottom, _scale(factor, factor))
            for point in points:
                point[0] *= factor
                point[1] *= factor
        else:
            primary = 0 if sizing == 1 else 2
            secondary = 2 if sizing == 1 else 0

            def spans(index):
                xs = [points[index][0], points[index + 1][0]]
                ys = [points[index][1], points[index + 1][1]]
                if layout == 2:
                    return max(max(xs), -min(xs)), max(ys) - min(ys)
                return max(xs) - min(xs), max(max(ys), -min(ys))

            primary_w, primary_h = spans(primary)
            secondary_w, secondary_h = spans(secondary)
            primary_scale = min(width / primary_w, height / primary_h)
            secondary_scale = 1.0
            if layout == 2:
                if width - primary_w * primary_scale < secondary_w:
                    primary_scale = min((width - secondary_w) / primary_w, primary_scale)
                else:
                    secondary_scale = min((width - primary_w * primary_scale) / secondary_w, secondary_scale)
            else:
                if height - primary_h * primary_scale < secondary_h:
                    primary_scale = min((height - secondary_h) / primary_h, primary_scale)
                else:
                    secondary_scale = min((height - primary_h * primary_scale) / secondary_h, secondary_scale)
            if integer and primary_scale >= 1:
                primary_scale = math.floor(primary_scale)
                secondary_scale = max(1.0, math.floor(secondary_scale)) if secondary_scale >= 1 else secondary_scale
            top_scale = primary_scale if sizing == 1 else secondary_scale
            bottom_scale = secondary_scale if sizing == 1 else primary_scale
            top = _then(top, _scale(top_scale, top_scale))
            bottom = _then(bottom, _scale(bottom_scale, bottom_scale))
            for index, factor in ((0, top_scale), (1, top_scale), (2, bottom_scale), (3, bottom_scale)):
                points[index][0] *= factor
                points[index][1] *= factor
    chosen = points[first:first + count]
    xs, ys = [p[0] for p in chosen], [p[1] for p in chosen]
    tx = width / 2 - (max(xs) - min(xs)) / 2 - min(xs)
    ty = height / 2 - (max(ys) - min(ys)) / 2 - min(ys)
    top = _then(top, _translate(tx, ty)) if sizing != 5 else None
    bottom = _then(bottom, _translate(tx, ty)) if sizing != 4 else None
    return top, bottom


def matrix_rect(matrix):
    if matrix is None:
        return None
    corners = [_apply(matrix, x, y) for x, y in ((0, 0), (256, 0), (0, 192), (256, 192))]
    xs, ys = [c[0] for c in corners], [c[1] for c in corners]
    return min(xs), min(ys), max(xs) - min(xs), max(ys) - min(ys)


def to_window(matrix, x, y):
    return _apply(matrix, x, y)


def rotation_of(matrix):
    a, b = matrix[0], matrix[1]
    if abs(a) >= abs(b):
        return 0 if a > 0 else 2
    return 1 if b > 0 else 3

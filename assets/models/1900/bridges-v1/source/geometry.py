"""WWO 1900 procedural geometry. Public API uses right-handed Y-up coordinates.

All boxes use (center_x, bottom_y, center_z, width_x, height_y, depth_z).
Colors are named sRGB swatches, converted to linear light in the GLB writer.
"""

import math


PALETTE = {
    # Additional swatches from Atlantic, East Asia and East Med
    "roof": (0.17, 0.215, 0.23),
    "coal": (0.10, 0.115, 0.12),
    "oak": (0.30, 0.245, 0.185),
    "tile": (0.22, 0.28, 0.29),
    "red": (0.43, 0.18, 0.14),
    "plaster": (0.55, 0.54, 0.48),
    "steel": (0.28, 0.32, 0.32),
    "granite": (0.43, 0.44, 0.41),
    "trim": (0.48, 0.44, 0.34),
    "terra": (0.40, 0.235, 0.17),
    "cream": (0.53, 0.49, 0.40),
    "rust": (0.53, 0.31, 0.225),
    "oxblood": (0.29, 0.145, 0.115),
    "brass": (0.58, 0.445, 0.235),
    "stone": (0.48, 0.435, 0.355),
    "stone2": (0.405, 0.378, 0.329),
    "stone_light": (0.555, 0.508, 0.421),
    "stone_dark": (0.305, 0.290, 0.257),
    "sand": (0.50, 0.422, 0.299),
    "ochre": (0.475, 0.366, 0.215),
    "brick": (0.355, 0.206, 0.170),
    "brick2": (0.414, 0.264, 0.206),
    "slate": (0.204, 0.245, 0.273),
    "slate2": (0.259, 0.293, 0.310),
    "copper": (0.223, 0.345, 0.291),
    "copper2": (0.270, 0.389, 0.331),
    "iron": (0.137, 0.164, 0.174),
    "iron2": (0.220, 0.240, 0.233),
    "glass": (0.167, 0.246, 0.273),
    "window": (0.105, 0.142, 0.158),
    "window_warm": (0.284, 0.258, 0.191),
    "foundation": (0.155, 0.170, 0.168),
    "foundation2": (0.184, 0.194, 0.181),
    "gold": (0.510, 0.401, 0.216),
    "iron_ochre": (0.456, 0.346, 0.218),
    "wood": (0.274, 0.209, 0.155),
    "leaf": (0.164, 0.257, 0.190),
    "leaf2": (0.216, 0.291, 0.204),
    "tile_green": (0.226, 0.315, 0.267),
    "tile_ochre": (0.409, 0.342, 0.208),
}


def color(c):
    return PALETTE[c] if isinstance(c, str) else tuple(c[:3])


def sub(a, b):
    return tuple(a[i] - b[i] for i in range(3))


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return sum(a[i] * b[i] for i in range(3))


def norm(a):
    return math.sqrt(dot(a, a))


def unit(a):
    k = norm(a)
    if k < 1e-12:
        raise ValueError("zero vector")
    return tuple(v / k for v in a)


class Mesh:
    def __init__(self, name):
        self.name = name
        self.vertices = []
        self.faces = []
        self.colors = []
        self.tags = []
        self.foundations = []
        self.features = []
        self._transforms = []

    @property
    def tris(self):
        return len(self.faces)

    def _point(self, p):
        return tuple(map(float, p))

    def tri(self, a, b, c, col, tag="architecture"):
        vs = [self._point(p) for p in (a, b, c)]
        if norm(cross(sub(vs[1], vs[0]), sub(vs[2], vs[0]))) < 1e-9:
            raise ValueError(f"Degenerate triangle in {self.name}, {tag}: {vs}")
        i = len(self.vertices)
        self.vertices.extend(vs)
        self.faces.append((i, i + 1, i + 2))
        self.colors.append(color(col))
        self.tags.append(tag)

    def quad(self, a, b, c, d, col, tag="architecture"):
        self.tri(a, b, c, col, tag)
        self.tri(a, c, d, col, tag)

    def box(self, x, y, z, w, h, d, col, tag="architecture"):
        if min(w, h, d) <= 0:
            raise ValueError("Box dimensions must be positive")
        x0, x1 = x - w / 2, x + w / 2
        y0, y1 = y, y + h
        z0, z1 = z - d / 2, z + d / 2
        p = [
            (x0, y0, z0),
            (x1, y0, z0),
            (x1, y0, z1),
            (x0, y0, z1),
            (x0, y1, z0),
            (x1, y1, z0),
            (x1, y1, z1),
            (x0, y1, z1),
        ]
        for f in [(0, 1, 2, 3), (4, 7, 6, 5), (3, 2, 6, 7), (1, 0, 4, 5), (0, 3, 7, 4), (2, 1, 5, 6)]:
            self.quad(*(p[i] for i in f), col, tag)

    def rect_frustum(self, x, y, z, w, d, topw, topd, h, col):
        p = [
            (x - w / 2, y, z - d / 2),
            (x + w / 2, y, z - d / 2),
            (x + w / 2, y, z + d / 2),
            (x - w / 2, y, z + d / 2),
            (x - topw / 2, y + h, z - topd / 2),
            (x + topw / 2, y + h, z - topd / 2),
            (x + topw / 2, y + h, z + topd / 2),
            (x - topw / 2, y + h, z + topd / 2),
        ]
        for f in [(0, 1, 2, 3), (4, 7, 6, 5), (3, 2, 6, 7), (1, 0, 4, 5), (0, 3, 7, 4), (2, 1, 5, 6)]:
            self.quad(*(p[i] for i in f), col)

    def beam(self, a, b, w, col, n=4, depth=None):
        v = unit(sub(b, a))
        helper = (0, 1, 0) if abs(v[1]) < 0.9 else (0, 0, 1)
        u = unit(cross(v, helper))
        q = cross(v, u)
        if n == 4:
            h = depth if depth is not None else w
            base = [
                tuple(a[k] + s * w / 2 * u[k] + t * h / 2 * q[k] for k in range(3))
                for s, t in [(-1, -1), (1, -1), (1, 1), (-1, 1)]
            ]
        else:
            base = [
                tuple(
                    a[k]
                    + w / 2 * (math.cos(2 * math.pi * i / n) * u[k] + math.sin(2 * math.pi * i / n) * q[k])
                    for k in range(3)
                )
                for i in range(n)
            ]
        top = [tuple(p[k] + b[k] - a[k] for k in range(3)) for p in base]
        for i in range(1, n - 1):
            self.tri(base[0], base[i + 1], base[i], col)
            self.tri(top[0], top[i], top[i + 1], col)
        for i in range(n):
            j = (i + 1) % n
            self.quad(base[i], base[j], top[j], top[i], col)

    def summary(self):
        return {
            "name": self.name,
            "tris": self.tris,
            "foundations": len(self.foundations),
            "bbox": {
                "min": [min(v[k] for v in self.vertices) for k in range(3)],
                "max": [max(v[k] for v in self.vertices) for k in range(3)],
            },
        }

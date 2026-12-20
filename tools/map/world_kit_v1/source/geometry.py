"""WWO 1900 procedural geometry. Public API uses right-handed Y-up coordinates.

All boxes use (center_x, bottom_y, center_z, width_x, height_y, depth_z).
Colors are named sRGB swatches, converted to linear light in the GLB writer.
No shared city platform: foundation_rect/polygon records each independent footing.
"""

import math
from contextlib import contextmanager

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


def triangulate2d(poly):
    """Ear clipping. Polygon is a list of 2D points, returns consistently CCW triples."""
    area = sum(
        poly[i][0] * poly[(i + 1) % len(poly)][1] - poly[(i + 1) % len(poly)][0] * poly[i][1]
        for i in range(len(poly))
    )
    ix = list(range(len(poly))) if area > 0 else list(reversed(range(len(poly))))

    def orient(a, b, c):
        return (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])

    result = []
    while len(ix) > 3:
        for k in range(len(ix)):
            a, b, c = ix[k - 1], ix[k], ix[(k + 1) % len(ix)]
            if orient(poly[a], poly[b], poly[c]) <= 1e-10:
                continue
            inside = False
            for p in ix:
                if p in (a, b, c):
                    continue
                if all(orient(poly[v], poly[w], poly[p]) >= -1e-10 for v, w in ((a, b), (b, c), (c, a))):
                    inside = True
                    break
            if not inside:
                result.append((a, b, c))
                ix.pop(k)
                break
        else:
            raise ValueError("Invalid polygon or collinear contour")
    result.append(tuple(ix))
    return result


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
        x, y, z = map(float, p)
        for tx, ty, tz, yaw in reversed(self._transforms):
            c, s = math.cos(yaw), math.sin(yaw)
            x, z = c * x + s * z, -s * x + c * z
            x += tx
            y += ty
            z += tz
        return (x, y, z)

    @contextmanager
    def at(self, x=0, y=0, z=0, yaw=0):
        """Local placement; yaw in degrees, positive about +Y."""
        self._transforms.append((x, y, z, math.radians(yaw)))
        try:
            yield self
        finally:
            self._transforms.pop()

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

    def prism(self, poly, y0, y1, col, tag="architecture"):
        """Closed extrusion of an arbitrary simple x,z polygon."""
        poly = list(poly)
        ts = triangulate2d(poly)
        area = sum(
            poly[i][0] * poly[(i + 1) % len(poly)][1] - poly[(i + 1) % len(poly)][0] * poly[i][1]
            for i in range(len(poly))
        )
        if area < 0:
            poly.reverse()
            ts = triangulate2d(poly)
        for a, b, c in ts:
            self.tri(
                (poly[a][0], y0, poly[a][1]),
                (poly[b][0], y0, poly[b][1]),
                (poly[c][0], y0, poly[c][1]),
                col,
                tag,
            )
            self.tri(
                (poly[c][0], y1, poly[c][1]),
                (poly[b][0], y1, poly[b][1]),
                (poly[a][0], y1, poly[a][1]),
                col,
                tag,
            )
        for i in range(len(poly)):
            a, b = poly[i], poly[(i + 1) % len(poly)]
            self.quad((a[0], y0, a[1]), (a[0], y1, a[1]), (b[0], y1, b[1]), (b[0], y0, b[1]), col, tag)

    def foundation_rect(self, x, z, w, d, overhang=0.10):
        if not 0 <= overhang <= 0.1767:
            raise ValueError("Footing corner overhang must be <= .25")
        return self.foundation_polygon(
            [(x - w / 2, z - d / 2), (x + w / 2, z - d / 2), (x + w / 2, z + d / 2), (x - w / 2, z + d / 2)],
            [
                (x - w / 2 - overhang, z - d / 2 - overhang),
                (x + w / 2 + overhang, z - d / 2 - overhang),
                (x + w / 2 + overhang, z + d / 2 + overhang),
                (x - w / 2 - overhang, z + d / 2 + overhang),
            ],
        )

    def foundation_polygon(self, wall, skirt=None):
        skirt = skirt or wall
        start = self.tris
        self.prism(skirt, -0.35, 0, "foundation", "foundation")
        self.foundations.append(
            {
                "wall": [(self._point((x, 0, z))[0], self._point((x, 0, z))[2]) for x, z in wall],
                "skirt": [(self._point((x, 0, z))[0], self._point((x, 0, z))[2]) for x, z in skirt],
                "triangle_start": start,
                "triangle_count": self.tris - start,
                "top_y": 0.0,
                "bottom_y": -0.35,
            }
        )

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

    def pyramid(self, x, y, z, w, d, h, col):
        p = [
            (x - w / 2, y, z - d / 2),
            (x + w / 2, y, z - d / 2),
            (x + w / 2, y, z + d / 2),
            (x - w / 2, y, z + d / 2),
        ]
        t = (x, y + h, z)
        self.quad(*p, col)
        for i in range(4):
            self.tri(p[i], t, p[(i + 1) % 4], col)

    def gable_roof(self, x, y, z, w, d, h, col):
        a = (x - w / 2, y, z - d / 2)
        b = (x + w / 2, y, z - d / 2)
        c = (x + w / 2, y, z + d / 2)
        e = (x - w / 2, y, z + d / 2)
        f = (x, y + h, z - d / 2)
        g = (x, y + h, z + d / 2)
        self.quad(a, b, c, e, col)
        self.quad(a, e, g, f, col)
        self.quad(b, f, g, c, col)
        self.tri(a, f, b, col)
        self.tri(e, c, g, col)

    def hip_roof(self, x, y, z, w, d, h, col):
        a = (x - w / 2, y, z - d / 2)
        b = (x + w / 2, y, z - d / 2)
        c = (x + w / 2, y, z + d / 2)
        e = (x - w / 2, y, z + d / 2)
        self.quad(a, b, c, e, col)
        if d >= w:
            f = (x, y + h, z - d / 2 + w / 2)
            g = (x, y + h, z + d / 2 - w / 2)
            if d - w < 1e-5:
                for p, q in [(a, e), (e, c), (c, b), (b, a)]:
                    self.tri(p, q, f, col)
            else:
                self.quad(a, e, g, f, col)
                self.quad(b, f, g, c, col)
                self.tri(a, f, b, col)
                self.tri(e, c, g, col)
        else:
            f = (x - w / 2 + d / 2, y + h, z)
            g = (x + w / 2 - d / 2, y + h, z)
            self.quad(a, f, g, b, col)
            self.quad(e, c, g, f, col)
            self.tri(a, e, f, col)
            self.tri(b, g, c, col)

    def rings(self, x, z, profile, col, n=8, phase=0, zscale=1.0, cap=True):
        """Lathe of (y,radius) profile; zero radius allowed only at endpoints."""
        ring = []
        for y, r in profile:
            ring.append(
                [
                    (
                        x + r * math.cos(2 * math.pi * i / n + phase),
                        y,
                        z + r * zscale * math.sin(2 * math.pi * i / n + phase),
                    )
                    for i in range(n)
                ]
                if r > 1e-9
                else [(x, y, z)]
            )
        for j in range(len(ring) - 1):
            a, b = ring[j], ring[j + 1]
            for i in range(n):
                k = (i + 1) % n
                if len(b) == 1:
                    self.tri(a[i], b[0], a[k], col)
                elif len(a) == 1:
                    self.tri(a[0], b[i], b[k], col)
                else:
                    self.quad(a[i], b[i], b[k], a[k], col)
        if cap:
            if len(ring[0]) > 1:
                for i in range(1, n - 1):
                    self.tri(ring[0][0], ring[0][i], ring[0][i + 1], col)
            if len(ring[-1]) > 1:
                for i in range(1, n - 1):
                    self.tri(ring[-1][0], ring[-1][i + 1], ring[-1][i], col)

    def cylinder(self, x, y, z, r, h, col, n=8, r_top=None):
        self.rings(x, z, [(y, r), (y + h, r if r_top is None else r_top)], col, n)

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

    def panel(self, x, y, z, w, h, col="window", plane="z", flip=False):
        """Thin facade relief without textures. y is the bottom edge."""
        if plane == "z":
            p = [(x - w / 2, y, z), (x + w / 2, y, z), (x + w / 2, y + h, z), (x - w / 2, y + h, z)]
        else:
            p = [(x, y, z + w / 2), (x, y, z - w / 2), (x, y + h, z - w / 2), (x, y + h, z + w / 2)]
        if flip:
            p.reverse()
        self.quad(*p, col, "facade")

    def center(self):
        lo = [min(v[k] for v in self.vertices) for k in range(3)]
        hi = [max(v[k] for v in self.vertices) for k in range(3)]
        dx, dz = (lo[0] + hi[0]) / 2, (lo[2] + hi[2]) / 2
        self.vertices = [(x - dx, y, z - dz) for x, y, z in self.vertices]
        for f in self.foundations:
            for key in ["wall", "skirt"]:
                f[key] = [(x - dx, z - dz) for x, z in f[key]]
        return self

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

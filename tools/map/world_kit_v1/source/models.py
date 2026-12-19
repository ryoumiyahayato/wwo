"""WWO 1900 rigid silhouettes. Model space X right, Y up, Z forward."""

from math import cos, sin, pi, radians
from geometry import Mesh

CATALOG = [
    ("village_west_europe", "西欧石村", "Stone hamlet"),
    ("village_east_asia", "东亚院落", "Tile courtyard"),
    ("village_med_ottoman", "地中海村镇", "Terracotta village"),
    ("village_industrial_farm", "工业带农庄", "Mill farm"),
    ("site_coal_mine", "煤矿井架", "Coal mine"),
    ("site_oil_derrick", "木构油井", "Oil derrick"),
    ("site_iron_quarry", "露天铁矿", "Iron quarry"),
    ("site_heavy_mill", "重工厂房", "Heavy mill"),
    ("site_river_wharf", "内河货栈", "River wharf"),
    ("site_sea_port", "海港突堤", "Seaport"),
    ("unit_steam_train", "蒸汽列车", "Steam train"),
    ("unit_river_barge", "内河货驳", "River barge"),
    ("unit_cargo_steamer", "远洋货轮", "Cargo steamer"),
    ("unit_predreadnought", "前无畏舰", "Pre-dreadnought"),
]
LIMITS = {"village": (220, 380), "site": (250, 450), "unit": (150, 350)}


def circle(x, z, r, n, rz=None):
    return [(x + r * cos(2 * pi * i / n), z + (rz or r) * sin(2 * pi * i / n)) for i in range(n)]


class Kit(Mesh):
    def block(self, x, z, w, d, h, col, margin=0.075):
        self.foundation_rect(x, z, w, d, margin)
        self.box(x, 0, z, w, h, d, col)

    def drum(self, x, z, r, h, c, n=8, top=None):
        self.foundation_polygon(circle(x, z, r, n), circle(x, z, r + 0.07, n))
        self.cylinder(x, 0, z, r, h, c, n, top)

    def windows(self, x, y, z, w, d, cols, h, span, c="window", sides="frlb"):
        for side in sides:
            axis = side in "rl"
            with self.at(x, y, z, {"f": 0, "r": 90, "l": -90, "b": 180}[side]):
                length, depth = (d, w) if axis else (w, d)
                for j in range(cols):
                    self.panel(((j + 0.5) / cols - 0.5) * length, 0, depth / 2 + 0.012, span, h, c)

    def house(self, x, z, w, d, h, wall, roof, peak, yaw=0, hip=False, chimney=False):
        with self.at(x, 0, z, yaw):
            self.block(0, 0, w, d, h, wall)
            (self.hip_roof if hip else self.gable_roof)(0, h, 0, w + 0.23, d + 0.23, peak, roof)
            self.panel(0, 0.01, d / 2 + 0.013, w * 0.25, h * 0.68, "wood")
            for s in [-1, 1]:
                self.panel(s * w * 0.32, h * 0.34, d / 2 + 0.012, w * 0.13, h * 0.31)
            self.windows(0, h * 0.34, 0, w, d, 3, h * 0.31, 0.25, sides="rl")
            self.windows(0, h * 0.34, 0, w, d, 1, h * 0.31, 0.26, sides="b")
            if chimney:
                self.box(-w * 0.22, h, -d * 0.24, 0.33, peak + 0.34, 0.38, "brick")

    def cypress(self, x, z, h):
        self.drum(x, z, 0.125, h * 0.36, "wood", 4)
        self.rings(x, z, [(h * 0.19, 0.08), (h * 0.45, 0.42), (h, 0)], "leaf", 5)

    def mast(self, z, bottom, top, w=0.085):
        self.box(0, bottom, z, w, top - bottom, w, "oak")
        self.box(0, top - 0.33, z, w * 10, 0.064, 0.07, "steel")


def village_west_europe(m):
    # Chapel, bell tower, three offset crofts and a cypress
    with m.at(-1.75, 0, -1.55, -8):
        m.block(0, 0, 2.12, 3.12, 2.12, "stone_light", 0.035)
        m.gable_roof(0, 2.12, 0, 2.36, 3.34, 1.15, "slate")
        m.windows(0, 0.64, 0, 2.12, 3.12, 4, 1.05, 0.245, sides="rl")
        m.windows(0, 0.64, 0, 2.12, 3.12, 2, 0.94, 0.26, sides="b")
        m.block(0, 2.22, 1.23, 1.18, 3.94, "stone", 0.028)
        m.panel(0, 0.01, 2.825, 0.56, 1.27, "wood")
        m.windows(0, 2.94, 2.22, 1.23, 1.18, 2, 0.74, 0.22)
        m.box(0, 3.89, 2.22, 1.41, 0.18, 1.36, "stone_light")
        m.pyramid(0, 4.07, 2.22, 1.51, 1.48, 1.92, "slate")
        m.box(0, 5.92, 2.22, 0.08, 0.57, 0.08, "gold")
        m.box(0, 6.2, 2.22, 0.39, 0.08, 0.08, "gold")
    m.house(1.8, -2.04, 2.1, 2.94, 1.55, "stone", "brick", 0.96, 72, chimney=True)
    m.house(2.56, 1.14, 1.85, 2.57, 1.38, "cream", "slate2", 0.85, -12, chimney=True)
    m.house(-0.71, 2.94, 1.58, 2.54, 1.17, "stone2", "brick2", 0.8, 83)
    m.cypress(-3.52, 0.75, 3.17)


def village_east_asia(m):
    # Swept eaves, two roof pitches, raised ridge tiles
    def hall(x, z, w, d, h, angle):
        with m.at(x, 0, z, angle):
            m.block(0, 0, w, d, h, "plaster")
            for j in range(-2, 3):
                m.panel(
                    j * w * 0.19,
                    0.1 if j == 0 else h * 0.28,
                    d / 2 + 0.02,
                    w * 0.146,
                    h * (0.78 if j == 0 else 0.51),
                    "wood" if j == 0 else "glass",
                )
            if angle == 0:
                m.windows(0, h * 0.28, 0, w, d, 2, h * 0.51, 0.28, sides="rl")
            m.panel(0, h - 0.15, d / 2 + 0.016, w, 0.13, "red")
            m.rect_frustum(0, h, 0, w + 0.69, d + 0.7, w + 0.24, d * 0.81, 0.22, "tile")
            m.hip_roof(0, h + 0.22, 0, w + 0.24, d * 0.81, 0.65, "roof")
            m.box(0, h + 0.82, 0, w - d * 0.81 + 0.64, 0.14, 0.17, "tile")

    hall(0, -2.05, 5.65, 1.91, 1.64, 0)
    for s in (-1, 1):
        hall(s * 2.56, 0.97, 2.98, 1.42, 1.27, -s * 90)
        m.block(s * 2.1, 2.96, 2.65, 0.27, 1.04, "sand", 0.023)
        m.box(s * 2.1, 1, 2.96, 2.76, 0.15, 0.42, "tile")
    m.block(0, 2.96, 1.42, 0.5, 1.36, "red", 0.035)
    m.panel(0, 0.01, 3.222, 1.07, 1.2, "wood")
    m.hip_roof(0, 1.36, 2.96, 2.19, 1, 0.49, "tile")

    for x, z in [(-0.76, 0.25), (0.74, 0.92)]:
        with m.at(x, 0, z, 9):
            m.block(0, 0, 1.16, 1.55, 0.058, "ochre", 0.03)
            for a in (-0.32, 0, 0.32):
                m.quad(
                    (a - 0.13, 0.07, -0.66),
                    (a - 0.13, 0.07, 0.66),
                    (a + 0.13, 0.07, 0.66),
                    (a + 0.13, 0.07, -0.66),
                    "brass",
                )


def village_med_ottoman(m):
    m.house(2.18, -1.62, 2.52, 3.07, 2.72, "cream", "terra", 0.79, 12, True)
    with m.at(2.18, 0, -1.62, 12):
        m.windows(0, 0.46, 0, 2.52, 3.07, 3, 0.35, 0.26, sides="rlb")
        m.box(0, 2.38, 0, 2.66, 0.19, 3.21, "wood")
    m.house(-1.18, 2.14, 2.11, 2.73, 1.83, "stone_light", "rust", 0.63, 68, True)
    m.house(2.13, 1.99, 2.05, 2.32, 1.31, "stone", "brick", 0.66, -9, True)
    m.block(-1.68, -1.4, 2.62, 2.56, 1.92, "stone_light")
    m.windows(-1.68, 0.44, -1.4, 2.62, 2.56, 3, 0.81, 0.29)
    m.rings(-1.68, -1.4, [(1.92, 1.24), (2.41, 1.04), (2.78, 0.62), (2.95, 0)], "copper", 8)
    m.drum(-3.55, -0.21, 0.31, 3.67, "cream", 6, 0.26)
    m.cylinder(-3.55, 3.38, -0.21, 0.48, 0.27, "stone", 6)
    m.rings(-3.55, -0.21, [(3.64, 0.23), (4.33, 0.23), (5.25, 0)], "slate", 6)


def village_industrial_farm(m):
    m.house(-1.96, -1.58, 2.46, 3.5, 1.96, "brick2", "slate", 1.21, -7, chimney=True)
    m.house(1.95, 2.13, 2.06, 3.04, 1.54, "brick", "roof", 0.92, 87)
    m.house(-1.48, 2.27, 1.77, 2.52, 1.27, "stone", "brick", 0.63, 80, True)
    with m.at(1.7, 0, -1.28, 21):
        m.drum(0, 0, 1.12, 3.6, "brick", 8, 0.68)
        m.rings(0, 0, [(3.59, 0.94), (4.11, 0.64), (4.58, 0)], "slate", 8)
        m.box(0, 3.52, 0.54, 0.28, 0.28, 1.38, "iron_ochre")
        for j in range(4):
            a = radians(28 + j * 90)

            def p(t, b, z):
                return (t * cos(a) - b * sin(a), 3.66 + t * sin(a) + b * cos(a), z)

            m.beam(p(0, 0, 1.18), p(2.57, 0, 1.18), 0.102, "wood")
            for side in (1, -1):
                panel = [
                    p(t, b, 1.18 + side * 0.016)
                    for t, b in [(0.56, 0), (2.54, 0), (2.54, 0.47), (0.56, 0.24)]
                ]
                m.quad(*panel[::side], "cream")
        m.quad((-0.24, 0.1, 1.122), (0.24, 0.1, 1.122), (0.24, 1.13, 1.0), (-0.24, 1.13, 1.0), "wood")
    m.drum(-3.69, 1.1, 0.53, 2.21, "stone2", 5)
    m.rings(-3.69, 1.1, [(2.21, 0.61), (2.67, 0)], "brick", 5)


def build(name):
    m = Kit(name)
    globals()[name](m)
    return m.center()


def site_coal_mine(m):
    m.house(-2.7, -0.64, 2.28, 3.59, 1.93, "brick", "slate", 0.88, chimney=True)
    m.block(0.45, -1, 2.24, 2.13, 1.08, "brick2")
    m.panel(0.45, 0.01, 0.08, 1.3, 0.95, "coal")
    with m.at(0.45, 1.08, -1):
        for x in [-0.82, 0.82]:
            for s in [-1, 1]:
                m.beam((x, -0.05, 0.88 * s), (x, 3.47, 0.23 * s), 0.19, "iron")
            m.beam((x, 0.13, -0.86), (x, 2.52, 0.39), 0.15, "steel", 3)
        m.box(0, 3.28, 0, 2.16, 0.24, 1.34, "iron2")
        m.box(0, 3.5, 0, 0.34, 0.48, 0.35, "iron")
        m.box(0, 3.9, 0, 2.1, 0.18, 0.18, "brass")
        for x in [-0.8, 0.8]:
            # Open rims and crossed spokes in the YZ plane
            def p(j, r, dx=0):
                a = j * pi / 4
                return x + dx, 4 + r * cos(a), r * sin(a)

            for j in range(8):
                for s in [-1, 1]:
                    q = [
                        p(j, 0.82, 0.067 * s),
                        p(j + 1, 0.82, 0.067 * s),
                        p(j + 1, 0.62, 0.067 * s),
                        p(j, 0.62, 0.067 * s),
                    ]
                    m.quad(*q[::s], "iron_ochre")
                m.quad(
                    p(j, 0.62, 0.067),
                    p(j + 1, 0.62, 0.067),
                    p(j + 1, 0.62, -0.067),
                    p(j, 0.62, -0.067),
                    "iron2",
                )
                m.quad(
                    p(j, 0.82, -0.067),
                    p(j + 1, 0.82, -0.067),
                    p(j + 1, 0.82, 0.067),
                    p(j, 0.82, 0.067),
                    "iron",
                )
            for j in [1, 3]:
                m.beam(p(j, 0.69), p(j + 4, 0.69), 0.129, "iron2", 3)
    for x, z, r, h in [(-0.76, 2.46, 1.33, 1.37), (1.94, 1.48, 1.21, 1.11)]:
        m.foundation_polygon(circle(x, z, r, 6), circle(x, z, r + 0.08, 6))
        m.rings(x, z, [(0, r), (0.55 * h, 0.72 * r), (h, 0)], "coal", 6)


def site_oil_derrick(m):
    with m.at(-1.25, 0, -0.45):
        for s in [-1, 1]:
            for t in [-1, 1]:
                m.block(s * 1.38, t * 1.38, 0.39, 0.39, 0.32, "stone2", 0.055)
                m.beam((s * 1.38, 0.25, t * 1.38), (s * 0.33, 6.73, t * 0.33), 0.19, "oak")

        def radius(y):
            return 1.38 - 1.05 * (y - 0.25) / 6.48

        for a in (0, 90, 180, 270):
            with m.at(yaw=a):
                for j, (y, u) in enumerate(zip([0.38, 2.46, 4.58], [2.46, 4.58, 6.6])):
                    r = radius(y)
                    q = radius(u)
                    sign = (-1) ** j
                    if a in (0, 90) or j != 1:
                        m.beam((-r * sign, y, r), (q * sign, u, q), 0.157, "wood", 3)
                    if j < 2:
                        m.beam((-q, u, q), (q, u, q), 0.165, "iron_ochre", 3)
        m.box(0, 6.58, 0, 1.14, 0.21, 1.14, "wood")
        m.pyramid(0, 6.79, 0, 0.83, 0.72, 0.45, "iron")
        m.beam((0, 0.42, 0), (0, 6.61, 0), 0.186, "iron", 3)
        m.block(0, 0, 0.76, 0.84, 0.57, "steel")
    m.cylinder(2.05, 2.5, -0.77, 0.21, 0.24, "gold", 4)
    m.drum(2.05, -0.77, 1.28, 2.17, "steel", 7)
    m.rings(2.05, -0.77, [(2.17, 1.35), (2.6, 0)], "iron", 7)
    m.block(1.89, 1.87, 2.49, 1.44, 1.2, "brick2")
    m.gable_roof(1.89, 1.2, 1.87, 2.68, 1.66, 0.51, "roof")
    m.panel(1.89, 0.01, 2.606, 0.77, 1.02, "wood")
    m.windows(1.89, 0.38, 1.87, 2.49, 1.44, 2, 0.52, 0.32, sides="r")


def site_iron_quarry(m):
    # Irregular rim with three ore benches cut down into the mound
    outline = [
        (-3, -1.9),
        (-1.5, -3.1),
        (0.94, -3.22),
        (3.11, -2.06),
        (3.64, -0.42),
        (3.28, 1.42),
        (1.51, 2.52),
        (-1.24, 2.48),
        (-3.39, 1.74),
        (-3.72, -0.25),
    ]
    m.foundation_polygon(outline, [(x * 1.02, z * 1.02) for x, z in outline])
    heights = [0.96, 1.16, 1.08, 0.91, 0.82, 0.59, 0.51, 0.48, 0.74, 0.88]

    def ledge(r, y, uneven=True):
        return [(r * x, y * (heights[j] if uneven else 1), r * z) for j, (x, z) in enumerate(outline)]

    m.prism(outline, 0, 0.12, "stone_dark")
    a = ledge(1, 0.12, False)
    for r, y, c in [
        (0.86, 2.42, "stone2"),
        (0.75, 2.42, "sand"),
        (0.69, 1.67, "rust"),
        (0.57, 1.67, "stone"),
        (0.52, 1.02, "brick2"),
        (0.4, 1.02, "ochre"),
        (0.32, 0.29, "oxblood"),
    ]:
        b = ledge(r, y)
        for i in range(10):
            m.quad(a[i - 1], b[i - 1], b[i], a[i], c if i % 4 or c != "stone2" else "stone_dark")
        a = b
    for i in range(10):
        m.tri(a[i - 1], (0, 0.2, 0), a[i], "iron2")
    with m.at(1.59, 0, 1.42, -19):
        for z in [-1.02, 0.06, 1.41, 2.57]:
            for x in [-0.37, 0.37]:
                if z < 2:
                    m.box(x, 0.17, z, 0.155, 1.69, 0.16, "wood")
                else:
                    m.block(x, z, 0.18, 0.18, 1.86, "wood", 0.05)
        m.box(0, 1.83, 0.88, 1.11, 0.19, 4.51, "oak")
        for x in [-0.31, 0.31]:
            m.box(x, 2.02, 0.88, 0.07, 0.08, 4.53, "iron")
        for z in [-0.24, 1.23]:
            m.box(0, 2.1, z, 0.8, 0.17, 0.94, "iron")
            m.rect_frustum(0, 2.27, z, 0.59, 0.72, 0.99, 1.13, 0.55, "steel")
            m.pyramid(0, 2.82, z, 0.92, 1.05, 0.26, "brick2")


def site_heavy_mill(m):
    for x, h in [(-1.85, 5.86), (0.1, 6.67)]:
        m.drum(x, -2.73, 0.55, h, "brick", 6, 0.32)
        m.cylinder(x, h - 0.28, -2.73, 0.4, 0.32, "stone2", 6)
        cap = circle(x, -2.73, 0.275, 6)
        for j in range(1, 5):
            m.tri(*[(cap[k][0], h + 0.048, cap[k][1]) for k in [0, j + 1, j]], "coal")
    for j in range(3):
        x = -2.49 + j * 1.89
        m.block(x, 0.68, 1.77, 4.44, 2.34, "brick" if j != 1 else "brick2", 0.048)
        m.gable_roof(x, 2.34, 0.68, 1.884, 4.69, 0.68, "roof" if j != 1 else "slate")
        m.panel(x, 0.02, 2.916, 1.13, 1.26, "wood")
        m.windows(x, 1.57, 0.68, 1.77, 4.44, 3, 0.55, 0.29, sides="f")
        if j != 1:
            for y in [0.34, 1.55]:
                m.windows(x, y, 0.68, 1.77, 4.44, 5, 0.61, 0.38, sides="l" if j == 0 else "r")
    with m.at(3.34, 0, -0.16):
        for s in [-1, 1]:
            for t in [-1, 1]:
                m.block(0.78 * s, 1.69 * t, 0.16, 0.16, 1.63, "iron2", 0.04)
        m.gable_roof(0, 1.63, 0, 2.03, 3.89, 0.45, "slate2")
        m.block(0, 0, 1.07, 2.91, 0.68, "oak")
        m.box(0, 0.68, 0.2, 0.79, 0.42, 2.47, "iron_ochre")


def site_river_wharf(m):
    # Two fingers with separate pile shoes and a staggered row of freight
    m.block(-1.42, -1.11, 2.89, 5.72, 0.72, "oak")
    m.box(-1.42, 0.72, -1.96, 2.64, 1.84, 3.53, "brick2")
    m.gable_roof(-1.42, 2.56, -1.96, 2.98, 3.94, 0.93, "slate")
    m.panel(-1.42, 0.73, -0.18, 1.38, 1.51, "wood")
    m.windows(-1.42, 1.47, -1.96, 2.64, 3.53, 4, 0.71, 0.47, sides="rl")
    for x, z, d in [(1.08, 0.22, 6.12), (3.04, -0.56, 4.56)]:
        m.box(x, 0.47, z, 1.94, 0.25, d, "oak")
        for s in [-1, 1]:
            for t in [-1, 1]:
                m.block(x + 0.74 * s, z + t * (d / 2 - 0.19), 0.21, 0.21, 0.96, "wood", 0.045)
        for j in range(1, 9):
            v = z - d / 2 + j * d / 9
            m.quad(
                (x - 0.955, 0.723, v),
                (x - 0.955, 0.723, v + 0.034),
                (x + 0.955, 0.723, v + 0.034),
                (x + 0.955, 0.723, v),
                "wood",
            )

    for x, z, h in [
        (-1.96, 0.63, 0.73),
        (-1.02, 1.1, 0.58),
        (1.27, -1.93, 0.93),
        (2.29, -2.12, 0.76),
        (2.97, -1.2, 0.64),
        (1.15, 1.58, 0.65),
    ]:
        m.box(x, 0.72, z, 0.79, h, 0.78, "iron_ochre")
        m.panel(x, 0.72, z + 0.395, 0.135, h, "wood")
        m.quad(
            (x - 0.067, 0.727 + h, z - 0.39),
            (x - 0.067, 0.727 + h, z + 0.39),
            (x + 0.067, 0.727 + h, z + 0.39),
            (x + 0.067, 0.727 + h, z - 0.39),
            "wood",
        )
    m.box(1.08, 0.72, -0.41, 0.18, 2.9, 0.18, "oak")
    m.beam((1.08, 2.55, -0.4), (3.42, 3.46, 0.39), 0.13, "wood")
    m.beam((1.08, 3.61, -0.4), (3.42, 3.46, 0.39), 0.039, "iron", 3)
    m.box(3.42, 1.43, 0.39, 0.046, 2.07, 0.046, "iron")


def site_sea_port(m):
    m.block(-2.02, -1.23, 3.14, 5.9, 0.84, "stone2")
    for i in [-1, 1]:
        x = -2.02 + i * 0.73
        m.box(x, 0.84, -1.91, 1.44, 1.94, 4.1, "brick")
        m.gable_roof(x, 2.78, -1.91, 1.46, 4.41, 0.67, "slate")
        m.panel(x, 0.85, 0.16, 0.96, 1.25, "wood")
        m.windows(x, 2.21, -1.91, 1.44, 4.1, 2, 0.42, 0.4, sides="f")
        m.windows(x, 1.68, -1.91, 1.44, 4.1, 5, 0.69, 0.46, sides="r" if i == 1 else "l")
    outline = [(-0.27, -2.04), (2.37, -2.04), (2.37, 3.41), (1.87, 3.91), (0.23, 3.91), (-0.27, 3.41)]
    m.foundation_polygon(outline)
    m.prism(outline, 0, 0.84, "stone")
    m.prism(outline, 0.84, 0.98, "stone_light")
    for s in [-1, 1]:
        m.box(1.05 + 0.94 * s, 0.98, 0.87, 0.078, 0.073, 5.39, "iron")
        for t in [-1, 1]:
            m.beam(
                (1.05 + 0.94 * s, 1, 0.83 + 0.86 * t), (1.05 + 0.59 * s, 2.56, 0.83 + 0.6 * t), 0.245, "iron"
            )
    m.box(1.05, 2.42, 0.83, 1.97, 0.29, 1.79, "steel")
    with m.at(1.05, 2.71, 0.83, 76):
        m.cylinder(0, 0, 0, 0.71, 0.34, "iron", 8)
        m.box(0, 0.34, -0.4, 1.33, 1.13, 1.51, "brick2")
        m.box(0, 1.47, -0.4, 1.49, 0.16, 1.68, "roof")
        m.box(0, 1.63, -0.84, 0.213, 0.76, 0.213, "iron")
        m.windows(0, 0.81, -0.4, 1.33, 1.51, 2, 0.49, 0.41, sides="rlf")
        for s in [-1, 1]:
            m.beam((s * 0.54, 0.44, 0.29), (s * 0.093, 2.77, 3.42), 0.17, "iron_ochre")
            m.beam((s * 0.54, 1.45, -0.92), (s * 0.1, 2.77, 3.42), 0.057, "iron", 3)
        m.beam((0, 2.77, 3.42), (0, 0.03, 3.42), 0.049, "iron", 3)
        m.box(0, -0.14, 3.42, 0.19, 0.22, 0.19, "gold")
    for x, z in [(-2.49, 0.96), (-1.51, 0.87), (1.07, -1.19), (1.09, 2.88)]:
        m.box(x, 0.84 if x < 0 else 0.98, z, 0.81, 0.72, 0.86, "oak")


def disc(m, x, y, z, r, n, c, sign=1):
    points = [(x, y + r * cos(2 * pi * i / n), z + r * sin(2 * pi * i / n)) for i in range(n)]
    for j in range(1, n - 1):
        m.tri(*[points[k] for k in [0, j, j + 1][::sign]], c)


def unit_steam_train(m):
    # Axle silhouettes share the chassis. The pilot is at the positive Z end.
    def undercarriage(z, d, wheels):
        m.box(0, 0.19, z, 1.01, 0.38, d, "coal")
        for s in (-1, 1):
            m.panel(0.517 * s, 0.455, z, d, 0.11, "oxblood", "x", s < 0)
        for s in [-1, 1]:
            for at, r in wheels:
                disc(m, 0.553 * s, r, z + at, r, 6, "iron2" if r > 0.3 else "iron", s)

    for z in [-5.83, -1.78]:
        undercarriage(z, 3.88, [(-1.29, 0.25), (1.29, 0.25)])
        m.box(0, 0.57, z, 1.22, 1.13, 3.7, "copper2")
        m.rect_frustum(0, 1.7, z, 1.42, 3.93, 1.08, 3.81, 0.21, "slate")
        for s in [-1, 1]:
            for i in range(5):
                m.panel(s * 0.619, 0.99, z + (i - 2) * 0.68, 0.48, 0.49, "window", "x", s < 0)
            m.panel(s * 0.619, 1.53, z, 3.57, 0.044, "gold", "x", s < 0)
    undercarriage(1.45, 2.23, [(-0.7, 0.235), (0.7, 0.235)])
    m.box(0, 0.57, 1.45, 1.16, 0.71, 2.09, "iron")
    m.pyramid(0, 1.28, 1.45, 1.09, 2.01, 0.33, "coal")
    undercarriage(5.15, 4.9, [(-1.54, 0.43), (-0.54, 0.43), (0.46, 0.43), (1.76, 0.246)])
    m.box(0, 0.57, 3.48, 1.29, 1.37, 1.36, "brick")
    m.box(0, 1.94, 3.48, 1.53, 0.18, 1.6, "roof")
    m.windows(0, 1.25, 3.48, 1.29, 1.36, 2, 0.5, 0.43, sides="rl")
    m.beam((0, 1.08, 4.1), (0, 1.08, 7.33), 1.08, "iron", 6)
    m.cylinder(0, 1.43, 6.89, 0.21, 0.87, "coal", 5, 0.32)
    m.cylinder(0, 1.44, 5.11, 0.26, 0.48, "brass", 5)
    for s in [-1, 1]:
        m.panel(s * 0.59, 0.363, 4.61, 2.23, 0.118, "rust", "x", s < 0)
    m.panel(0, 0.36, 7.607, 1.47, 0.21, "red")
    m.panel(0, 0.928, 7.342, 0.31, 0.31, "gold")


def hull(m, beam, length, height, paint, deck, water="oxblood", barge=False):
    # Ruled hull sides flare above a flat cut at the waterline.
    shape = [
        (-0.66, -1),
        (0.66, -1),
        (1, -0.81),
        (1, 0.55),
        (0.76, 0.84),
        (0, 1),
        (-0.76, 0.84),
        (-1, 0.55),
        (-1, -0.81),
    ]
    if barge:
        shape = [
            (-0.72, -1),
            (0.72, -1),
            (1, -0.89),
            (1, 0.82),
            (0.75, 1),
            (-0.75, 1),
            (-1, 0.82),
            (-1, -0.89),
        ]

    def row(scale, y):
        return [(x * beam * scale / 2, y, z * length * (0.68 + 0.32 * scale) / 2) for x, z in shape]

    a = row(0.84, 0)
    for j in range(1, len(a) - 1):
        m.tri(a[0], a[j], a[j + 1], water)
    for scale, y, c in [(0.91, height * 0.23, water), (1, height, paint)]:
        b = row(scale, y)
        for i in range(len(a)):
            m.quad(a[i - 1], b[i - 1], b[i], a[i], c)
        a = b
    for j in range(1, len(a) - 1):
        m.tri(a[0], a[j + 1], a[j], deck)


def funnel(m, z, y, r, h, col, n=6):
    m.rings(0, z, [(y, r), (y + h * 0.81, r)], col, n, cap=False)
    m.rings(0, z, [(y + h * 0.81, r), (y + h, r)], "coal", n, cap=False)
    cap = circle(0, z, r, n)
    for i in range(1, n - 1):
        m.tri(*[(cap[k][0], y + h, cap[k][1]) for k in [0, i + 1, i]], "coal")


def bridge(m, z, y, w, d, h, c, roof):
    m.box(0, y, z, w, h, d, c)
    m.windows(0, y + h * 0.42, z, w, d, 3, h * 0.39, w * 0.213, sides="f")
    m.windows(0, y + h * 0.42, z, w, d, 3, h * 0.39, d * 0.205, sides="rl")
    m.box(0, y + h, z, w + 0.23, 0.108, d + 0.23, roof)


def unit_river_barge(m):
    hull(m, 2.78, 9.28, 0.64, "copper", "oak", barge=True)
    m.box(0, 0.64, -2.29, 2.24, 0.66, 2.99, "cream")
    m.windows(0, 0.85, -2.29, 2.24, 2.99, 4, 0.29, 0.44, sides="rl")
    m.box(0, 1.3, -2.29, 2.53, 0.13, 3.26, "slate")
    bridge(m, -1.63, 1.43, 1.62, 1.27, 0.94, "stone_light", "roof")
    funnel(m, -3.2, 1.43, 0.264, 1.62, "brick2")
    for x in [-0.566, 0.566]:
        for z in [0.05, 1.57, 3.09]:
            h = 0.79 if z == 1.57 else 0.56
            m.box(x, 0.64, z, 1.055, h, 1.39, "iron_ochre" if x < 0 else "stone")
            m.quad(
                (x - 0.53, 0.655 + h, z - 0.07),
                (x - 0.53, 0.655 + h, z + 0.07),
                (x + 0.53, 0.655 + h, z + 0.07),
                (x + 0.53, 0.655 + h, z - 0.07),
                "wood",
            )
            m.panel(x + (0.534 if x > 0 else -0.534), 0.64, z, 0.14, h, "wood", "x", x < 0)
    m.mast(4.13, 0.64, 2.21)
    m.beam((0, 1.89, 4.13), (0, 2.46, -1.05), 0.044, "wood", 3)
    for s in [-1, 1]:
        m.box(1.26 * s, 0.64, 1.75, 0.16, 0.35, 0.16, "iron")
    for s in [-1, 1]:
        m.box(1.08 * s, 0.64, 1.62, 0.11, 0.17, 4.46, "wood")


def unit_cargo_steamer(m):
    hull(m, 2.95, 14.46, 1.31, "iron", "oak")
    m.box(0, 1.31, -0.47, 2.55, 0.84, 3.81, "stone_light")
    m.windows(0, 1.62, -0.47, 2.55, 3.81, 6, 0.31, 0.31, sides="rl")
    m.box(0, 2.15, -0.47, 2.79, 0.14, 4.08, "cream")
    bridge(m, 0.68, 2.29, 2.44, 1.37, 0.81, "cream", "slate")
    funnel(m, -1.02, 2.29, 0.44, 2.04, "iron_ochre", 6)
    for z in [-5.36, -3.34, 2.61, 4.81]:
        m.box(0, 1.31, z, 1.93, 0.26, 1.48, "brick2")
        m.quad(
            (-0.89, 1.58, z - 0.66),
            (-0.89, 1.58, z + 0.66),
            (0.89, 1.58, z + 0.66),
            (0.89, 1.58, z - 0.66),
            "stone2",
        )
    for z in [-4.35, 3.69]:
        m.mast(z, 1.31, 4.97, 0.104)
        for s in [-1, 1]:
            m.beam((0, 1.69, z), (0, 3.04, z + 1.74 * s), 0.105, "iron_ochre", 3)
            m.beam((0, 4.62, z), (0, 3.04, z + 1.74 * s), 0.041, "iron", 3)
    m.beam((0, 4.62, -4.35), (0, 4.62, 3.69), 0.036, "iron", 3)


def unit_predreadnought(m):
    # Single rigid map piece. Raised bow, compact bridge and paired funnels.
    hull(m, 3.64, 13.56, 1.22, "slate", "stone2")
    m.box(0, 1.22, 0, 2.78, 0.64, 6.93, "steel")
    m.windows(0, 1.42, 0, 2.78, 6.93, 5, 0.238, 0.46, sides="rl")
    m.box(0, 1.86, 0, 2.98, 0.153, 7.11, "stone")
    bridge(m, 2.43, 2.013, 2.28, 1.41, 0.82, "granite", "iron")
    for z in [-1.12, 0.66]:
        funnel(m, z, 2.013, 0.485, 1.96, "iron_ochre")
    for s in [-1, 1]:
        m.cylinder(0, 1.22, s * 4.64, 1.01, 0.71, "iron2", 6, 0.86)
        for x in [-0.262, 0.262]:
            m.box(x, 1.56, s * 5.96, 0.158, 0.175, 1.48, "iron")
    for z, h in [(-2.74, 4.31), (1.54, 4.94)]:
        m.mast(z, 2.013, h, 0.151)
        m.pyramid(0, h - 0.91, z, 1.02, 0.84, 0.244, "slate")

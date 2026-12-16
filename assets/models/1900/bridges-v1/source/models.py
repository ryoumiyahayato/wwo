"""World Kit coordinates. All four decks run from z=-6 to +6."""
from math import pi, cos, sin
from geometry import Mesh

CATALOG = [
    ("bridge_timber_truss", "木石桁架桥", "Timber truss"),
    ("bridge_stone_arch", "三孔石拱桥", "Stone arches"),
    ("bridge_iron_truss", "铆接单线铁路桥", "Riveted through truss"),
    ("bridge_viaduct_rail", "复线高架铁路桥", "Double-track viaduct"),
]
LIMITS = dict(zip((c[0] for c in CATALOG), [(150, 260), (220, 360), (260, 420), (300, 450)]))


def pier(m, z, w, top, material, cap):
    m.foundations.append(z)
    m.rect_frustum(0, -.5, z, w, .82, w-.32, .56, top+.32, material)
    m.box(0, top-.18, z, w-.04, .18, .76, cap)


def strip(m, width, y, z, d, color):
    x = width/2
    m.quad((-x,y,z), (-x,y,z+d), (x,y,z+d), (x,y,z), color)


def timber(m):
    for z in (-5.55, 0, 5.55):
        pier(m, z, 2.52, .58, "stone_dark", "stone")
    m.box(0, .58, 0, 2.16, .22, 12, "oak")
    for i in range(16):
        strip(m, 2.12, .805, -5.99+i*.75, .72, ["ochre","sand","trim"][i%3])
    for x in (-1, 1):
        m.box(x, 1.84, 0, .19, .17, 5.94, "wood")
        for i in range(4):
            a, b = (.76, 1.92) if i%2 == 0 else (1.92, .76)
            m.beam((x,a,(i-2)*2.86), (x,b,(i-1)*2.86), .165, "terra")
        m.box(x, .73, 0, .18, 1.19, .18, "wood")
    m.deck_y = .805


def stone(m):
    for z in (-5.55,-1.85,1.85,5.55):
        pier(m, z, 3.25, .44, "stone2", "stone_light")
        m.box(0, .44, z, 2.62, 1.28, .56, "stone")
    for z in (-3.7, 0, 3.7):
        # Radial voussoirs and spandrels on both elevations, shared soffit.
        def section(x, i):
            t = i*pi/6
            return [(x, .44+h*sin(t), z-r*cos(t)) for r,h in ((1.57,.93),(1.8,1.17))] + [
                (x,1.72,z-1.8*cos(t))]
        for i in range(6):
            for x in (-1.3,1.3):
                a,b,c = section(x,i)
                d,e,f = section(x,i+1)
                order = 1 if x>0 else -1
                shade = "cream" if i%2==0 else "stone_light"
                m.quad(*(a,b,e,d)[::order], shade)
                m.quad(*(b,c,f,e)[::order], "stone2")
            m.quad(section(1.3,i)[0], section(1.3,i+1)[0],
                   section(-1.3,i+1)[0], section(-1.3,i)[0], "stone_dark")
    m.box(0,1.72,0,2.84,.17,12,"stone")
    for x in (-1.29,1.29):
        m.box(x,1.89,0,.22,.33,12,"cream")
    m.deck_y = 1.89


def tracks(m, y, width, centers):
    m.box(0,y-.22,0,width,.22,12,"slate")
    for i in range(16):
        strip(m,width-.38,y+.006,-5.78+i*.75,.25,"wood" if i%2 else "oak")
    for center in centers:
        for x in (center-.43,center+.43):
            m.box(x,y,0,.095,.09,12,"steel")
    m.deck_y = y+.09


def iron(m):
    for z in (-5.55,5.55):
        pier(m,z,3.04,1.03,"stone2","granite")
    tracks(m,1.25,2.65,[0])
    for x in (-1.22,1.22):
        m.box(x,1.17,0,.20,.28,12,"coal")
        m.box(x,3.35,0,.20,.21,7.86,"iron")
        for i in range(6):
            a,b = (1.3,3.45) if i%2==0 else (3.45,1.3)
            m.beam((x,a,(i-3)*1.92),(x,b,(i-2)*1.92),.17,"iron")
        for i in range(7):
            z = (i-3)*1.92
            y = 3.43 if i%2 else 1.32
            u = x*1.0825
            sign = 1 if x>0 else -1
            # Exposed gusset with two bronze rivet heads.
            m.quad(*[(u,y+dy,z+dz) for dy,dz in
                     [(-.16,-.2),(.16,-.2),(.16,.2),(-.16,.2)]][::sign],"iron2")
            for dy in (-.079,.079):
                m.tri(*[(u+.004*sign,y+dy+j,z+k) for j,k in
                        [(-.044,-.05),(.05,0),(-.044,.05)]][::sign],"brass")
    for z in (-3.84,0,3.84):
        m.box(0,3.36,z,2.4,.175,.19,"iron2")


def viaduct(m):
    for z in (-5.55,-1.85,1.85,5.55):
        pier(m,z,4.28,2.18,"brick2","stone_light")

    tracks(m,3.36,4.04,[-.92,.92])
    for x in (-1.91,1.91):
        m.box(x,3.14,0,.22,.38,12,"iron")
        m.box(x,2.18,0,.2,.17,12,"iron2")
        for i in range(6):
            a,b = (2.25,3.28) if i%2==0 else (3.28,2.25)
            m.beam((x,a,(i-3)*1.85),(x,b,(i-2)*1.85),.146,"copper")
    for z in (-5.55,-1.85,1.85,5.55):
        m.box(0,2.19,z,3.72,.95,.22,"slate2")


def build(name):
    m = Mesh(name)
    [timber,stone,iron,viaduct][list(LIMITS).index(name)](m)
    return m

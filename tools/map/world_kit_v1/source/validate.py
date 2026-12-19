"""Validate each final GLB, matching face order to the procedural footprints."""

import json, math, sys
from collections import Counter
from pathlib import Path
from geometry import cross, sub, norm, dot, PALETTE
from models import CATALOG, LIMITS, build
from glb_io import read_glb, accessor, srgb_to_linear

EPS = 1e-5


def require(condition, what):
    if not condition:
        raise ValueError(what)


def area(ring):
    return abs(sum(a * d - b * c for (a, b), (c, d) in zip(ring, ring[1:] + ring[:1]))) / 2


def separated(a, b):
    # Convex polygons used by this set. Test the axes of both contours.
    for p in [a, b]:
        for (x, y), (u, v) in zip(p, p[1:] + p[:1]):

            def project(ring):
                return [(X - x) * (v - y) - (Y - y) * (u - x) for X, Y in ring]

            aa, bb = project(a), project(b)
            if max(aa) < min(bb) or max(bb) < min(aa):
                return True
    return False


def footings(m, tris, cols):
    occupied = set()
    details = []
    contacts = set()
    stone = tuple(map(srgb_to_linear, PALETTE["foundation"]))
    for f in m.foundations:
        occupied.update(range(f["triangle_start"], f["triangle_start"] + f["triangle_count"]))
    for i, t in enumerate(tris):
        if i in occupied:
            continue
        require(min(p[1] for p in t) >= 0, "unregistered below-grade face")
        if max(p[1] for p in t) == 0:
            contacts.update((round(p[0], 5), round(p[2], 5)) for p in t)
    support = set()
    for k, f in enumerate(m.foundations):
        start = f["triangle_start"]
        edges = Counter()
        top = set()
        top_area = bottom_area = 0.0
        for i in range(start, start + f["triangle_count"]):
            a, b, c = tris[i]
            edges.update([(a, b), (b, c), (c, a)])
            require(math.dist(cols[i][:3], stone) < EPS, "foundation color")
            ys = [v[1] for v in tris[i]]
            require(all(abs(y) < EPS or abs(y + 0.35) < EPS for y in ys), "stone Y")
            signed = cross(sub(b, a), sub(c, a))[1] / 2
            if min(ys) == 0:
                top_area += signed
                top.update((p[0], p[2]) for p in tris[i])
            if max(ys) < 0:
                bottom_area -= signed
        require(all(n == 1 and edges[b, a] == 1 for (a, b), n in edges.items()), "open or inverted footing")
        require(
            len(top) == len(f["skirt"]) and all(min(math.dist(p, q) for q in top) < EPS for p in f["skirt"]),
            "cap outline",
        )
        require(max(abs(q - area(f["skirt"])) for q in [top_area, bottom_area]) < EPS, "cap area")
        require(
            all(separated(f["skirt"], other["skirt"]) for other in m.foundations[:k]), "footings intersect"
        )
        support.update((round(x, 5), round(z, 5)) for x, z in f["wall"])
        overhang = max(math.dist(p, q) for p, q in zip(f["wall"], f["skirt"]))
        require(overhang <= 0.25, "footing overhang")
        details.append(
            dict(
                triangle_start=start,
                triangle_count=f["triangle_count"],
                closed=True,
                top_y=0,
                bottom_y=-0.35,
                max_corner_overhang=round(overhang, 7),
                top_area=round(top_area, 5),
            )
        )
    if details:
        for a, b in [(support, contacts), (contacts, support)]:
            require(all(min(math.dist(p, q) for q in b) < 2 * EPS for p in a), "ground contact contour")
    return details


def check(root, entry, readback):
    name = entry["id"]
    m = build(name)
    doc, data = read_glb(root / entry["file"])
    require(doc["asset"]["version"] == "2.0", "format")
    require(all(len(doc[k]) == 1 for k in ("nodes", "meshes", "materials", "buffers")), "object count")
    require(doc["nodes"][0] == {"mesh": 0, "name": name}, "identity node")
    require(
        not any(
            doc.get(k) for k in ("images", "textures", "animations", "skins", "extensionsUsed", "samplers")
        ),
        "unexpected resource",
    )
    require('"uri":' not in json.dumps(doc), "URI")
    mat = doc["materials"][0]
    pbr = mat["pbrMetallicRoughness"]
    require(
        pbr == dict(baseColorFactor=[1, 1, 1, 1], metallicFactor=0, roughnessFactor=0.94)
        and mat["emissiveFactor"] == [0, 0, 0]
        and mat["alphaMode"] == "OPAQUE",
        "material",
    )
    (prim,) = doc["meshes"][0]["primitives"]
    require(prim["material"] == 0 and prim["mode"] == 4, "primitive")
    attr = prim["attributes"]
    require(set(attr) == {"POSITION", "NORMAL", "COLOR_0"}, "attributes")
    require(doc["accessors"][attr["COLOR_0"]]["componentType"] == 5126, "float color")
    pos, nor, col = [accessor(doc, data, attr[k]) for k in ("POSITION", "NORMAL", "COLOR_0")]
    ix = accessor(doc, data, prim["indices"])
    lo, hi = LIMITS[entry["group"]]
    require(lo <= m.tris <= hi and m.tris == entry["triangles"] and len(ix) == 3 * m.tris, "budget")
    require(len(pos) == len(nor) == len(col) and set(ix) == set(range(len(pos))), "indices")
    mn = [min(axis) for axis in zip(*pos)]
    mx = [max(axis) for axis in zip(*pos)]
    center = [(mn[k] + mx[k]) / 2 for k in (0, 2)]
    unit = entry["group"] == "unit"
    require(unit == bool(not m.foundations) and abs(mn[1] - (0 if unit else -0.35)) < EPS, "base level")
    require(max(map(abs, center)) < EPS, "center")
    tris = []
    colors = []
    min_area = math.inf
    for i in range(m.tris):
        ids = ix[i * 3 : i * 3 + 3]
        a, b, c = t = [pos[j] for j in ids]
        normal = cross(sub(b, a), sub(c, a))
        length = norm(normal)
        require(length > 1e-9, "degenerate triangle")
        min_area = min(min_area, length / 2)
        expected = tuple(map(srgb_to_linear, m.colors[i])) + (1.0,)
        for k, j in enumerate(ids):
            require(math.dist(pos[j], m.vertices[m.faces[i][k]]) < EPS, "Y-up / +Z source mismatch")
            require(abs(norm(nor[j]) - 1) < EPS and dot(nor[j], normal) / length > 1 - EPS, "flat normal")
            require(math.dist(col[j], expected) < EPS and col[j][3] == 1, "linear COLOR_0")
        tris.append(t)
        colors.append(col[ids[0]])
    foundations = footings(m, tris, colors)
    require(readback["blender_import"] == "PASS" and readback["triangles"] == m.tris, "readback")
    return dict(
        id=name,
        status="PASS",
        triangles=m.tris,
        range=[lo, hi],
        vertices=len(pos),
        meshes=1,
        primitives=1,
        materials=1,
        roughness=pbr["roughnessFactor"],
        emission=mat["emissiveFactor"],
        textures=0,
        uris=0,
        degenerate_faces=0,
        min_triangle_area=round(min_area, 9),
        center_xz=center,
        min_y=round(mn[1], 6),
        color_0="float32 linear RGBA",
        flat_normals=True,
        source_position_match=True,
        footings=foundations,
        blender_readback=readback,
    )


def main(root):
    manifest = json.loads((root / "manifest.json").read_text(encoding="utf8"))
    work = root.parent / (root.name + "-renders")
    imports = {e["id"]: e for e in json.loads((work / "readback.json").read_text())}
    require([e["id"] for e in manifest["assets"]] == [c[0] for c in CATALOG], "catalog")
    results = []
    for entry in manifest["assets"]:
        print(entry["id"], flush=True)
        results.append(check(root, entry, imports[entry["id"]]))
    feet = [f for r in results for f in r["footings"]]
    out = dict(
        package=manifest["package"],
        status="PASS",
        assets_checked=len(results),
        triangles=sum(e["triangles"] for e in results),
        closed_footings=len(feet),
        max_corner_overhang=max(f["max_corner_overhang"] for f in feet),
        coordinates="RH +Y up, +Z front. Decoded positions compared with authored coordinates.",
        foundation_check="GLB cap areas, paired directed edges, distinct contours and Y=0 contact vertices",
        assets=results,
    )
    (root / "validation_report.json").write_text(json.dumps(out, indent=2) + "\n", encoding="utf8")
    print({k: v for k, v in out.items() if k != "assets"})


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent)

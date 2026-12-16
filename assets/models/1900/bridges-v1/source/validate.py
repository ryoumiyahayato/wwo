"""Validate each final GLB, matching face order to the procedural footprints."""

import json, math, sys
from pathlib import Path
from geometry import cross, sub, norm, dot
from models import CATALOG, LIMITS, build
from glb_io import read_glb, accessor, srgb_to_linear

EPS = 1e-5


def require(condition, what):
    if not condition:
        raise ValueError(what)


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
    require(mn[1] == -.5 and mn[2] == -6 and mx[2] == 6, "pier base / span")
    for z in m.foundations:
        require(sum(y == -.5 and abs(p-z) < .55 for x,y,p in pos) >= 4, "pier bottom")
    require(max(map(abs, center)) < EPS, "center")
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
        pier_z=m.foundations,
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
    out = dict(
        package=manifest["package"],
        status="PASS",
        assets_checked=len(results),
        triangles=sum(e["triangles"] for e in results),
        coordinates="RH +Y up, +Z front. Decoded positions compared with authored coordinates.",
        assets=results,
    )
    (root / "validation_report.json").write_text(json.dumps(out, indent=2) + "\n", encoding="utf8")
    print({k: v for k, v in out.items() if k != "assets"})


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent)

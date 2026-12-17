"""Minimal standards-based GLB 2.0 writer and independent accessor readback.

No Blender-exporter version-specific flags, textures, compression or extensions.
One primitive with POSITION/NORMAL/COLOR_0 and indexed triangles per GLB.
"""

import json, math, struct
from pathlib import Path


def srgb_to_linear(v):
    return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4


def linear_to_srgb(v):
    return v * 12.92 if v <= 0.0031308 else 1.055 * max(0, v) ** (1 / 2.4) - 0.055


def write_glb(path, positions, normals, colors, indices, name, extras=None):
    buf = bytearray()
    views = []
    accessors = []

    def append(values, fmt, component, type_, target, minimum=None, maximum=None):
        while len(buf) % 4:
            buf.extend(b"\0")
        start = len(buf)
        for row in values:
            row = (row,) if type_ == "SCALAR" else row
            buf.extend(struct.pack("<" + fmt, *row))
        view = {"buffer": 0, "byteOffset": start, "byteLength": len(buf) - start, "target": target}
        views.append(view)
        a = {
            "bufferView": len(views) - 1,
            "byteOffset": 0,
            "componentType": component,
            "count": len(values),
            "type": type_,
        }
        if minimum is not None:
            a["min"] = minimum
        if maximum is not None:
            a["max"] = maximum
        accessors.append(a)
        return len(accessors) - 1

    p = append(
        positions,
        "3f",
        5126,
        "VEC3",
        34962,
        [min(v[k] for v in positions) for k in range(3)],
        [max(v[k] for v in positions) for k in range(3)],
    )
    n = append(normals, "3f", 5126, "VEC3", 34962)
    c = append(colors, "4f", 5126, "VEC4", 34962)
    ix = append(indices, "H", 5123, "SCALAR", 34963, [min(indices)], [max(indices)])
    while len(buf) % 4:
        buf.extend(b"\0")
    doc = {
        "asset": {"version": "2.0", "generator": "WWO Python + Blender 4.3.2 procedural world kit v1"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": name}],
        "meshes": [
            {
                "name": name,
                "primitives": [
                    {
                        "attributes": {"POSITION": p, "NORMAL": n, "COLOR_0": c},
                        "indices": ix,
                        "material": 0,
                        "mode": 4,
                    }
                ],
            }
        ],
        "materials": [
            {
                "name": "WWO_1900_Muted_VertexColor",
                "pbrMetallicRoughness": {
                    "baseColorFactor": [1, 1, 1, 1],
                    "metallicFactor": 0,
                    "roughnessFactor": 0.94,
                },
                "emissiveFactor": [0, 0, 0],
                "alphaMode": "OPAQUE",
                "doubleSided": False,
            }
        ],
        "buffers": [{"byteLength": len(buf)}],
        "bufferViews": views,
        "accessors": accessors,
        "extras": extras or {},
    }
    js = json.dumps(doc, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    while len(js) % 4:
        js += b" "
    total = 12 + 8 + len(js) + 8 + len(buf)
    payload = (
        struct.pack("<III", 0x46546C67, 2, total)
        + struct.pack("<II", len(js), 0x4E4F534A)
        + js
        + struct.pack("<II", len(buf), 0x004E4942)
        + buf
    )
    # Preserve exact-byte-identical assets and their cached render timestamps.
    target = Path(path)
    if not target.exists() or target.read_bytes() != payload:
        target.write_bytes(payload)


def read_glb(path):
    raw = Path(path).read_bytes()
    magic, version, length = struct.unpack_from("<III", raw)
    if magic != 0x46546C67 or version != 2 or length != len(raw):
        raise ValueError("invalid GLB header")
    at = 12
    doc = None
    bin_ = None
    while at < len(raw):
        size, kind = struct.unpack_from("<II", raw, at)
        at += 8
        if size % 4:
            raise ValueError("misaligned GLB chunk")
        chunk = raw[at : at + size]
        at += size
        if kind == 0x4E4F534A:
            doc = json.loads(chunk)
        elif kind == 0x004E4942:
            bin_ = chunk
    if at != len(raw) or doc is None or bin_ is None:
        raise ValueError("invalid chunks")
    return doc, bin_


def accessor(doc, buf, i):
    a = doc["accessors"][i]
    v = doc["bufferViews"][a["bufferView"]]
    fmt, size = {5126: ("f", 4), 5125: ("I", 4), 5123: ("H", 2), 5121: ("B", 1)}[a["componentType"]]
    num = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[a["type"]]
    offset = v.get("byteOffset", 0) + a.get("byteOffset", 0)
    stride = v.get("byteStride", size * num)
    if offset + (a["count"] - 1) * stride + size * num > v.get("byteOffset", 0) + v["byteLength"]:
        raise ValueError("accessor out of view bounds")
    rows = [struct.unpack_from("<" + fmt * num, buf, offset + k * stride) for k in range(a["count"])]
    return [r[0] for r in rows] if num == 1 else rows

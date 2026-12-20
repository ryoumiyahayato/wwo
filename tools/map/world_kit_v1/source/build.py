"""blender -b --factory-startup --python-exit-code 1 -P source/build.py"""

import bpy, json, sys, argparse
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from glb_io import srgb_to_linear, write_glb
from models import build, CATALOG, LIMITS
from render import render


def export(m, path):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    data = bpy.data.meshes.new(m.name)
    data.from_pydata([(x, -z, y) for x, y, z in m.vertices], [], m.faces)
    data.update()
    obj = bpy.data.objects.new(m.name, data)
    bpy.context.collection.objects.link(obj)
    layer = data.color_attributes.new(name="COLOR_0", type="FLOAT_COLOR", domain="CORNER")
    data.color_attributes.active_color = layer
    for face, color in zip(data.polygons, m.colors):
        face.use_smooth = False
        rgba = tuple(map(srgb_to_linear, color)) + (1.0,)
        for i in face.loop_indices:
            layer.data[i].color = rgba
    data.update()
    # Write the Blender mesh in glTF order without quantizing CORNER colors.
    pos, nor, col, idx = [], [], [], []
    lut = {}
    for face in data.polygons:
        nx, ny, nz = face.normal
        for i in face.loop_indices:
            x, y, z = data.vertices[data.loops[i].vertex_index].co
            key = ((x, z, -y), (nx, nz, -ny), tuple(layer.data[i].color))
            if key not in lut:
                lut[key] = len(pos)
                pos.append(key[0])
                nor.append(key[1])
                col.append(key[2])
            idx.append(lut[key])
    write_glb(path, pos, nor, col, idx, m.name, {"up": "+Y", "front": "+Z", "rigid": True})


def main():
    if bpy.app.version != (4, 3, 2) or not bpy.app.background:
        raise RuntimeError("Run Blender 4.3.2 in background mode")
    p = argparse.ArgumentParser()
    p.add_argument("--root", type=Path, default=HERE.parent)
    p.add_argument("--size", type=int, default=1440)
    p.add_argument("--samples", type=int, default=24)
    p.add_argument("--only", nargs="*")
    args = p.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])
    root = args.root.resolve()
    (root / "glb").mkdir(exist_ok=True, parents=True)
    work = root.parent / (root.name + "-renders")
    entries = []
    for i, (name, zh, en) in enumerate(CATALOG, 1):
        if args.only and name not in args.only:
            continue
        model = build(name)
        group = name.split("_")[0]
        file = "glb/" + name + ".glb"
        export(model, root / file)
        entries.append(
            dict(
                id=name,
                number=i,
                label_zh=zh,
                label_en=en,
                group=group,
                file=file,
                triangles=model.tris,
                triangle_range=LIMITS[group],
                foundation_count=len(model.foundations),
                bbox=model.summary()["bbox"],
                datum="foundation top"
                if group != "unit"
                else ("rail" if name == "unit_steam_train" else "waterline"),
            )
        )
    readbacks = render(root, work, entries, args.size, args.samples)
    if args.only:
        return

    def save(path, obj):
        path.write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf8")

    save(work / "readback.json", readbacks)
    save(
        root / "manifest.json",
        dict(
            package="wwo-1900-world-kit-v1",
            version="1.0.0",
            era=1900,
            tool="Python / Blender 4.3.2 headless",
            asset_count=len(entries),
            total_triangles=sum(e["triangles"] for e in entries),
            coordinates=dict(
                handedness="right",
                up="+Y",
                front="+Z",
                origin="XZ AABB center",
                units="stylized game units",
                ground_y=0,
                foundation_bottom_y=-0.35,
                max_overhang=0.25,
            ),
            rendering=dict(
                roughness=0.94,
                metallic=0,
                emission=0,
                textures=0,
                shading="flat",
                color="COLOR_0 linear RGB, opaque float32 RGBA",
                meshes=1,
                primitives=1,
                materials=1,
            ),
            preview="preview_world_kit.png",
            projection=dict(
                azimuth=45, elevation=45, camera="orthographic", engine="Cycles", framing="per asset"
            ),
            validation="validation_report.json",
            source="source/",
            assets=entries,
        ),
    )


if __name__ == "__main__":
    main()

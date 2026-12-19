"""Import final GLBs with Blender 4.3.2 and render 45-degree Cycles views."""

import bpy, json, math
from mathutils import Vector


def material(name, color):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    b = m.node_tree.nodes.get("Principled BSDF")
    b.inputs["Base Color"].default_value = (*color, 1)
    b.inputs["Roughness"].default_value = 0.96
    return m


def aim(obj, p):
    obj.rotation_euler = (Vector(p) - obj.location).to_track_quat("-Z", "Y").to_euler()


def area(name, loc, energy, size, col, target):
    ld = bpy.data.lights.new(name, "AREA")
    ld.energy = energy
    ld.shape = "DISK"
    ld.size = size
    ld.color = col
    obj = bpy.data.objects.new(name, ld)
    bpy.context.collection.objects.link(obj)
    obj.location = loc
    aim(obj, target)


def render(root, out, entries, size=1200, samples=24):
    out.mkdir(exist_ok=True, parents=True)
    readbacks = []
    for entry in entries:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=str(root / entry["file"]))
        objects = [o for o in bpy.context.scene.objects if o.type == "MESH"]
        if len(objects) != 1:
            raise RuntimeError(f"{entry['id']}: expected one imported mesh object")
        obj = objects[0]
        mesh = obj.data
        mesh.calc_loop_triangles()
        if len(mesh.loop_triangles) != entry["triangles"]:
            raise RuntimeError("Triangle count changed on import")
        if len(mesh.materials) != 1:
            raise RuntimeError("Material count mismatch")
        has_color = bool(mesh.color_attributes)
        if not has_color:
            raise RuntimeError("Missing imported vertex colors")
        # The standard importer marks custom-normal meshes smooth. Evaluate its
        # actual corner normals instead of treating that UI flag as shading.
        normal_errors = sum(
            1
            for p in mesh.polygons
            for li in p.loop_indices
            if mesh.corner_normals[li].vector.dot(p.normal) < 0.9999
        )
        if normal_errors:
            raise RuntimeError("Imported corner normals are not face-flat")
        pts = [obj.matrix_world @ v.co for v in mesh.vertices]
        low = Vector([min(v[k] for v in pts) for k in range(3)])
        high = Vector([max(v[k] for v in pts) for k in range(3)])
        center = (low + high) / 2
        readbacks.append(
            {
                "id": entry["id"],
                "blender_import": "PASS",
                "mesh_objects": len(objects),
                "materials": len(mesh.materials),
                "triangles": len(mesh.loop_triangles),
                "vertex_color_present": has_color,
                "flat_shading": True,
                "flat_corner_normal_errors": normal_errors,
            }
        )
        target_path = out / (entry["id"] + ".png")
        # Floor is a neutral dark preview surface, not part of the asset.
        bpy.ops.mesh.primitive_plane_add(size=240, location=(0, 0, low.z - 0.002))
        floor = bpy.context.object
        floor.name = "PREVIEW_ONLY_DARK_FLOOR"
        floor.data.materials.append(material("Preview charcoal", (0.021, 0.026, 0.028)))
        world = bpy.data.worlds.new("Preview environment")
        world.use_nodes = True
        world.node_tree.nodes.get("Background").inputs[0].default_value = (0.22, 0.25, 0.28, 1)
        world.node_tree.nodes.get("Background").inputs[1].default_value = 0.50
        scene = bpy.context.scene
        scene.world = world
        area("Large soft key", (-10, -12, 20), 2400, 10, (1, 0.91, 0.80), center)
        area("Cool front fill", (12, -5, 12), 1100, 9, (0.78, 0.86, 1), center)
        area("Roof edge light", (2, 12, 18), 1900, 8, (1, 0.97, 0.90), center)
        camera_data = bpy.data.cameras.new("45_degree_camera")
        camera = bpy.data.objects.new("45_degree_camera", camera_data)
        scene.collection.objects.link(camera)
        # Blender coordinates: +Z asset-forward maps to -Y; elevation and azimuth 45 degrees.
        camera.location = center + Vector((24, -24, 24 * math.sqrt(2)))
        aim(camera, center)
        camera_data.type = "ORTHO"
        camera_data.lens = 50
        scene.camera = camera
        scene.render.resolution_x = size
        scene.render.resolution_y = round(size * 0.75)
        scene.render.resolution_percentage = 100
        q = camera.rotation_euler.to_quaternion().inverted()
        proj = [q @ (v - center) for v in pts]
        width = max(v.x for v in proj) - min(v.x for v in proj)
        height = max(v.y for v in proj) - min(v.y for v in proj)
        aspect = scene.render.resolution_x / scene.render.resolution_y
        camera_data.ortho_scale = max(width * 1.142, height * 1.142 * aspect)
        # Orthographic scale is horizontal in Blender when the output is landscape.
        meanY = (max(v.y for v in proj) + min(v.y for v in proj)) / 2
        meanX = (max(v.x for v in proj) + min(v.x for v in proj)) / 2
        shift = camera.rotation_euler.to_quaternion() @ Vector((meanX, meanY, 0))
        camera.location += shift
        scene.render.engine = "CYCLES"
        scene.cycles.device = "CPU"
        scene.cycles.samples = samples
        scene.cycles.use_adaptive_sampling = True
        scene.cycles.adaptive_threshold = 0.05
        scene.cycles.adaptive_min_samples = 8
        scene.cycles.use_denoising = True
        scene.cycles.max_bounces = 2
        scene.cycles.diffuse_bounces = 2
        scene.cycles.glossy_bounces = 1
        scene.render.threads_mode = "FIXED"
        scene.render.threads = 8
        scene.view_settings.view_transform = "AgX"
        scene.view_settings.look = "AgX - Medium High Contrast"
        scene.view_settings.exposure = 0.65
        scene.view_settings.gamma = 1
        scene.render.image_settings.file_format = "PNG"
        scene.render.image_settings.color_mode = "RGB"
        scene.render.image_settings.color_depth = "8"
        scene.render.film_transparent = False
        scene.render.filepath = str(target_path)
        bpy.ops.render.render(write_still=True)
        print("Rendered", entry["id"], flush=True)
    return readbacks

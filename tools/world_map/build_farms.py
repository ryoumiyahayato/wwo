"""Blender 4.3 --background --factory-startup --python build_farms.py -- <output directory>"""
import bpy
import json
import math
import struct
import sys
from pathlib import Path
from mathutils import Vector

ROOT = Path(__file__).resolve().parents[2] / "assets/models/1900/farms-v1"
OUT = Path(sys.argv[sys.argv.index("--") + 1])
ROOT.mkdir(parents=True, exist_ok=True)
OUT.mkdir(parents=True, exist_ok=True)
REGIONS = ["hedgerow", "paddy", "prairie", "terrace"]
SEASONS = ["spring", "summer", "harvest", "fallow"]
CROPS = [
    ["754932", "92ae52", "8e5e41", "a9bc62", "68482f"],
    ["456736", "70913b", "365d34", "628837", "879c48"],
    ["c28432", "e5af49", "d79839", "efc266", "b98436"],
    ["9d8057", "b29b71", "927856", "c1aa80", "ae9264"],
]


def linear(hex_color):
    return tuple((v/255.)**2.2 for v in bytes.fromhex(hex_color)) + (1.,)


class Plot:
    # Blender east, north, up. All four poses have matching triangle corners.
    def __init__(self):
        self.xyz, self.faces, self.paint = [], [], []

    def polygon(self, points, pigment):
        i = len(self.xyz)
        self.xyz.extend(points)
        for j in range(1, len(points)-1):
            self.faces.append((i, i+j, i+j+1))
            self.paint.append(linear(pigment))

    def bed(self, x0, y0, x1, y1, z0, z1, top, edge, inset=0, skew=0, bottom=False):
        def ring(z, d):
            return [(x0+d,y0+d,z),(x1-d,y0+d,z),
                    (x1-d+skew,y1-d,z),(x0+d+skew,y1-d,z)]
        a, b = ring(z0, 0), ring(z1, inset)
        self.polygon(b, top)
        if bottom:
            self.polygon(a[::-1], edge)
        for j in range(4):
            self.polygon([a[j-1],a[j],b[j],b[j-1]], edge)

    def crown(self, x, y, z, r, h, color):
        rim = [(x+r,y,z+h*.39),(x,y+r,z+h*.39),(x-r,y,z+h*.39),(x,y-r,z+h*.39)]
        for i in range(4):
            self.polygon([rim[i-1],rim[i],(x,y,z+h)], color)
            self.polygon([rim[i],rim[i-1],(x,y,z)], "534530")

    def barn(self, x, y, z, w, d, wall, roof):
        self.bed(x-w,y-d,x+w,y+d,z,z+16,wall,wall)
        a,b,c,e = [(x+u*w,y+v*d,z+16) for u,v in [(-1,-1),(1,-1),(1,1),(-1,1)]]
        l,r = (x-w,y,z+32),(x+w,y,z+32)
        for side in [[a,b,r,l],[l,r,c,e],[a,l,e],[b,c,r]]:
            self.polygon(side, roof if len(side)==4 else wall)

    def build(self, region, s):
        soil = ["62412f","76603a","956a35","796044"][s]
        green = ["88a952","365527","9b742d","69533a"][s]
        water = ["567e7b","456c62","688375","807460"][s]
        base = water if region==1 else soil
        self.bed(-200,-200,200,200,-3,0,base,"60472e",bottom=True)
        h = [2.8,10,12,1.4][s]
        rows = [5,8,4,6][region]
        for j in range(rows):
            y = -192+j*384/rows
            hi = y+384/rows-[5,9,4,6][region]
            grade = j*4 if region==3 else 0
            top = grade+h*(1+.14*(j%3))
            color = CROPS[s][(j*3+region)%5]
            if region==1 and s==0:
                color = ["73965b","5f7852","91a963"][j%3]
            end = 114 if j==rows-1 else (172 if region==1 else 188)
            self.bed(-186,y,end,hi,0,top,color,soil,1.8,(-1)**j*5)
            if region in (0,2) or (region==1 and j%2==0):
                # Furrows become raised crop rows and then short stubble.
                cy = (hi+y)*.5
                for k in (-1,1):
                    strip = ["82984a","567c36","f1c968","d0b784"][s]
                    mid = cy+k*(hi-y)*.21
                    width = [3,6,5,2][s]
                    self.polygon([(-175,mid-width,top+.25),(end-10,mid-width,top+.25),
                                  (end-10,mid+width,top+.25),(-175,mid+width,top+.25)],strip)
        if region==0:
            self.bed(-80,-192,-65,192,0,19,green,"59492d",4,16)
            self.bed(-196,28,192,44,0,15,green,"59492d",4)
            for x in [-152,-113,25,82]:
                self.crown(x,36,9,16,[31,39,34,23][s],green)
        elif region==1:
            for x in (178,):
                self.bed(x,-200,x+10,200,0,7,"a49760","5c4a30",1)
            self.bed(-198,-103,185,-91,0,4,"8aa697",soil,1)
        elif region==2:
            self.bed(-198,-198,-181,198,0,20,green,soil,4)
            for y in range(-160,180,80):
                self.crown(-181,y,12,18,36,green)
            self.bed(110,104,153,145,0,36,"c5b894","927456",6)
        else:
            for x in [-145,-58,29,116]:
                for j in [1,4]:
                    self.crown(x,-166+64*j,h+4*j-1,21,39,["78934c","4a6335","917036","605636"][s])
        self.barn(155,167,0,30,18,"d6bd8d","803c2e" if region!=1 else "424c4b")
        if region!=3:
            self.bed(87,60,117,95,0,[8,15,32,5][s],
                     ["a4ad52","577b31","f9cd68","aa8d56"][s],soil,7)

    def mesh(self, name):
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(self.xyz, [], self.faces)
        mesh.update()
        color = mesh.color_attributes.new(name="COLOR_0",type="FLOAT_COLOR",domain="CORNER")
        for face, rgba in zip(mesh.polygons,self.paint):
            face.use_smooth = False
            for i in face.loop_indices:
                color.data[i].color = rgba
        return mesh


def write_glb(mesh, path):
    # Expand face corners before export. Normal or colour changes must never
    # reorder the streams when Blender merges equal vertices in just one pose.
    def yup(p):
        return (p.x,p.z,-p.y)
    pos, normals, colors = [], [], []
    for tri in mesh.loop_triangles:
        for i in tri.loops:
            pos.append(yup(mesh.vertices[mesh.loops[i].vertex_index].co))
            normals.append(yup(tri.normal))
            colors.append(tuple(round(c*255) for c in mesh.color_attributes[0].data[i].color))
    views, accessors, blob = [], [], bytearray()
    for j,(values,fmt,typ,kind) in enumerate([(pos,"3f",5126,"VEC3"),(normals,"3f",5126,"VEC3"),
                                            (colors,"4B",5121,"VEC4"),([(i,) for i in range(len(pos))],"H",5123,"SCALAR")]):
        start = len(blob)
        for row in values:
            blob.extend(struct.pack("<"+fmt,*row))
        views.append(dict(buffer=0,byteOffset=start,byteLength=len(blob)-start,target=34963 if j==3 else 34962))
        accessors.append(dict(bufferView=j,componentType=typ,count=len(values),type=kind))
    accessors[0].update(min=list(map(min,zip(*pos))),max=list(map(max,zip(*pos))))
    accessors[2]["normalized"] = True
    prim = dict(attributes=dict(POSITION=0,NORMAL=1,COLOR_0=2),indices=3,material=0,mode=4)
    doc = dict(asset=dict(version="2.0",generator="Blender "+bpy.app.version_string+" / WWO"),
               buffers=[dict(byteLength=len(blob))],bufferViews=views,accessors=accessors,
               materials=[dict(name="Pigment",pbrMetallicRoughness=dict(metallicFactor=0,roughnessFactor=1))],
               scene=0,scenes=[dict(nodes=[0])],nodes=[dict(mesh=0,name=mesh.name)],meshes=[dict(primitives=[prim])])
    header = json.dumps(doc,separators=(",",":")).encode()
    header += b" "*(-len(header)%4)
    blob += bytes(-len(blob)%4)
    path.write_bytes(struct.pack("<4sIII4s",b"glTF",2,28+len(header)+len(blob),len(header),b"JSON")+
                     header+struct.pack("<I4s",len(blob),b"BIN\0")+blob)


def readback(path):
    raw = path.read_bytes()
    doc = json.loads(raw[20:20+struct.unpack_from("<I",raw,12)[0]])
    assert len(doc["meshes"])==len(doc["meshes"][0]["primitives"])==len(doc["materials"])==1
    assert not doc.get("images") and not doc.get("textures")
    assert set(doc["meshes"][0]["primitives"][0]["attributes"])=={"POSITION","NORMAL","COLOR_0"}
    bpy.ops.import_scene.gltf(filepath=str(path),merge_vertices=False)
    obj = bpy.context.active_object
    mesh = obj.data
    n = len(mesh.loop_triangles)
    bad = sum(t.area<1e-6 for t in mesh.loop_triangles)
    assert 100<=n<=160 and not bad and len(mesh.materials)==1 and mesh.color_attributes
    lo,hi = [doc["accessors"][0][k] for k in ("min","max")]
    assert lo==[-200,-3,-200] and hi[0]==hi[2]==200
    return obj,dict(id=path.stem,file=path.name,triangles=n,degenerate=bad,vertices=len(mesh.vertices),
                    file_size_bytes=len(raw),skirt_bottom_y_m=-3,
                    bounds_m=dict(min=lo,max=hi,size=[b-a for a,b in zip(lo,hi)]))


def sheet():
    sc = bpy.context.scene
    sc.render.engine = "CYCLES"
    sc.cycles.samples = 6
    sc.cycles.use_denoising = True
    sc.cycles.max_bounces = 2
    sc.view_settings.view_transform = "Standard"
    sc.render.resolution_x,sc.render.resolution_y = 2048,1728
    sc.render.resolution_percentage = 100
    sc.world.use_nodes = True
    sc.world.node_tree.nodes["Background"].inputs[0].default_value = (.66,.73,.83,1)
    sc.world.node_tree.nodes["Background"].inputs[1].default_value = .78
    bpy.ops.object.light_add(type="SUN",rotation=(.55,-.62,-.22))
    bpy.context.object.data.energy = 2.15
    bpy.context.object.data.angle = .15
    bpy.ops.object.camera_add(location=(0,-4000,4000),rotation=(math.pi/4,0,0))
    cam = bpy.context.object
    sc.camera = cam
    cam.data.type = "ORTHO"
    cam.data.ortho_scale = 3040
    cam.data.clip_end = 10000
    def text(x,y,caption,size,ink):
        bpy.ops.object.text_add(location=(x,y/.70710678,1),rotation=(math.pi/4,0,0))
        obj = bpy.context.object
        obj.data.body = caption
        obj.data.size = size
        obj.data.align_x = "CENTER"
        mat = bpy.data.materials.new(caption)
        mat.use_nodes = True
        emission = mat.node_tree.nodes.new("ShaderNodeEmission")
        emission.inputs[0].default_value = linear(ink)
        mat.node_tree.links.new(emission.outputs[0],mat.node_tree.nodes["Material Output"].inputs[0])
        obj.data.materials.append(mat)
    bpy.ops.mesh.primitive_plane_add(size=9000, location=(0,0,-3.1))
    paper = bpy.data.materials.new("slate")
    paper.diffuse_color = (.016,.026,.034,1)
    bpy.context.object.data.materials.append(paper)
    text(0,1120,"WWO     /     AGRICULTURAL LAND     .     1900",78,"f0dfb1")
    text(0,1026,"400 m   x   400 m       /       45 DEG ORTHOGRAPHIC       /       GLB READBACK",36,"b5cfc4")
    for j,name in enumerate(["SPRING","SUMMER","HARVEST","FALLOW"]):
        text(-884+660*j,892,"0"+str(j)+"    "+name,51,"ead298")
    rows = []
    for i,region in enumerate(REGIONS):
        for j,season in enumerate(SEASONS):
            plot=Plot()
            plot.build(i,j)
            name=region+"_"+season
            path=ROOT/(name+".glb")
            write_glb(plot.mesh(name),path)
            obj,row=readback(path)
            rows.append(row)
            x,y=-884+660*j,611-534*i
            obj.location=(x,y/.70710678,0)
            obj.rotation_mode="XYZ"
            obj.rotation_euler.z=math.pi/4
            text(x,y-253,region.upper()+"     /     "+str(row["triangles"])+" TRI",32,"d0dfd7")
    (ROOT/"manifest.json").write_text(json.dumps(dict(assets=rows),indent=2)+"\n")
    summary = ["# WWO 1900 农田 GLB 回读","", "Blender "+bpy.app.version_string+"。右手系，+Y 向上，单位为米。平面法线，COLOR_0，外部贴图 0。裙边底高 -3 m。","",
               "|GLB|尺寸 m|三角形|退化面|Mesh / Primitive / Material|","|---|---|---:|---:|---|"]
    for row in rows:
        summary.append("|{}|{}|{}|{}|1 / 1 / 1|".format(row["file"]," × ".join(f"{d:.1f}" for d in row["bounds_m"]["size"]),row["triangles"],row["degenerate"]))
    (OUT/"geometry.md").write_text("\n".join(summary)+"\n",encoding="utf8")
    sc.render.filepath=str(OUT/"farms-45.png")
    bpy.ops.render.render(write_still=True)


bpy.ops.object.select_all(action="SELECT")
bpy.ops.object.delete()
sheet()


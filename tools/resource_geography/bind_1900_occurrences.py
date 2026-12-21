"""Join historical point records to the formal atlas painter order. Requires GDAL."""
import argparse
from collections import Counter, defaultdict
import gzip
import json
from pathlib import Path
from osgeo import ogr

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("district_shapes", type=Path)
    ap.add_argument("output", type=Path)
    args = ap.parse_args()
    registered = {r[0] for r in json.loads(Path("data/world_map/historical/district_resources_1900.json").read_text())["districts"]}
    supported = {"coal","oil","gold","silver","iron_ore","copper_ore","tin_ore","lead_ore","zinc_ore","sulfur","nitrate","industrial_salt","limestone","phosphate_ore"}
    opening = {}
    for name in ("sites-1900", "mrds-1900"):
        for r in json.loads(Path(f"data/resource-geography/{name}.json").read_text()):
            if r["resource_type"] in supported and r["geometry"]["shape"] == "point" and r["valid_from"] <= 1900 < r["valid_to"]:
                assert r["resource_id"] not in opening
                opening[r["resource_id"]] = r
    # Bucket the sparse point set rather than doing a Cartesian join.
    buckets = defaultdict(list)
    for key,r in opening.items():
        x,y = r["geometry"]["coordinates"]
        p = ogr.Geometry(ogr.wkbPoint); p.AddPoint_2D(x,y)
        buckets[int((x+180)//5), int((y+90)//5)].append((key,p,x,y))
    owners = {}
    with gzip.open(args.district_shapes,"rt") as stream:
        for shape in json.load(stream):
            geom = ogr.CreateGeometryFromJson(json.dumps(shape["geometry"]))
            w,e,s,n = geom.GetEnvelope()
            for i in range(int((w+180)//5),int((e+180)//5)+1):
                for j in range(int((s+90)//5),int((n+90)//5)+1):
                    for key,p,x,y in buckets.get((i,j),()):
                        if w<=x<=e and s<=y<=n and geom.Intersects(p):
                            owners[key] = shape["admin_id"]
    counts = Counter((admin,opening[k]["resource_type"],opening[k]["development_status"])
                     for k,admin in owners.items() if admin in registered)
    rows = [[*key,n] for key,n in sorted(counts.items())]
    args.output.write_text("[\n" + ",\n".join(json.dumps(r,separators=(",",":")) for r in rows) + "\n]\n")
    print("input records",len(opening),"located",sum(counts.values()),"districts",len({r[0] for r in rows}),"rows",len(rows))
    print("by type", sorted(Counter({k:sum(r[3] for r in rows if r[1]==k) for k in supported}).items()))
if __name__ == "__main__": main()

"""Offline bridge hypotheses for the 366bd655 corridors. No game or network I/O."""
import argparse
from collections import Counter, defaultdict
import gzip
import json
from math import cos, floor, radians
from pathlib import Path

import numpy as np
from pyproj import Geod
import shapefile
from shapely import STRtree
from shapely.geometry import LineString, shape

from build_road_corridors import Water, OUT, QUANT, SCALE, cuts, mix, write_rows

GEOD = Geod(ellps="WGS84")
MODELS = ("bridge_timber_truss", "bridge_stone_arch", "bridge_iron_truss", "bridge_viaduct_rail")
HERE = Path(__file__).resolve().parent
SPECIAL = {"london_tower_bridge", "nyc_brooklyn_bridge", "shanghai_hongkou_docks"}


def sections(water, a, b):
    """P77 Water.intervals with QWG water classes retained through parity.

    Include omitted horizontal shoreline edges by splitting at vertex latitudes.
    Class 4 here distinguishes the measured river layers inside QWG class 3.
    """
    ts = cuts(a, b, SCALE*8)
    for lo, hi in zip(ts, ts[1:]):
        lon, lat = mix(a, b, (lo+hi)/2)
        x, y = (180+lon)*SCALE, (90-lat)*SCALE
        kind, words = water.lookup(x, y)
        if kind:
            yield lo, hi, kind
            continue
        px = ((180+a[0])*SCALE-floor(x))*QUANT
        py = (1+floor(y)-(90-a[1])*SCALE)*QUANT
        dx, dy = ((q-p)*SCALE*QUANT for p, q in zip(a, b))
        if not dy:
            py = min((1-2**-52)*QUANT, py)
        u, v, _ = words[words[1]:words[9]].reshape(-1, 3).T
        ax, ay = (u & 65535).astype(float), (u >> 16).astype(float)
        bx, by = (v & 65535).astype(float), (v >> 16).astype(float)
        det = dx*(by-ay)-dy*(bx-ax)
        with np.errstate(invalid="ignore", divide="ignore"):
            t = ((ax-px)*(by-ay)-(ay-py)*(bx-ax))/det
            r = ((ax-px)*dy-(ay-py)*dx)/det
        split = {lo, hi}
        split.update(t[(r >= 0) & (r <= 1) & (t > lo) & (t < hi)].tolist())
        if dy:
            z = (np.concatenate((ay, by))-py)/dy
            split.update(z[(z > lo) & (z < hi)].tolist())
        seq = [lo]
        for cut in sorted(split):
            if (cut-seq[-1])*max(abs(dx), abs(dy)) > 1e-6:
                seq.append(cut)
        seq[-1] = hi
        mid = (np.asarray(seq[:-1])+seq[1:])/2
        xx, yy = px+mid*dx, py+mid*dy
        bands = np.clip((yy*64/QUANT).astype(int), 0, 63) % 8
        bits = np.full(len(mid), words[0], dtype=np.uint32)
        for i in np.unique(bands):
            aa, bb, flag = words[words[i+1]:words[i+2]].reshape(-1, 3).T
            ay, by = aa >> 16, bb >> 16
            ax, bx = (aa & 65535).astype(float), bb & 65535
            ids = np.flatnonzero(bands == i)
            batch = max(1, 300000//max(1, len(aa)))
            for start in range(0, len(ids), batch):
                sub = ids[start:start+batch]
                q = yy[sub, None]
                hits = (ay <= q) & (q < by) & (xx[sub, None] < ax+(bx-ax)*(q-ay)/np.maximum(1, by-ay))
                bits[sub] ^= np.bitwise_xor.reduce(hits*flag, axis=1)
        # Same precedence as build_natural_terrain.water_class.
        types = np.select([bits >> 4 != 0, bits & 8 != 0, bits & 4 != 0, bits & 2 != 0, bits & 1 != 0],
                          [np.where(bits & 1, 4, 2), 3, 1, 3, 1], default=2)
        prev = 0
        for stop in [*(np.flatnonzero(types[:-1] != types[1:])+1), len(mid)]:
            yield seq[prev], seq[stop], int(types[prev])
            prev = stop


def crossings(water, path):
    """Join adjacent wet intervals across cell boundaries and polyline bends."""
    begin = None
    kinds = set()
    for a,b in zip(path, path[1:]):
        if a == b:
            continue
        for s,e,k in sections(water,a,b):
            if k == 1:
                if begin is not None:
                    yield begin, end, kinds
                    begin, kinds = None, set()
            else:
                if begin is None:
                    begin = mix(a,b,s)
                end = mix(a,b,e)
                kinds.add(k)
    if begin is not None:
        yield begin, end, kinds


def geographic_index(sources, layer):
    with shapefile.Reader(str(sources/"native-globe"/f"us10-{layer}.zip")) as f:
        return STRtree([shape(r.shape.__geo_interface__) for r in f.iterShapeRecords()
                        if layer == "lakes" or r.record["featurecla"] != "Lake Centerline"])


def close_to_landmark(a, b, places):
    # Conservative envelopes around the 64 in-game positions. Test the entire
    # segment, including its width at uniform scale, rather than the midpoint.
    dx = 111320*cos(radians(a[1]))
    def xy(p):
        return ((p[0]-a[0])*dx, (p[1]-a[1])*111320)
    x,y = xy(b)
    length2 = x*x+y*y
    margin = length2**.5 * .19 + 5
    for name,p in places.items():
        if abs(p[1]-a[1]) > .04:
            continue
        u,v = xy(p)
        t = min(1,max(0,(x*u+y*v)/length2))
        if (x*t-u)**2+(y*t-v)**2 < (margin + (900 if name in SPECIAL else 350))**2:
            return name


def measure(a,b):
    angle,_,span = GEOD.inv(*a,*b)
    lon,lat,_ = GEOD.fwd(*a,angle,span/2)
    return dict(lon=round(lon,9),lat=round(lat,9),bearing_deg=round(angle%360,7)%360,
                span_meters=round(span,4),banks_lon_lat=[[round(x,11) for x in p] for p in (a,b)])


def select(water, lakes, rivers, places, path, counts):
    for a,b,kinds in crossings(water,path):
        m = measure(a,b)
        if not 80 <= m["span_meters"] <= 1800:
            counts["width"] += 1
            continue
        if 2 in kinds:
            counts["ocean"] += 1
            continue
        axis = LineString([a,b])
        if len(lakes.query(axis, predicate="intersects")):
            counts["lake"] += 1
            continue
        if 4 not in kinds and not len(rivers.query(axis, predicate="intersects")):
            counts["no_channel"] += 1
            continue
        if close_to_landmark(a,b,places):
            counts["protected"] += 1
            continue
        # Verify dry approaches on the actual straight bridge axis. This also
        # rejects clipped terminal legs ending inside water or along a bank.
        d = 1/m["span_meters"]
        if not all(water.land(mix(a,b,t)) for t in (-d,1+d)):
            counts["open_end"] += 1
            continue
        if len(path) > 2 and any(k in (1,2) and (e-s)*m["span_meters"] > .0001
                               for s,e,k in sections(water,a,b)):
            counts["bent"] += 1
            continue
        m["water_source"] = "qwg_river" if 4 in kinds else "qwg_inland_ne_channel"
        yield m



def city_counts(cities, links, rows):
    # Geographic search windows, not administrative limits or river identities.
    centers = {k: np.mean(list(d.values()),axis=0) for k,d in cities.items()}
    centers.update({"布达佩斯":(19.045,47.50), "开罗":(31.235,30.05),
                    "武汉":(114.29,30.57), "加尔各答":(88.35,22.57),
                    "布宜诺斯艾利斯":(-58.38,-34.61), "蒙特利尔":(-73.56,45.51),
                    "新奥尔良":(-90.07,29.95), "里昂":(4.84,45.76)})
    windows = [(name,p,12000) for name,p in centers.items()]
    windows += [("纽约东河上游",(-73.937,40.784),2500),("纽约哈莱姆河",(-73.937,40.829),3400),
                ("上海苏州河口", (121.48,31.245),3000),("圣彼得堡大涅瓦河",(30.302,59.946),2100)]
    result = {}
    for name,p,radius in windows:
        def nearby(pt):
            return GEOD.inv(*p,*pt)[2] <= radius
        legs = Counter(kind for kind,pt in links if nearby(pt))
        result[name] = dict(center_lon_lat=[round(float(n),7) for n in p], radius_m=radius,
                            ferry=legs["ferry"], sea=legs["sea"],
                            bridges=sum(nearby((r["lon"],r["lat"])) for r in rows))
    return result


def readback(output, water, lakes, places, edges):
    with gzip.open(output,"rt",encoding="utf8") as stream:
        rows = list(map(json.loads,stream))
    errors = Counter(ocean=0, dry_interior=0)
    for r in rows:
        a,b = r["banks_lon_lat"]
        location = measure(a, b)
        errors["coordinates"] += any(abs(r[k]-location[k]) > tolerance for k,tolerance in
                                     [("lat",2e-9),("lon",2e-9),("span_meters",.0002)])
        errors["bearing"] += abs((r["bearing_deg"]-location["bearing_deg"]+180)%360-180) > .00001
        for link in [r, *r.get("shared_edges",[])]:
            mode, grade = edges[link["edge_id"],link["leg"]]
            errors["non_ferry"] += mode != "ferry"
            errors["grade"] += grade != link["grade_1900"]
        errors["grade"] += r["bridge_id"] != MODELS[r["grade_1900"]]
        errors["width"] += not 80 <= r["span_meters"] <= 1800
        errors["landmark_envelope"] += bool(close_to_landmark(a,b,places))
        errors["lake"] += bool(len(lakes.query(LineString([a,b]), predicate="intersects")))
        # Ignore only sub-millimetre rounding of the two serialized shore points.
        for s,e,k in sections(water,a,b):
            if k in (1,2) and min(e,1-s)*r["span_meters"] > .001:
                errors["ocean" if k==2 else "dry_interior"] += 1
    if any(errors.values()):
        raise ValueError(dict(errors))
    return rows, dict(errors)


def build(args):
    water = Water(args.water)
    lakes = geographic_index(args.sources,"lakes")
    rivers = geographic_index(args.sources,"rivers_lake_centerlines")
    cities = json.loads((HERE/"bridge_landmarks_1900.json").read_text(encoding="utf8"))
    places = {k:p for group in cities.values() for k,p in group.items()}
    if len(places) != 64 or not SPECIAL <= places.keys():
        raise ValueError("Missing P73 landmark coordinates")
    counts, modes = Counter(), Counter()
    spans = defaultdict(list)
    edges, links = {}, []
    with gzip.open(OUT/"corridors.jsonl.gz","rt",encoding="utf8") as stream:
        for row in map(json.loads,stream):
            modes[row["mode"]] += 1
            # 366bd655 partitions every water run into a separate ferry or sea
            # leg. Even a 0.6% ellipsoid correction cannot lift 79 m to 80 m.
            if row["mode"] not in ("ferry","sea") or row["km"] < .079:
                continue
            path = row["lon_lat"]
            links.append((row["mode"],mix(path[0],path[-1],.5)))
            edges[row["edge_id"],row["leg"]] = row["mode"],row["corridor_grade_1900"]
            if row["mode"] == "sea":
                continue
            for m in select(water,lakes,rivers,places,row["lon_lat"],counts):
                key = tuple(sorted(tuple(round(x,8) for x in p) for p in m["banks_lon_lat"]))
                grade = row["corridor_grade_1900"]
                spans[key].append(dict(**m,grade_1900=grade,bridge_id=MODELS[grade],
                                       edge_id=row["edge_id"],leg=row["leg"]))
    rows = []
    for group in spans.values():
        group.sort(key=lambda r:(-r["grade_1900"],r["edge_id"],r["leg"]))
        row = group[0]
        if len(group) > 1:
            row["shared_edges"] = [{k:r[k] for k in ("edge_id","leg","grade_1900")} for r in group[1:]]
        rows.append(row)
    rows.sort(key=lambda r:(r["edge_id"],r["leg"],r["lat"],r["lon"]))
    write_rows(args.output,rows)
    rows, errors = readback(args.output, water, lakes, places, edges)
    report = dict(corridors_revision="366bd655", input_legs=modes, rejected=counts,
                  city_link_min_km=0.079,
                  protected_radius_m=dict(bridge=900, other=350, extra_half_width="0.19 * span_meters + 5"),
                  interpretation="QWG crossings inferred from P77. Historical existence not established.",
                  bridges=len(rows), shared_links=sum(len(r.get("shared_edges",[])) for r in rows),
                  bridge_types=Counter(r["bridge_id"] for r in rows),
                  water_sources=Counter(r["water_source"] for r in rows),
                  span_meters=[min(r["span_meters"] for r in rows),max(r["span_meters"] for r in rows)],
                  landmark_count=len(places), readback_errors=errors,
                  cities=city_counts(cities, links, rows))
    args.output.with_suffix("").with_suffix(".report.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2)+"\n",encoding="utf8")
    print(len(rows), errors)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--water", type=Path, required=True)
    parser.add_argument("--sources", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=OUT/"bridges_1900.jsonl.gz")
    build(parser.parse_args())

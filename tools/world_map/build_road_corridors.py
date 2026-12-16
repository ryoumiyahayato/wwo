"""Build the P77 geographic graph. All inputs are local, read-only data."""
import argparse
from collections import Counter, defaultdict
import gzip
import json
from math import asin, ceil, cos, floor, hypot, log10, radians, sin, sqrt
from pathlib import Path
from tempfile import TemporaryDirectory
import zlib

import numpy as np
import rasterio
import shapefile
from rasterio.features import rasterize
from scipy import ndimage, sparse
from scipy.spatial import cKDTree
import zstandard

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "data"
POP = DATA / "historical_population_1900"
GAZ = POP / "gazetteer"
NET = DATA / "alpha/historical_transport_network_1900"
OUT = DATA / "world_map/corridors_1900"
W, H = 18000, 9000
KM = 6371.0088 * radians(1)
LIMIT = 0.30
SCALE = 256 / 360
QUANT = 65472


def read(path):
    return json.loads(path.read_bytes())


def dump(obj):
    return (json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":"),
                       allow_nan=False) + "\n").encode()


def write_rows(path, rows):
    with path.open("wb") as stream, gzip.GzipFile(
            filename="", fileobj=stream, mode="wb", compresslevel=6, mtime=0) as gz:
        for row in rows:
            gz.write(dump(row))


def distance(a, b):
    h = sin(radians(a[1] - b[1])/2)**2 + cos(radians(a[1])) * cos(
        radians(b[1])) * sin(radians(a[0] - b[0])/2)**2
    return 12742.0176 * asin(min(1, sqrt(h)))


def sphere(points):
    lon, lat = np.radians(points).T
    return np.column_stack((np.cos(lon)*np.cos(lat), np.sin(lon)*np.cos(lat), np.sin(lat)))


def mix(a, b, t):
    return tuple(x + t*(y-x) for x, y in zip(a, b))


def cell(p):
    return floor((180+p[0])*50) % W, floor((90-p[1])*50)


def center(x, y):
    return ((int(x) % W + .5)/50 - 180, 90 - (int(y)+.5)/50)


def cuts(a, b, step):
    ts = {0., 1.}
    for x, y in zip(a, b):
        lo, hi = sorted((x*step, y*step))
        for k in range(floor(lo)+1, ceil(hi)):
            t = (k/step-x)/(y-x)
            if 0 < t < 1:
                ts.add(t)
    return sorted(ts)


class Water:
    """WWOWAT01. Split at cell borders, shoreline crossings and omitted horizontals."""
    def __init__(self, path):
        self.data = np.memmap(path, mode="r", dtype="u1")
        self.offset = np.frombuffer(self.data, "<u8", 32769, 8)
        self.classes = np.frombuffer(self.data, "u1", 32768, 8+32769*8)
        if bytes(self.data[:8]) != b"WWOWAT01" or self.offset[-1] != self.data.size:
            raise ValueError(path)

    def lookup(self, x, y):
        ix, iy = floor(x), floor(y)
        page = iy*256 + ix % 256
        kind = self.classes[page]
        if kind:
            return int(kind), None
        start, end = map(int, self.offset[page:page+2])
        words = np.frombuffer(self.data, "<u4", (end-start)//4, start)
        entry = int(words[min(7, int((1-(y-iy))*8))*8 + int((x-ix)*8)])
        if not entry:
            raise ValueError(f"Empty QWG cell {page}")
        return (entry, None) if entry <= 3 else (0, words[entry-4:])

    @staticmethod
    def wet(words, x, y):
        i = min(63, max(0, int(y*64/QUANT))) % 8
        edges = words[words[i+1]:words[i+2]].reshape(-1, 3)
        a, b, flag = edges.T
        ay, by = a >> 16, b >> 16
        cross = (ay <= y) & (by > y)
        ax, bx = (a[cross] & 65535).astype(float), b[cross] & 65535
        hit = x < ax + (bx-ax)*(y-ay[cross])/(by[cross]-ay[cross])
        bits = int(words[0] ^ np.bitwise_xor.reduce(flag[cross][hit]))
        return bool(bits >> 4 or bits & 8 or not bits & 4 and (bits & 2 or not bits & 1))

    def land(self, p):
        x, y = (180+p[0])*SCALE, (90-p[1])*SCALE
        kind, words = self.lookup(x, y)
        if kind:
            return kind == 1
        # The north edge belongs to the page below it. Match the QWG half-open ray.
        qy = min(1-2**-52, 1-y % 1)
        return not self.wet(words, (x % 1)*QUANT, qy*QUANT)

    def intervals(self, a, b):
        """Yield exact parameter intervals, using page-local coordinates for parity."""
        ts = cuts(a, b, SCALE*8)
        for lo, hi in zip(ts, ts[1:]):
            lon, lat = mix(a, b, (lo+hi)/2)
            x, y = (180+lon)*SCALE, (90-lat)*SCALE
            kind, words = self.lookup(x, y)
            if kind:
                yield lo, hi, kind != 1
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
                # A horizontal shore is omitted by the parity writer. Both ends
                # occur on incident edges, possibly clipped to a cell boundary.
                z = (np.concatenate((ay, by))-py)/dy
                split.update(z[(z > lo) & (z < hi)].tolist())
            # A cell edge and its quantized copy can differ by a few ulps.
            seq = [lo]
            for cut in sorted(split):
                if (cut-seq[-1])*max(abs(dx), abs(dy)) > 1e-6:
                    seq.append(cut)
            seq[-1] = hi
            if len(seq) == 1:
                continue
            if len(seq) < 5:
                for s, e in zip(seq, seq[1:]):
                    mid = (s+e)/2
                    yield s, e, self.wet(words, px+mid*dx, py+mid*dy)
                continue
            # Batch parity queries in a common latitude band.
            mid = (np.array(seq[:-1])+seq[1:])/2
            xx, yy = px+mid*dx, py+mid*dy
            bands = np.clip((yy*64/QUANT).astype(int), 0, 63) % 8
            bits = np.full(len(mid), words[0], dtype=np.uint32)
            for i in np.unique(bands):
                aa, bb, flag = words[words[i+1]:words[i+2]].reshape(-1, 3).T
                ay, by = aa >> 16, bb >> 16
                ax, bx = (aa & 65535).astype(float), bb & 65535
                for sub in np.array_split(np.flatnonzero(bands == i), 1+len(aa)*len(mid)//300000):
                    if not sub.size:
                        continue
                    q = yy[sub, None]
                    hits = (ay <= q) & (q < by) & (xx[sub, None] < ax+(bx-ax)*(q-ay)/np.maximum(1, by-ay))
                    bits[sub] ^= np.bitwise_xor.reduce(hits*flag, axis=1)
            wet = ((bits >> 3) != 0) | (((bits & 4) == 0) & ((bits & 3) != 1))
            prev = 0
            for stop in [*(np.flatnonzero(wet[:-1] != wet[1:])+1), len(mid)]:
                yield seq[prev], seq[stop], bool(wet[prev])
                prev = stop


class Terrain:
    def __init__(self, sources, water):
        self.water = Water(water)
        self.dry_slope = {}
        mask = gzip.decompress((GAZ/"ne10m_land.bits.gz").read_bytes())
        self.mainland = np.unpackbits(np.frombuffer(mask, "u1")).reshape(H, W).view(bool)
        self.land = self.mainland.copy()
        self.river = np.zeros((H, W), "u1")
        for name, target in [("lakes", self.land.view("u1")), ("rivers_lake_centerlines", self.river)]:
            with shapefile.Reader(str(sources/"native-globe"/f"us10-{name}.zip")) as shapes:
                rasterize(((f.__geo_interface__, int(name != "lakes")) for f in shapes.iterShapes()),
                          out=target, transform=rasterio.transform.from_origin(-180, 90, .02, .02))
        with rasterio.open(sources/"natural-terrain/gmt-1m-nju.grd") as src:
            if src.shape != (10801, 21601) or src.xy(0, 0)[0] != -180:
                raise ValueError("expected GMT 1 arcminute gridline registration")
            self.dem = src.read(1)
        self.dx = np.cos(np.radians(90-(np.arange(H)+.5)/50)) * KM/50
        self.dy = KM/50
        self.crop = np.frombuffer(zstandard.ZstdDecompressor().decompress(
            (DATA/"resource-geography/hyde-1900/cropland.f32.zst").read_bytes(), max_output_size=4320*2160*4),
            "<f4").reshape(2160, 4320)

    def fields(self, x, y):
        """Central-difference slope on DEM, valley depth and nearby channel bonus."""
        # Nearest 1′ gridline to the center of each 0.02° routing cell.
        i, j = (x % W*6+5)//5, (y*6+5)//5
        h = self.dem[j, i].astype(float)
        w, e = self.dem[j, i-1], self.dem[j, i+1]
        n, s = self.dem[j-1, i], self.dem[j+1, i]
        slope = np.hypot((w.astype(float)-e)/self.dx[y], (n.astype(float)-s)/self.dy)*.0006
        valley = np.clip(((w.astype(float)+e+n+s)/4-h)/35, 0, 1)
        channel = self.river[y, x % W].copy()
        for du, dv in [(1, 0), (-1, 0), (0, 1), (0, -1)]:
            channel |= self.river[y+dv, (x+du) % W]
        return h, slope, valley*.5+channel*.5

    def local(self, p, radius):
        u, v = cell(p)
        y, x = np.mgrid[v-radius:v+radius+1, u-radius:u+radius+1]
        _, slope, valley = self.fields(x, y)
        ok = self.land[y, x % W] & (slope <= LIMIT)
        return [(center(xi, yi), float(g), float(f)) for xi, yi, g, f in
                zip(x[ok], y[ok], slope[ok], valley[ok])]

    def snap(self, p):
        for radius in (2, 5, 12, 30):
            for q, _, _ in sorted(self.local(p, radius), key=lambda item: distance(p, item[0])):
                if self.water.land(q):
                    return cell(q)
        raise ValueError(f"No dry access at {p}")


    def route(self, start, end, obstacles=()):
        """Least-cost path. Large windows use a coarse pass then a fine band."""
        x0, y0 = start
        x1, y1 = end
        x1 = x0+(x1-x0+W//2) % W-W//2
        span = max(abs(x1-x0), abs(y1-y0))
        for margin in (max(12, span//4), max(45, span//2), max(135, span)):
            left, top = min(x0, x1)-margin, max(1, min(y0, y1)-margin)
            right, bottom = max(x0, x1)+margin, min(H-2, max(y0, y1)+margin)
            step = max(1, ceil(sqrt((right-left+1)*(bottom-top+1)/180000)))
            band = None
            if step > 1:
                y, x = np.mgrid[top:bottom+1:step, left:right+1:step]
                coarse = self.solve(x, y, ((x0-left)//step, (y0-top)//step),
                                    ((x1-left)//step, (y1-top)//step), step)
                if coarse is None:
                    continue
                mask = np.zeros_like(x, bool)
                mask[tuple(coarse.T[::-1])] = True
                band = ndimage.maximum_filter(mask, size=2*max(2, ceil(18/step))+1)
            height, width = bottom-top+1, right-left+1
            if band is None:
                y, x = np.mgrid[top:bottom+1, left:right+1]
            else:
                y, x = np.nonzero(band[np.arange(height)[:, None]//step, np.arange(width)//step])
                x, y = x+left, y+top
            path = self.solve(x, y, (x0-left, y0-top), (x1-left, y1-top), 1,
                              (top, left, height, width) if band is not None else None, obstacles)
            if path is not None:
                return [(int(x+left), int(y+top)) for x, y in path]
        raise ValueError(f"No terrain path {start} {end}")

    def solve(self, x, y, start, end, step, window=None, obstacles=()):
        h, grade, valley = self.fields(x, y)
        dry = self.land[y, x % W]
        valid = (grade <= LIMIT) | ~dry
        if step > 1:
            valid[:] = True  # guide only, never exported
        weight = np.where(dry, 1 + 18*grade + 170*grade**2 - .38*valley, 2.8)
        if obstacles:
            # Penalize detailed QWG water discovered on the first alignment.
            if window:
                ids = np.isin(y*W+x, obstacles)
                weight[ids] += 25
            else:
                oy, ox = np.divmod(obstacles, W)
                iy, ix = oy-y[0, 0], ox-x[0, 0]
                ok = (iy >= 0) & (iy < len(y)) & (ix >= 0) & (ix < x.shape[1])
                weight[iy[ok], ix[ok]] += 25
        if window:
            top, left, rows, cols = window
            index = np.full((rows, cols), -1, np.int32)
            index[y[valid]-top, x[valid]-left] = np.arange(valid.sum())
        else:
            index = np.full(x.shape, -1, np.int32)
            index[valid] = np.arange(valid.sum())
        src, dst = index[start[::-1]], index[end[::-1]]
        if src < 0 or dst < 0:
            return None
        row, col = np.nonzero(index >= 0)
        width = index.shape[1]
        h, weight, dry, y = (v[valid] for v in (h, weight, dry, y))
        ii, jj, costs = [], [], []
        for dx, dy in [(1, 0), (0, 1), (1, 1), (-1, 1)]:
            i = np.flatnonzero((row+dy < len(index)) & (col+dx < width) & (col+dx >= 0))
            j = index[row[i]+dy, col[i]+dx]
            good = j >= 0
            if dx and dy:
                # Prevent diagonal shortcuts around water or steep corners.
                a, b = index[row[i], col[i]+dx], index[row[i]+dy, col[i]]
                good &= (a >= 0) & (b >= 0) & (dry[i] == dry[j]) & (dry[a] == dry[i]) & (dry[b] == dry[i])
            i, j = i[good], j[good]
            km = np.hypot(self.dx[y[i]]*dx, self.dy*dy)*step
            incline = abs(h[i]-h[j])/(1000*km)
            both = dry[i] & dry[j]
            allow = (~both) | (incline <= LIMIT) | (step > 1)
            cost = km*((weight[i]+weight[j])/2 + np.where(both, 14*incline, 0))
            cost += 65*(dry[i] != dry[j])
            ii.append(i[allow])
            jj.append(j[allow])
            costs.append(cost[allow])
        graph = sparse.csr_matrix((np.concatenate(costs), (np.concatenate(ii), np.concatenate(jj))),
                                  shape=(len(row), len(row)))
        _, prev = sparse.csgraph.dijkstra(graph, directed=False, indices=int(src), return_predecessors=True)
        if prev[dst] < 0:
            return None
        path = [dst]
        while path[-1] != src:
            path.append(prev[path[-1]])
        return np.column_stack((col, row))[path[::-1]]


def villages(terrain, cities):
    districts = read(DATA/"world_map/historical/district_resources_1900.json")["districts"]
    tree = cKDTree(sphere([row[2:4] for row in districts]))
    countries = {r[1]: r[3] for r in read(DATA/"alpha/historical_world_economy_1900/countries_compact.json")["rows"]}
    observations = defaultdict(list)
    with gzip.open(POP/"population_1900.jsonl.gz") as stream:
        for r in map(json.loads, stream):
            if r["kind"] in ("admin", "territory", "country") and r["population_value"]:
                observations[r["unit_id"]].append(r)
    used = set()
    for key, r in sorted(cities.items()):
        p = (r["longitude"], r["latitude"])
        unit = r["source_parent_id"]
        if unit in observations:
            row = min(observations[unit], key=lambda x: (abs(int(x["date"][:4])-1900), x["record_id"]))
            population, basis = row["population_value"], row["record_id"]
        else:
            basis = "country"
            if unit not in countries:
                district = districts[tree.query(sphere([p]))[1][0]]
                unit, basis = district[1], f"nearest_district:{district[0]}:country"
            population = countries[unit]
        count = max(2, min(6, int(log10(population))-2))
        ranked = []
        for q, grade, valley in terrain.local(p, 10):
            km = distance(p, q)
            if not (2 <= km <= 8) or q in used:
                continue
            crop = max(0., float(terrain.crop[int((90-q[1])*12), int((180+q[0])*12)]))
            # HYDE cropland is hectares per five-minute cell.
            fraction = min(1., crop/(100*(KM/12)**2*cos(radians(q[1]))))
            tie = zlib.crc32(f"p77/{key}/{cell(q)}".encode()) / 2**32
            score = 2*fraction + valley - 4*grade + .35*tie
            ranked.append((-score, q))
        points = []
        for _, q in sorted(ranked):
            if terrain.water.land(q) and all(distance(q, other) >= 1.5 for other in points):
                points.append(q)
                used.add(q)
                if len(points) == count:
                    break
        if not points:
            raise ValueError(f"No village sites {key}")
        yield dict(city_key=key, admin_id=unit, population=population, population_basis=basis,
                   lon_lat=[[round(x, 6), round(y, 6)] for x, y in points])


def nodes(terrain, cities):
    places = {p[0]: p[3] for p in read(NET/"map_identities.json")["places"]}
    areas = read(NET/"network_geometry.json")["area_reference_points"]
    audit = read(ROOT/"docs/market_graph_and_resource_audit.json")["markets"]
    markets = Path(__file__).with_name("market_ids_1900.txt").read_text().splitlines()
    if len(set(markets)) != 331 or len(markets) != 331:
        raise ValueError("Expected 331 unique market keys")
    groups = {}

    def add(key, point, kind, pop=0):
        pos = terrain.snap(point)
        if pos not in groups:
            groups[pos] = dict(node_id=key, grid=pos, members=[], population=0)
        group = groups[pos]
        group["population"] = max(group["population"], pop)
        member = dict(id=key, kind=kind, lon_lat=point)
        if kind in ("station", "area_reference"):
            member["transport_node_id"] = key.removeprefix("market:center:").replace("market:legacy_aggregate:", "area:")
        group["members"].append(member)
        return group["node_id"]

    for key, r in sorted(cities.items()):
        add(key, [r["longitude"], r["latitude"]], "city", r["population_value"])
    for key in markets:
        if key.startswith("market:legacy_aggregate:"):
            ref = "area:" + key.split(":", 2)[2]
            add(key, areas[ref], "area_reference")
        else:
            ref = key.removeprefix("market:center:")
            add(key, places[ref] if ref in places else audit[key]["station_lon_lat"], "station")
    rails = []
    positions = {name: p for name, _, p in read(NET/"gateway_positions.json")["positions"]}
    stations = {}
    for row in read(NET/"named_rail.json") + read(NET/"international_rail.json"):
        pair = []
        for side in ("origin", "destination"):
            name = row[side+"_city"]
            point = row.get(side+"_point") or positions[name]
            station = "rail_stop:"+row[side+"_entity_id"]+":"+name
            if station not in stations:
                stations[station] = add(station, point, "rail_stop")
            pair.append(stations[station])
        rails.append((*pair, row["id"], 3 if row["profile"]["capacity_units"] >= 120 else 2))
    return {r["node_id"]: r for r in groups.values()}, markets, rails


def pairs(groups, rails):
    """Named rail, a geodesic spanning tree and two local neighbours."""
    keys = list(groups)
    vectors = sphere([center(*g["grid"]) for g in groups.values()])
    tree = cKDTree(vectors)
    seen = set()
    for a, b, edge, grade in rails:
        if a != b:
            seen.add(tuple(sorted((a, b))))
            yield a, b, edge, grade
    from scipy.spatial.distance import cdist
    mst = sparse.csgraph.minimum_spanning_tree(cdist(vectors, vectors)).tocoo()
    links = {tuple(sorted((int(i), int(j)))) for i, j in zip(mst.row, mst.col)}
    for i, row in enumerate(tree.query(vectors, k=3)[1]):
        links.update(tuple(sorted((i, int(j)))) for j in row if j != i)
    for i, j in sorted(links):
        a, b = sorted((keys[i], keys[j]))
        if (a, b) in seen:
            continue
        main = any(groups[k]["population"] >= 50000 or any(
            m["kind"] in ("area_reference", "station") for m in groups[k]["members"]) for k in (a, b))
        yield a, b, f"p77/{a}/{b}", int(main)



def vertex(p):
    # Disambiguate exact page seams by 1e-8 degrees toward the owning cell.
    lon, lat = (round(z, 9) for z in p)
    if (lon*SCALE*8).is_integer():
        lon = round(lon+1e-8, 9)
    if (lat*SCALE*8).is_integer():
        lat = round(lat-1e-8, 9)
    return lon, lat


def smooth(terrain, path, groups, a, b):
    """Round turns inside their own cells. Never shortcut across another cell."""
    pts = [center(*p) for p in path]
    for i, j, k in [(0, 1, a), (-1, -2, b)]:
        km = min(1.8, .38 + .0008*sqrt(groups[k]["population"]))
        t = min(.3, km/distance(pts[i], pts[j]))
        while not terrain.water.land(vertex(mix(pts[i], pts[j], t))):
            t *= .5
            if t < 1e-7:
                raise ValueError(f"No dry exit at {k}")
        pts[i] = mix(pts[i], pts[j], t)
    result = [pts[0]]
    for i in range(1, len(path)-1):
        if all(l+r == 2*c for l, c, r in zip(path[i-1], path[i], path[i+1])):
            continue
        result.extend([mix(pts[i], pts[j], .25) for j in (i-1, i+1)])
    result.append(pts[-1])
    return [vertex(point) for point in result]


def partition(terrain, points):
    """Separate dry, shoreline and wet intervals before serializing any land leg."""
    pieces = []
    for a, b in zip(points, points[1:]):
        ts = cuts(a, b, 50)
        ne = []
        for lo, hi in zip(ts, ts[1:]):
            x, y = cell(mix(a, b, (lo+hi)/2))
            if not terrain.land[y, x]:
                ne.append((lo, hi))
        wet = [(lo, hi) for lo, hi, water in terrain.water.intervals(a, b) if water]
        bounds = sorted({0., 1., *(t for pair in wet+ne for t in pair)})
        for lo, hi in zip(bounds, bounds[1:]):
            if (hi-lo)*max(abs(b[0]-a[0]), abs(b[1]-a[1])) < 1e-12:
                continue
            mid = (lo+hi)/2
            kind = "wet" if any(s <= mid <= e for s, e in wet) else (
                "coast" if any(s <= mid <= e for s, e in ne) else "land")
            if not pieces or pieces[-1][0] != kind:
                pieces.append((kind, [mix(a, b, lo)]))
            pieces[-1][1].append(mix(a, b, hi))
    return pieces


def legs(terrain, groups, a, b, edge, grade):
    path = terrain.route(groups[a]["grid"], groups[b]["grid"])
    parts = partition(terrain, smooth(terrain, path, groups, a, b))
    avoid = set()
    for kind, pts in parts:
        if kind != "wet" or sum(distance(u, v) for u, v in zip(pts, pts[1:])) < 1:
            continue
        for u, v in zip(pts, pts[1:]):
            intervals = cuts(u, v, 50)
            for s, e in zip(intervals, intervals[1:]):
                x, y = cell(mix(u, v, (s+e)/2))
                if terrain.land[y, x] and not terrain.water.land(center(x, y)):
                    avoid.add((x, y))
    if avoid:
        around = {(x+dx, y+dy) for x, y in avoid for dx in range(-2, 3) for dy in range(-2, 3)}
        blocked = sorted(y*W+x for x, y in around if terrain.land[y, x] and not terrain.water.land(center(x, y)))
        path = terrain.route(groups[a]["grid"], groups[b]["grid"], blocked)
        parts = partition(terrain, smooth(terrain, path, groups, a, b))
    # Both masks must be dry at a road end. Keep a small setback from the cut.
    for i, (kind, pts) in enumerate(parts):
        if kind != "land":
            continue
        for j, k, neighbor in [(0, 1, i-1), (-1, -2, i+1)]:
            if 0 <= neighbor < len(parts):
                pts[j] = mix(pts[j], pts[k], min(.15, .0005/max(1e-10, distance(pts[j], pts[k]))))
    start = a
    for i, (kind, pts) in enumerate(parts):
        end = b if i == len(parts)-1 else f"transfer/{edge}/{i}"
        if kind != "land":
            if i and parts[i-1][0] == "land":
                pts[0] = parts[i-1][1][-1]
            if i+1 < len(parts) and parts[i+1][0] == "land":
                pts[-1] = parts[i+1][1][0]
        length = sum(distance(u, v) for u, v in zip(pts, pts[1:]))
        if kind == "wet":
            offshore = any(not terrain.mainland[cell(mix(u, v, .5))[::-1]]
                           for u, v in zip(pts, pts[1:]))
            mode = "sea" if offshore else "ferry"
        else:
            mode = "land" if kind == "land" else "shore_access"
        yield dict(edge_id=edge, leg=i, from_id=start, to_id=end, mode=mode,
                   grade_1900=grade if kind == "land" else None, corridor_grade_1900=grade,
                   lon_lat=pts, km=round(length, 9),
                   corridor_from=a, corridor_to=b)
        start = end


def round_land(terrain, leg):
    """Sample the quadratic limit of Chaikin subdivision on each dry turn."""
    if leg["mode"] != "land" or len(leg["lon_lat"]) < 3:
        return leg
    pts = leg["lon_lat"]
    def valid(a, b):
        if not terrain.water.land(b):
            return False
        ts = cuts(a, b, 50)
        for q in [b, *(mix(a, b, (s+t)/2) for s, t in zip(ts, ts[1:]))]:
            x, y = cell(q)
            if not terrain.land[y, x]:
                return False
            if (x, y) not in terrain.dry_slope:
                terrain.dry_slope[x, y] = terrain.fields(np.int64(x), np.int64(y))[1] <= LIMIT
            if not terrain.dry_slope[x, y]:
                return False
        return not any(wet for _, _, wet in terrain.water.intervals(a, b))

    out = [pts[0]]
    for a, b, c in zip(pts, pts[1:], pts[2:]):
        left, right = distance(a, b), distance(b, c)
        # Equal metric tangents, bounded within the original route neighbourhood.
        radius = min(.49*min(left, right), .95)
        while radius > .0001:
            u, v = mix(b, a, radius/left), mix(b, c, radius/right)
            n = 4 if radius > .08 else 2
            arc = [mix(mix(u, b, i/n), mix(b, v, i/n), i/n) for i in range(n+1)]
            chain = [out[-1], *arc, c]
            if all(valid(s, t) for s, t in zip(chain, chain[1:])):
                out.extend(arc)
                break
            radius *= .5
        else:
            out.append(b)
    out.append(pts[-1])
    leg["lon_lat"] = out
    leg["km"] = round(sum(distance(a, b) for a, b in zip(out, out[1:])), 9)
    return leg


def build(terrain, output):
    rows = list(map(json.loads, (GAZ/"cities.jsonl").read_bytes().splitlines()))
    cities = {r["city_key"]: r for r in rows}
    if len(cities) != 1662 or len(rows) != len(cities):
        raise ValueError("P76 city keys")
    groups, markets, rails = nodes(terrain, cities)
    exits = defaultdict(list)
    write_rows(output/"villages_deterministic.jsonl.gz", villages(terrain, cities))
    connections = list(pairs(groups, rails))

    def network():
        for i, (a, b, edge, grade) in enumerate(connections):
            if i % 250 == 0:
                print(f"Routing {i}/{len(connections)}", flush=True)
            for leg in legs(terrain, groups, a, b, edge, grade):
                for node, side, index in [(a, "from_id", 0), (b, "to_id", -1)]:
                    if leg[side] == node:
                        exits[node].append(dict(edge_id=edge, lon_lat=leg["lon_lat"][index]))
                yield round_land(terrain, leg)

    write_rows(output/"corridors.jsonl.gz", network())
    write_rows(output/"nodes.jsonl.gz", (dict(node_id=k, members=g["members"], exits=exits[k],
                                              anchor_lon_lat=[round(x, 6) for x in center(*g["grid"])])
                                         for k, g in groups.items()))
    return cities, markets



def read_rows(path):
    with gzip.open(path, "rb") as stream:
        yield from map(json.loads, stream)


def summarize(terrain, output, cities, markets):
    members, exits = {}, {}
    city_ids, market_ids = [], []
    for row in read_rows(output/"nodes.jsonl.gz"):
        node = row["node_id"]
        for entry in row["members"]:
            members[entry["id"]] = node
            if entry["kind"] == "city":
                city_ids.append(entry["id"])
            if entry["kind"] in ("station", "area_reference"):
                market_ids.append(entry["id"])
        for gate in row["exits"]:
            exits[node, gate["edge_id"]] = gate["lon_lat"]
    sites = list(read_rows(output/"villages_deterministic.jsonl.gz"))
    if (len(sites) != len(cities) or {r["city_key"] for r in sites} != cities.keys()
            or sorted(cities) != sorted(city_ids) or sorted(markets) != sorted(market_ids)):
        raise ValueError("City or market key mismatch")
    radii = []
    for row in sites:
        r = cities[row["city_key"]]
        p = r["longitude"], r["latitude"]
        if not row["lon_lat"]:
            raise ValueError(row["city_key"])
        for q in row["lon_lat"]:
            radius = distance(p, q)
            if not 2 <= radius <= 8 or not terrain.land[cell(q)[::-1]] or not terrain.water.land(q):
                raise ValueError((row["city_key"], q))
            radii.append(radius)

    graph = defaultdict(set)
    counts, lengths, grades = Counter(), Counter(), Counter()
    segments = 0
    dry_cells = set()
    last = None
    for r in read_rows(output/"corridors.jsonl.gz"):
        edge, mode = r["edge_id"], r["mode"]
        a, b, pts = r["from_id"], r["to_id"], r["lon_lat"]
        if r["leg"] == 0:
            if a != r["corridor_from"] or exits.pop((a, edge)) != pts[0] or last:
                raise ValueError(f"Departure {edge}")
            grades[r["corridor_grade_1900"]] += 1
        elif last != (edge, r["leg"], a, pts[0]):
            raise ValueError(f"Broken transfer {edge}")
        last = (edge, r["leg"]+1, b, pts[-1])
        if b == r["corridor_to"]:
            if exits.pop((b, edge)) != pts[-1]:
                raise ValueError(f"Arrival {edge}")
            last = None
        graph[a].add(b)
        graph[b].add(a)
        counts[mode] += 1
        lengths[mode] += r["km"]
        if mode == "land":
            segments += len(pts)-1
            if not all(map(terrain.water.land, pts)):
                raise ValueError(f"Wet vertex {edge}/{r['leg']}")
            for u, v in zip(pts, pts[1:]):
                if any(wet for _, _, wet in terrain.water.intervals(u, v)):
                    raise ValueError(f"QWG water {edge}/{r['leg']} {u} {v}")
                ts = cuts(u, v, 50)
                for lo, hi in zip(ts, ts[1:]):
                    dry_cells.add(cell(mix(u, v, (lo+hi)/2)))
            dry_cells.update(map(cell, pts))
    if last or exits:
        raise ValueError("Incomplete exit bindings")
    x, y = np.array(sorted(dry_cells)).T
    if not terrain.land[y, x].all() or terrain.fields(x, y)[1].max() > LIMIT:
        raise ValueError("Land segment outside dry slope mask")
    todo = [members[markets[0]]]
    reached = set(todo)
    while todo:
        for k in graph[todo.pop()]:
            if k not in reached:
                reached.add(k)
                todo.append(k)
    if set(members.values()) - reached:
        raise ValueError("Disconnected graph")
    return dict(schema="wwo.corridors_1900.v1", gazetteer_revision="74533155",
                coordinates="WGS84 lon,lat degrees", slope_limit=LIMIT,
                city_keys=len(cities), markets=len(markets), unreachable_markets=0,
                nodes=len(set(members.values())), corridors=sum(grades.values()),
                corridor_grades=dict(grades), legs=dict(counts), land_segments=segments,
                km={k: round(v, 3) for k, v in lengths.items()}, wet_land_segments=0,
                village_clusters=len(radii), village_keys=len(sites),
                village_radius_km=[round(min(radii), 6), round(max(radii), 6)],
                files=["nodes.jsonl.gz", "corridors.jsonl.gz", "villages_deterministic.jsonl.gz"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sources", type=Path, required=True, help="Local offline-map-sources directory")
    parser.add_argument("--water", type=Path, required=True, help="WWOWAT01 water-geometry.qwg")
    parser.add_argument("--output", type=Path, default=OUT)
    args = parser.parse_args()
    terrain = Terrain(args.sources, args.water)
    args.output.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=args.output.parent, prefix=".p77-") as tmp:
        stage = Path(tmp)
        cities, markets = build(terrain, stage)
        print("Checking serialized land legs, city keys and market reachability", flush=True)
        manifest = summarize(terrain, stage, cities, markets)
        (stage/"manifest.json").write_bytes(dump(manifest))
        for name in [*manifest["files"], "manifest.json"]:
            (stage/name).replace(args.output/name)
        print(json.dumps(manifest, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()


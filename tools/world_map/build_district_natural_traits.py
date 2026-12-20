"""Build opening district geography. See docs/l0-district-natural-traits.md."""
import argparse
from collections import Counter, defaultdict
import gzip
import json
import math
from pathlib import Path

import numpy as np
import rasterio
from rasterio.features import rasterize
from rasterio.transform import from_origin
from shapely import contains_xy
from shapely.geometry import Polygon, Point
import zstandard

from district_trait_atlas import read_admin_grid
from district_trait_water import land_at, read_water_grid

DATA = Path(__file__).resolve().parents[2] / "data"
HISTORY = DATA / "world_map/historical"
GEO = DATA / "resource-geography"
ZONES = ("tropical", "arid", "temperate", "continental", "polar")
STEP = 360 / 16384


def climate(root):
    # CRU CL 2.0 has different coverage and record order for each variable.
    def monthly(name):
        with gzip.open(root / f"grid_10min_{name}.dat.gz") as stream:
            raw = np.loadtxt(stream, usecols=range(14))
        index = ((90 - raw[:, 0]) * 6).astype(int) * 2160 + ((raw[:, 1] + 180) * 6).astype(int)
        return index, raw[:, 2:]

    rain_id, rain = monthly("pre")
    temp_id, temp = monthly("tmp")
    ids, r, t = np.intersect1d(rain_id, temp_id, return_indices=True)
    all_annual = rain.sum(axis=1)
    all_mean = temp.mean(axis=1)
    rain, temp = rain[r], temp[t]
    annual, mean = all_annual[r], all_mean[t]
    north_summer = rain[:, 3:9].sum(axis=1)
    summer = np.where(ids // 2160 < 540, north_summer, annual - north_summer)
    threshold = 20 * mean + np.select(
        [summer >= .7 * annual, summer <= .3 * annual], [280, 0], default=140)
    zone = np.select(
        [temp.max(axis=1) < 10, annual < threshold, temp.min(axis=1) >= 18, temp.min(axis=1) > 0],
        [4, 1, 0, 2], default=3)
    # Gruber's central permafrost extent curve, evaluated before area averaging.
    sigma = 3 / 1.2815515655446004
    frost = [.5 * math.erfc((x + 5) / (math.sqrt(2) * sigma)) for x in all_mean]

    def grid(index, values):
        result = np.full(1080 * 2160, np.nan)
        result[index] = values
        return result.reshape(1080, 2160)

    return {
        "annual_precipitation_mm": grid(rain_id, all_annual),
        "water_availability_index": grid(ids, annual / (annual + 22 * np.maximum(6, mean + 10))),
        "desert_fraction": grid(ids, (zone == 1) & (annual < .5 * threshold)),
        "permafrost_fraction": grid(temp_id, frost),
        "zone": grid(ids, zone),
    }


def land_layers(root):
    def band(path, dtype, shape):
        size = math.prod(shape) * np.dtype(dtype).itemsize
        raw = zstandard.ZstdDecompressor().decompress(path.read_bytes(), max_output_size=size)
        return np.frombuffer(raw, dtype=dtype).reshape(shape)

    def hyde(name):
        return band(GEO / f"hyde-1900/{name}.f32.zst", "<f4", (2160, 4320))

    area = hyde("land_area")

    def fraction(name):
        layer = hyde(name)
        valid = (area > 0) & (layer >= 0)
        ratio = np.divide(layer, area, out=np.full_like(area, np.nan), where=valid)
        return ratio

    crop, pasture = fraction("cropland"), fraction("pasture")
    unconverted = np.maximum(0, 1 - crop - pasture - fraction("conv_rangeland"))
    veg = np.loadtxt(root / "glpotveg_5min.asc.gz", skiprows=6, dtype=np.int16)
    sq = np.loadtxt(root / "sq1.asc", skiprows=5, dtype=np.uint8)
    if veg.shape != area.shape or sq.shape != area.shape:
        raise ValueError("expected global 5-minute vegetation and soil grids")
    scores = np.array([np.nan, .9, .7, .5, .2, np.nan, np.nan, np.nan], dtype=np.float32)
    forest = band(GEO / "forest.u16.zst", "<u2", (720, 1440))
    return {
        "soil_fertility_index": np.where(area > 0, scores[sq], np.nan),
        "cropland_fraction": crop,
        "pasture_fraction": pasture,
        "natural_grassland_fraction": np.where(veg == -9999, np.nan, (veg == 10) * unconverted),
        "forest_fraction": np.where(forest == 65535, np.nan, forest / 10000),
    }


def topography(dem, lon, lat, coastal):
    # GMT gridline registration, including the duplicate longitude at +180.
    x = np.rint((lon + 180) * 60).astype(int) % 21600
    y = np.rint((90 - lat) * 60).astype(int)
    z = dem[y, x].astype(float)
    west, east = dem[y, (x - 1) % 21600], dem[y, x + 1]
    south, north = dem[np.minimum(10800, y + 1), x], dem[np.maximum(0, y - 1), x]
    meters = math.pi * 6371008.8 / 10800
    dx = (east.astype(float) - west) / (2 * meters * np.cos(np.radians(lat)))
    dy = (north.astype(float) - south) / (2 * meters)
    slope = np.degrees(np.arctan(np.hypot(dx, dy)))
    # The smoothed GMT relief includes bathymetry. At the shore or at subpixel
    # sites a negative value cannot be distinguished from a marine sounding.
    shore = coastal != 0
    z[(z == -32768) | (shore & (z < 0))] = np.nan
    invalid = (west == -32768) | (east == -32768) | (south == -32768) | (north == -32768)
    invalid |= shore & ((west < 0) | (east < 0) | (south < 0) | (north < 0))
    slope[invalid | (y == 0) | (y == 10800) | np.isnan(z)] = np.nan
    return z, slope


def coast(water, y, x):
    # Wrap only in longitude. Lakes do not contribute to the marine fringe.
    near = np.zeros_like(x, dtype=bool)
    for dy in (-1, 0, 1):
        row = (y + dy).clip(0, water.shape[0] - 1)
        for dx in (-1, 0, 1):
            if dx or dy:
                near |= water[row, (x + dx) % water.shape[1]] == 2
    return near


class DistrictMeans:
    def __init__(self, size):
        self.size = size
        self.sums = defaultdict(lambda: np.zeros(size))
        self.weights = defaultdict(lambda: np.zeros(size))
        self.zones = np.zeros((size, len(ZONES)))
        self.count = np.zeros(size, dtype=int)

    def add(self, ids, lon, lat, coastal, layers, dem):
        self.count += np.bincount(ids, minlength=self.size)
        area = np.cos(np.radians(lat))

        def accumulate(key, values):
            valid = np.isfinite(values)
            indices, weights = ids[valid], area[valid]
            self.sums[key] += np.bincount(indices, values[valid] * weights, minlength=self.size)
            self.weights[key] += np.bincount(indices, weights, minlength=self.size)

        z, slope = topography(dem, lon, lat, coastal)
        accumulate("mean_elevation_m", z)
        accumulate("mean_slope_deg", slope)
        accumulate("coastal_fraction", coastal)
        for key, layer in layers.items():
            step = 180 / layer.shape[0]
            y = np.minimum(layer.shape[0] - 1, ((90 - lat) / step).astype(int))
            x = ((lon + 180) / step).astype(int) % layer.shape[1]
            values = layer[y, x]
            if key == "zone":
                valid = np.isfinite(values)
                classes = ids[valid].astype(int) * len(ZONES) + values[valid].astype(int)
                self.zones.ravel()[:] += np.bincount(classes, area[valid], minlength=self.zones.size)
            else:
                accumulate(key, values)

    def row(self, i, coverage):
        result = {"admin_id": i, "coverage": coverage}
        for key, sums in self.sums.items():
            weight = self.weights[key][i]
            result[key] = float(f"{sums[i] / weight:.7g}") if weight else None
        zones = self.zones[i]
        result["climate_zone"] = ZONES[zones.argmax()] if zones.any() else None
        return result

def overlaps(rings, grid, water, positive):
    """Require other resource owners at >=90% of dry centers in the outline."""
    samples = set()
    for ring in rings:
        if len(ring) < 3:
            continue
        poly = Polygon(ring)
        w, s, e, n = poly.bounds
        if e - w > 180:
            return False
        x0, y0 = max(0, math.floor((w + 180) / STEP)), max(0, math.floor((90 - n) / STEP))
        x1 = min(grid.shape[1], math.ceil((e + 180) / STEP))
        y1 = min(grid.shape[0], math.ceil((90 - s) / STEP))
        if x1 <= x0 or y1 <= y0:
            continue
        transform = from_origin(x0 * STEP - 180, 90 - y0 * STEP, STEP, STEP)
        mask = rasterize([poly], out_shape=(y1 - y0, x1 - x0), transform=transform)
        y, x = np.nonzero(mask & (water[y0:y1, x0:x1] == 1))
        samples.update(zip(y + y0, x + x0))
    if len(samples) < 4:
        return False
    y, x = np.array(sorted(samples)).T
    area = np.sin((y + .5) * math.pi / grid.shape[0])
    return area[positive[grid[y, x]]].sum() >= .9 * area.sum()


def interior_site(rings, row, source):
    """Only positive legacy records can supply a subpixel fallback location."""
    polygons = [Polygon(ring) for ring in rings if len(ring) >= 3]
    site = Point(*row[2:4])
    if any(p.covers(site) for p in polygons) and land_at(source, site.x, site.y):
        return site
    for polygon in sorted(polygons, key=lambda p: -p.area):
        if polygon.is_valid and polygon.area > 0:
            site = polygon.representative_point()
            if land_at(source, site.x, site.y):
                return site
            # A small island can have a lagoon at its representative point.
            w, s, e, n = polygon.bounds
            scale = (np.arange(8) + .5) / 8
            x, y = np.meshgrid(w + (e - w) * scale, s + (n - s) * scale)
            inside = contains_xy(polygon, x, y)
            for lon, lat in zip(x[inside], y[inside]):
                if land_at(source, lon, lat):
                    return Point(lon, lat)
    return None


def build(world, water_path, dem_path, root):
    registry = json.loads((HISTORY / "admin_id_registry.json").read_bytes())
    legacy = json.loads((HISTORY / "district_resources_1900.json").read_bytes())["districts"]
    resources = {row[0]: row for row in legacy}
    atlas = json.loads(world.read_bytes())["admin"]
    active = {a["admin_id"] for a in atlas}
    if (len(atlas) != len(active) or len(resources) != len(legacy) or not resources.keys() <= active
            or any(registry[a["id"]] != a["admin_id"] for a in atlas)):
        raise ValueError("inconsistent administrative identities")
    del atlas
    grid = read_admin_grid(world)
    water = read_water_grid(water_path)
    if grid.shape != water.shape:
        raise ValueError("expected refined world administration grid")
    is_resource = np.zeros(65536, dtype=bool)
    is_resource[list(resources)] = True
    positive = np.zeros_like(is_resource)
    for i, row in resources.items():
        positive[i] = any(row[4:8])

    layers = {**land_layers(root), **climate(root)}
    with rasterio.open(dem_path) as source:
        if source.shape != (10801, 21601) or not np.allclose(source.xy(0, 0), (-180, 90)):
            raise ValueError("expected 1-minute GMT gridline DEM")
        dem = source.read(1)

    means = DistrictMeans(max(active) + 1)
    for first in range(0, len(grid), 32):
        block = grid[first:first + 32]
        y, x = np.nonzero(is_resource[block] & (water[first:first + 32] == 1))
        if len(x):
            y += first
            lon = (x + .5) * STEP - 180
            lat = 90 - (y + .5) * STEP
            means.add(grid[y, x], lon, lat, coast(water, y, x), layers, dem)

    coverage = {i: "aggregate" for i in active}
    for i in resources:
        coverage[i] = "resource" if positive[i] else "zero_mapped"
    sites = []
    with water_path.open("rb") as source:
        for district in json.loads(world.read_bytes())["admin"]:
            i = district["admin_id"]
            if not is_resource[i] or means.count[i]:
                continue
            rings = district["outlines"]
            if not positive[i]:
                shared = overlaps(rings, grid, water, positive)
                coverage[i] = "zero_overlap" if shared else "zero_unresolved"
                continue
            point = interior_site(rings, resources[i], source)
            if point:
                coverage[i] = "resource_point"
                sites.append((i, point.x, point.y))
            else:
                coverage[i] = "resource_unresolved"
    if sites:
        ids, lon, lat = np.array(sites).T
        # Subpixel samples do not establish a coastal area fraction.
        means.add(ids.astype(int), lon, lat, np.full(len(ids), np.nan), layers, dem)
    print("subpixel sites", len(sites))
    return [means.row(i, coverage[i]) for i in sorted(active)]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--world", type=Path, required=True)
    parser.add_argument("--water", type=Path, required=True)
    parser.add_argument("--dem", type=Path, required=True)
    parser.add_argument("--sources", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=GEO / "district_natural_traits_1900.json")
    args = parser.parse_args()
    rows = build(args.world, args.water, args.dem, args.sources)
    print(Counter(row["coverage"] for row in rows))
    print({key: sum(row[key] is not None for row in rows) for key in rows[0]})
    lines = [json.dumps(row, separators=(",", ":"), allow_nan=False) for row in rows]
    args.output.write_text("[\n" + ",\n".join(lines) + "\n]\n", encoding="utf-8", newline="\n")

"""Build stable administrative IDs in the existing WCM political block."""

import json
import struct
import zlib
from pathlib import Path

import numpy as np
from pyproj import Transformer
from rasterio.features import rasterize
from rasterio.transform import from_bounds
from shapely import make_valid, union_all
from shapely.affinity import translate
from shapely.geometry import Point, Polygon, box, shape
from shapely.strtree import STRtree


DATE = "1900-03-12"
LAND_WINDOW = box(-180, -90, 180, 90)
POLITICAL_BLOCK = "render/polity"
MIXED_ENCODING = "u16le_owner_historical_adm2"
REFINED_ENCODING = "u16le_owner_historical_admin_refined"
REFINEMENT = 4
PRIORITY = {
    "political_unit_fallback": 0,
    "modern_level1_fallback": 1,
    "historical_reference_fallback": 2,
    "historical_level1_fallback": 3,
    "historical_level2": 4,
}


def read(path):
    return json.loads(path.read_bytes())


def polygon_parts(geometry):
    if geometry.geom_type == "Polygon":
        if not geometry.is_empty:
            yield geometry
    elif hasattr(geometry, "geoms"):
        for part in geometry.geoms:
            yield from polygon_parts(part)


def polygonal(geometry):
    return union_all(list(polygon_parts(make_valid(geometry))))


def wrap_ring(points, centre=None):
    ring = np.asarray(points, dtype="float64").copy()
    ring[:, 0] = np.degrees(np.unwrap(np.radians(ring[:, 0])))
    if centre is not None:
        ring[:, 0] += 360 * round((centre - ring[:, 0].mean()) / 360)
    return ring


def geographic_polygons(rings, transform=None):
    parts = []
    for polygon in rings:
        if not polygon or len(polygon[0]) < 4:
            continue
        if transform is not None:
            polygon = [np.column_stack(transform(np.asarray(ring))) for ring in polygon]
        outer = wrap_ring(polygon[0])
        holes = [wrap_ring(ring, outer[:, 0].mean()) for ring in polygon[1:] if len(ring) >= 4]
        geom = polygonal(Polygon(outer, holes))
        if geom.is_empty:
            continue
        west, _, east, _ = geom.bounds
        first = int(np.floor((west + 180) / 360))
        last = int(np.floor((east + 180) / 360))
        for index in range(first, last + 1):
            parts.append(translate(geom, xoff=-360 * index).intersection(LAND_WINDOW))
    return polygonal(union_all(parts))


def region_bounds(geometry):
    west, south, east, north = geometry.bounds
    if east - west > 180 and east > 170 and west < -170:
        points = np.concatenate([np.asarray(part.exterior.xy[0]) for part in polygon_parts(geometry)])
        points = np.unique(points)
        gaps = np.diff(np.r_[points, points[0] + 360])
        gap = int(gaps.argmax())
        if 360 - gaps[gap] < east - west and 360 - gaps[gap] > 0:
            west, east = points[(gap + 1) % len(points)], points[gap]
    return [west, south, east, north]


def map_identity(polity):
    return polity["id"] if polity.get("display_only") else "state:" + polity["id"]


class AdministrativeLayer:
    def __init__(self, world, source_root, previous):
        self.world = world
        self.root = source_root
        self.history = source_root / "historical"
        self.previous = previous
        self.rows = {}
        self.sources = {}
        self.polities = {p["id"]: p for p in world["polities"]}
        self.transform = Transformer.from_crs("EPSG:2154", "EPSG:4326", always_xy=True)
        self.country = self.political_units()
        self.historical_names = {
            row["entity_id"]: row
            for row in read(self.history / "historical_admin1_1900.json")["countries"]
        }
        self.modern_regions()
        self.french_departments()
        for name in ("france_lower_1900", "german_administration_1900",
                     "russian_empire_1897", "britain_historic_counties"):
            self.historical_regions(name)
        self.register()

    def register_source(self, source_id, title, **source):
        self.sources.setdefault(source_id, {"title": title, **source})

    def add(self, stable_id, name, geometry, level, coverage, source_id,
            polity=None, year=None, legal=None, legacy=False):
        if geometry.is_empty:
            return
        if stable_id in self.rows:
            raise ValueError(f"duplicate administrative region {stable_id}")
        source = self.sources[source_id]
        self.rows[stable_id] = (geometry, {
            "id": stable_id, "name": name, "bounds": region_bounds(geometry),
            "outlines": [list(part.exterior.coords) for part in polygon_parts(geometry)],
            "level": level, "coverage": coverage, "legacy_display": legacy,
            "registration": {"polity_id": polity or "", "source_id": source_id,
                             "source_title": source["title"], "source_year": year},
        }, legal)

    def political_units(self):
        source_id = "cshapes_2_0"
        snapshot = read(self.history / "cshapes_1900_snapshot.json")
        self.register_source(source_id, "CShapes 2.0 · 1900-03-12",
                             attribution=snapshot["source"], license="CC BY-NC-SA 4.0")
        units = read(self.history / "political_units_1900.json")["units"]
        shapes = {row["id"]: polygonal(shape(row["geometry"])) for row in snapshot["features"]}
        arabia = read(self.history / "arabia_gulf_geography_1900.json")
        display = read(self.root.parent / "presentation/arabia_political_map_regions_1900.json")
        shapes.update((row["id"], polygonal(shape(row["geometry"]))) for row in arabia["features"])
        def cells(rows):
            return polygonal(union_all([Polygon(row["outer"], row.get("holes", [])) for row in rows]))
        scope = []
        for feature in display["scope_feature_ids"]:
            geometry = shapes[feature]
            partial = display["partial_scope_masks"].get(feature)
            if partial:
                mask = cells(partial)
                scope.append(geometry.intersection(mask))
                shapes[feature] = polygonal(geometry.difference(mask))
            else:
                scope.append(geometry)
                shapes[feature] = Polygon()
        scope = polygonal(union_all(scope))
        polities = {row.get("geometry_feature_id"): row for row in self.polities.values()
                    if not row["id"].startswith("political_map_region:")}
        result = []
        for unit in units:
            feature = unit["geometry_feature_id"]
            polity = polities[feature]
            region = shapes[feature]
            name = polity["name"]
            map_id = map_identity(polity)
            legal = map_id if unit["relationship"] == "independent_state" and not polity.get("display_only") else None
            self.add("political_unit_fallback:" + polity["id"], name, region, 0,
                     "political_unit_fallback", source_id, map_id, 1900, legal)
            if not region.is_empty:
                result.append((region, polity, legal))
        source_id = "arabia_political_map_regions_1900"
        self.register_source(source_id, "Arabia 1900 · approximate historical map",
                             locator=arabia["source"]["source_page"], basis=arabia["source"]["geography_basis"])
        for row in display["political_map_regions"]:
            polity = self.polities[row["id"]]
            region = polygonal(scope.intersection(cells(row["mask_cells"])))
            self.add("political_unit_fallback:" + polity["id"], polity["name"], region, 0,
                     "political_unit_fallback", source_id, map_identity(polity), 1900)
            if not region.is_empty:
                result.append((region, polity, None))
        return result

    def modern_regions(self):
        document = read(self.root / "world_admin1.json")
        source_id = "natural_earth_admin1"
        self.register_source(source_id, document["source"]["dataset"], **document["source"])
        self.register_source("historical_admin1_1900", "WWO 1900 historical level 1 names",
                             geometry="names_only", covered_polities=list(self.historical_names))
        countries = [row[0] for row in self.country]
        tree = STRtree(countries)
        for region in document["regions"]:
            # The repo source stores separate exterior rings for modern reference regions.
            geom = geographic_polygons([[ring] for ring in region["polygons"]])
            if geom.is_empty:
                continue
            stable_id = "modern_admin1_fallback:" + region["id"]
            for index in sorted(tree.query(geom, predicate="intersects"),
                                key=lambda i: (countries[i].area, self.country[i][1]["id"])):
                historic, polity, legal = self.country[index]
                part = polygonal(geom.intersection(historic))
                if part.is_empty or part.area <= 1e-8:
                    continue
                map_id = map_identity(polity)
                catalogue_name = self.historical_names.get(polity["id"], {}).get("units", [])
                self.add(stable_id + ":" + polity["id"], region["name"], part, 1,
                         "modern_level1_fallback", source_id, map_id, legal=legal)
                if region["name_zh"] and region["name_zh"] in catalogue_name:
                    self.rows[stable_id + ":" + polity["id"]][1]["historical_name_reference"] = {
                        "source_id": "historical_admin1_1900", "name": region["name_zh"],
                    }
                geom = polygonal(geom.difference(historic))
            self.add(stable_id, region["name"], geom, 1, "modern_level1_fallback", source_id)

    def french_departments(self):
        identity = read(self.history / "france_administrative_identity_1900.json")
        boundary = read(self.history / "france_department_boundaries_1900.json")
        source = boundary["source"]
        source_id = source["source_id"]
        self.register_source(source_id, source["title"], attribution=source)
        units = {row["id"]: row for row in identity["units"]}
        old_ids = {row["id"] for row in self.world["admin"] if not row.get("admin_id") or row.get("legacy_display")}
        for feature in boundary["features"]:
            unit = units[feature["id"]]
            self.add(unit["id"], unit["historical_name"], self.source_geometry(feature), 1,
                     "historical_level1_fallback", source_id, unit["polity_id"], 1900,
                     unit["polity_id"], legacy=unit["id"] in old_ids)

    def historical_regions(self, name):
        index = read(self.history / (name + "_index.json"))
        identity = read(self.history / (name + "_identity.json"))
        source = index["source"]
        source_id = source["source_id"]
        self.register_source(source_id, source["publisher"], attribution=source)
        units = {row["id"]: row for row in identity["units"]}
        for feature in index["features"]:
            if feature["level"] > 2 or not feature.get("detail_path"):
                continue
            unit = units[feature["id"]]
            level = feature["level"]
            year = feature["observation_year"]
            valid = feature["valid_from"] <= DATE < feature["valid_to"]
            coverage = ("historical_level2" if level == 2 else "historical_level1_fallback") \
                if valid and year == 1900 else "historical_reference_fallback"
            polity = unit["polity_id"]
            registered = polity.removeprefix("state:") in self.polities
            self.add(unit["id"], unit["historical_name"], self.source_geometry(feature), level,
                     coverage, source_id, polity if registered else None, year,
                     polity if registered and valid and year == 1900 else None)

    def source_geometry(self, feature):
        relative = Path(feature["detail_path"].removeprefix("res://data/world_map/historical/"))
        document = read(self.history / relative)
        if (document.get("id") or document.get("administrative_region_id")) != feature["id"]:
            raise ValueError(f"administrative identity differs in {relative}")

        def lon_lat(points):
            return self.transform.transform(points[:, 0] + 648000, points[:, 1] + 6862000)

        return geographic_polygons(document["local_polygons"], lon_lat)

    def register(self):
        registry = dict(self.previous.get("admin_id_registry", {}))
        if not all(type(id) is int and 0 < id <= 65535 for id in registry.values()) \
                or len(set(registry.values())) != len(registry):
            raise ValueError("invalid previous administrative ID registry")
        new_ids = sorted(self.rows.keys() - registry.keys())
        next_id = max(registry.values(), default=0) + 1
        if next_id + len(new_ids) - 1 > 65535:
            raise ValueError("administrative IDs exceed u16 capacity")
        registry.update((region, next_id + offset) for offset, region in enumerate(new_ids))
        ordered = sorted(self.rows.values(), key=lambda row: (
            PRIORITY[row[1]["coverage"]], row[1]["level"], -row[0].area, row[1]["id"],
        ))
        self.parts = []
        self.part_tokens = []
        records = []
        for geometry, row, legal in ordered:
            token = registry[row["id"]]
            row["admin_id"] = token
            for part in polygon_parts(geometry):
                self.parts.append(part)
                self.part_tokens.append(token)
            records.append({"admin_id": token, "region_id": row["id"],
                            "state": {"legal_polity_id": legal}})
        self.tree = STRtree(self.parts)
        legacy = []
        for row in self.world["admin"]:
            if row.get("admin_id") and not row.get("legacy_display"):
                continue
            region = self.rows.get(row["id"])
            if region is None:
                legacy.append(row)
            else:
                # Retain the original vector index and old-display footprint.
                legacy.append({**region[1], "outlines": row["outlines"], "legacy_display": True})
        legacy_keys = {row["id"] for row in legacy}
        self.world["admin"] = legacy + [row for _, row, _ in ordered if row["id"] not in legacy_keys]
        self.world["admin_state"] = sorted(records, key=lambda row: row["admin_id"])
        self.world["admin_id_registry"] = registry
        self.world["administrative_sources"] = self.sources
        self.world["administrative_places"] = self.place_ids()

    def place_ids(self):
        result = {}
        for place in self.world["places"]:
            indexes = self.tree.query(Point(*place["coordinates"]), predicate="covered_by")
            if len(indexes):
                result[place["id"]] = self.part_tokens[int(indexes.max())]
        return result

    def raster(self, tile, subdivision=1):
        width, height = (side * subdivision for side in tile["size"])
        bounds = tile["bounds"]
        indexes = sorted(self.tree.query(box(*bounds), predicate="intersects"))
        if not indexes:
            return np.zeros((height, width), dtype="<u2")
        features = ((self.parts[index], self.part_tokens[index]) for index in indexes)
        return rasterize(features, out_shape=(height, width), transform=from_bounds(*bounds, width, height),
                         dtype="uint16").astype("<u2", copy=False)


def refine_overview(previous, ids):
    """Append exact subcells only where the overview cell has several IDs."""
    height, width, _ = previous.shape
    coarse = ids[::REFINEMENT, ::REFINEMENT]
    changed = np.zeros((height, width), dtype=bool)
    for dy in range(REFINEMENT):
        for dx in range(REFINEMENT):
            changed |= ids[dy::REFINEMENT, dx::REFINEMENT] != coarse
    y, x = changed.nonzero()
    extra_rows = (len(y) * REFINEMENT + width - 1) // width
    if height + extra_rows > 4096:
        raise ValueError("overview administrative subcells exceed the existing texture limit")
    packed = np.zeros((height + extra_rows, width, 4), dtype="<u2")
    packed[:height, :, 0] = previous[:, :, 0].astype("uint16") | (previous[:, :, 1].astype("uint16") << 8)
    packed[:height, :, 1] = coarse
    pointer = np.arange(1, len(y) + 1, dtype="uint32")
    packed[y, x, 2] = pointer & 65535
    packed[y, x, 3] = pointer >> 16
    bottom = packed[height:].reshape(-1, REFINEMENT)[:len(y) * REFINEMENT].reshape(-1, REFINEMENT, REFINEMENT)
    for dy in range(REFINEMENT):
        for dx in range(REFINEMENT):
            bottom[:, dy, dx] = ids[y * REFINEMENT + dy, x * REFINEMENT + dx]
    return packed, extra_rows


def write_tile(source, output, tile, administrative, output_signature):
    """Keep existing render blocks and rewrite only the political channel."""
    header_size = struct.unpack("<I", source.read(4))[0]
    header = json.loads(source.read(header_size))
    start = source.tell()
    blocks = header["blocks"]
    offset, size, metadata = blocks[POLITICAL_BLOCK]
    source.seek(start + offset)
    original = zlib.decompress(source.read(size))
    width, height = tile["size"]
    if metadata is None:
        previous = np.frombuffer(original, dtype="u1").reshape(height, width, 2)
    elif metadata.get("encoding") == MIXED_ENCODING:
        previous = np.frombuffer(original, dtype="<u2").reshape(height, width, 4)[:, :, :2]
    elif metadata.get("encoding") == REFINED_ENCODING:
        pairs = np.frombuffer(original, dtype="<u2").reshape(-1, width, 4)[:height, :, 0]
        previous = np.stack((pairs & 255, pairs >> 8), axis=-1)
    else:
        raise ValueError(f"unsupported political channel in {tile['path']}")
    if tile["level"] == 0:
        if np.any(previous > 255):
            raise ValueError("overview historical display needs its original u8 IDs")
        packed, extra_rows = refine_overview(previous, administrative.raster(tile, REFINEMENT))
        tile["refined_admin_rows"] = extra_rows
        encoding = {"encoding": REFINED_ENCODING, "extra_rows": extra_rows}
    else:
        packed = np.zeros((height, width, 4), dtype="<u2")
        packed[:, :, :2] = previous
        packed[:, :, 2] = administrative.raster(tile)
        encoding = {"encoding": MIXED_ENCODING}
    political = zlib.compress(packed, 3)

    payloads = []
    position = 0
    for name, (offset, size, metadata) in blocks.items():
        if name == POLITICAL_BLOCK:
            block = political
            metadata = encoding
        else:
            source.seek(start + offset)
            block = source.read(size)
        blocks[name] = [position, len(block), metadata]
        payloads.append(block)
        position += len(block)
    header = json.dumps(header, separators=(",", ":")).encode("utf-8")
    output.write(output_signature)
    output.write(struct.pack("<I", len(header)))
    output.write(header)
    for block in payloads:
        output.write(block)

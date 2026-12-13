"""Geometry of the source-only 1900 opening. Run with Python 3.10+ from any directory."""

import json
import math
import sys
import unittest
from collections import defaultdict
from itertools import pairwise
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORLD = ROOT / "data/world_map"
HISTORY = WORLD / "historical"
TRANSPORT = ROOT / "data/alpha/historical_transport_network_1900"
TOOLS = ROOT / "tools/world_map"
sys.path.insert(0, str(TOOLS))
import audit_wave1_c_shipping as sea
sys.path.pop(0)

DATE = "1900-01-01"
GAPS = {
    "river:congo:0": "impassable",
    "river:ganges_brahmaputra:2": "unrefined",
    "river:nile:1": "unrefined",
    "river:chao_phraya_mekong:1": "unrefined",
}


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def check_point(point, name):
    if not (isinstance(point, (list, tuple)) and len(point) == 2
            and all(type(v) in (int, float) and math.isfinite(v) for v in point)
            and abs(point[0]) <= 180 and abs(point[1]) <= 90 and any(point)):
        raise AssertionError(f"{name}: invalid longitude/latitude {point!r}")
    return point


def path_length(key, path, max_leg):
    for point in path:
        check_point(point, key)
    length = 0
    for a, b in pairwise(path):
        km = sea.distance_km(a, b)
        if not 0.001 < km <= max_leg:
            raise AssertionError(f"{key}: {a} to {b} is {km:.3f} km")
        length += km
    return length


def reachable(graph, start):
    stack, seen = [start], set()
    while stack:
        here = stack.pop()
        if here not in seen:
            seen.add(here)
            stack.extend(graph.get(here, set()) - seen)
    return seen


class Opening:
    """Resolve active City and Port points in transport/historical.rs load order.

    Use one domestic access per land component. Area and handling links
    contribute to connectivity only, never to rendered route distances.
    """

    def __init__(self, table, geometry):
        self.positions = {}
        self.cities = {}
        self.points = {}
        self.piers = {}
        self.owner = {}
        self.aliases = {}
        self.edges = defaultdict(set)
        self.reaches = {}
        self.land = defaultdict(set)
        capitals = set()
        for name, source, point in read(TRANSPORT / "gateway_positions.json")["positions"]:
            slug = sea.key(name)
            if slug in self.positions:
                raise AssertionError(f"Duplicate gateway {name}")
            self.positions[slug] = check_point(point, source)
        self.detailed()
        areas = geometry["area_reference_points"]
        for row in read(HISTORY / "political_units_1900.json")["units"]:
            unit, cap = row["id"], row["capital"]
            xy = [cap["lon"], cap["lat"]]
            area = "area:" + unit
            if areas[area] != xy:
                raise AssertionError(f"{area}: stale display reference")
            self.points[area] = areas[area]
            if row["valid_from"] <= DATE <= row["valid_to"]:
                capitals.add(self.city(unit, cap["name"], xy))

        external = []
        for unit, *_, names in table["domestic_rows"]:
            for name in names:
                if name.endswith(" (external gateway)"):
                    external.append((unit, sea.key(name.removesuffix(" (external gateway)"))))
                else:
                    self.city(unit, name)
        for _, a, b, u, v, *_ in table["maritime_rows"]:
            self.link(self.pier(self.city(u, a)), self.pier(self.city(v, b)))
        self.extensions()
        self.rivers(table["river_rows"])
        for file in ("international_rail.json", "named_rail.json"):
            for row in read(TRANSPORT / file):
                if row["opened_on"] <= DATE and row["profile"]["capacity_units"] > 0:
                    ends = [self.city(row[s + "_entity_id"], row[s + "_city"], row.get(s + "_point"))
                            for s in ("origin", "destination")]
                    self.land_link(*ends)

        visited = set()
        for node in sorted(self.owner, key=lambda n: (n not in capitals, n)):
            unit = self.owner[node]
            if node not in visited and "area:" + unit in areas:
                self.link("area:" + unit, node)
                visited.update(reachable(self.land, node))
        for unit, slug in external:
            matches = [node for (_, key), node in self.cities.items() if key == slug]
            hub = matches[0] if len(matches) == 1 else self.city("external", slug)
            self.link("area:" + unit, hub)
        for row in table["domestic_rows"]:
            unit = row[0]
            base = {"continental_dense": 120, "national_dense": 90, "developing_trunk": 60}
            access = (base.get(row[7], 24) + row[5]) // 2
            if (len(self.edges["area:" + unit]) > access
                    or sum(self.owner[node] == unit for node in self.piers) > row[5]):
                raise AssertionError(f"{unit}: capacity may prune a station, replay exact access allocation")
        self.map_identities()
        for terminal, city in self.transfers.items():
            self.points.setdefault(terminal, self.points[city])

    def link(self, a, b):
        self.edges[a].add(b)
        self.edges[b].add(a)

    def land_link(self, a, b):
        self.link(a, b)
        if self.owner[a] == self.owner[b]:
            self.land[a].add(b)
            self.land[b].add(a)

    def city(self, unit, name, point=None):
        slug = sea.key(name)
        node = self.cities.setdefault((unit, slug), f"hub:{unit}:{slug}")
        self.owner[node] = unit
        if point is None:
            point = self.positions.get(slug)
        if point is not None:
            self.points.setdefault(node, point)
        return node

    def pier(self, city, river=False):
        if not river and city in self.piers:
            return self.piers[city]
        node = ("landing:" if river else "water:") + city.split(":", 1)[1]
        if not river:
            self.piers[city] = node
        self.transfers[node] = city
        self.link(city, node)
        return node

    def detailed(self):
        parents = {"british_empire": "british_isles_1900", "japanese_empire": "empire_of_japan",
                   "united_states": "united_states_1900", "argentine_republic": "argentina_1900",
                   "country_bel": "kingdom_of_belgium", "austro_hungarian_empire": "austria_hungary"}
        for city in read(WORLD / "cities.json")["cities"]:
            name, parent = city["id"], city["parent_country_id"]
            unit = {"kolkata": "cshapes_gw_750", "alexandria": "khedivate_of_egypt"}.get(
                name, parents.get(parent, parent))
            self.cities[unit, sea.key(name)] = "place:" + name
            self.city(unit, name, city["lon_lat"])
        for mode in ("road", "rail"):
            for row in read(WORLD / f"{mode}_segments.json")["segments"]:
                if not row.get("catalogue_only"):
                    self.land_link("place:" + row["from_city_id"], "place:" + row["to_city_id"])
        self.ports = {row["id"]: row for row in read(WORLD / "ports.json")["ports"]}
        self.transfers = {}
        for name, port in self.ports.items():
            if not port.get("catalogue_only"):
                city, node = "place:" + port["city_id"], "place:" + name
                self.link(city, node)
                self.piers[city] = node
                self.points[node] = port["lon_lat"]

    def extensions(self):
        for route in read(WORLD / "shipping_routes.json")["routes"]:
            if route.get("naval_extension") and route["capacity_units"] > 0:
                ends = []
                for side in ("from", "to"):
                    port = self.ports[route[side + "_port_id"]]
                    node = port["transport_node_id"]
                    if node not in self.piers.values():
                        city = self.city(port["market_unit"], port["name"], port["lon_lat"])
                        if self.pier(city) != node:
                            raise AssertionError(node)
                    ends.append(node)
                self.link(*ends)
            elif not route.get("catalogue_only"):
                self.link("place:" + route["from_port_id"], "place:" + route["to_port_id"])

    def rivers(self, rows):
        bindings = {(c, name): u for c, name, u, _ in read(TRANSPORT / "river_hub_bindings.json")["bindings"]}
        for corridor, units, names, *_ in rows:
            stops = []
            for name in names:
                if name.endswith((" delta", " frontier")):
                    stops.append(None)
                    continue
                unit = bindings.get((corridor, name))
                if not unit:
                    candidates = [u for u in units if len(units) == 1 or (u, sea.key(name)) in self.cities]
                    unit, = candidates
                stops.append(self.city(unit, name))
            for index, (a, b) in enumerate(pairwise(stops)):
                if a and b and (corridor, names[index]) != ("river:congo", "Stanley Pool"):
                    ends = self.pier(a, True), self.pier(b, True)
                    self.reaches[f"{corridor}:{index}"] = ends
                    self.link(*ends)

    def map_identities(self):
        for place, name, _, xy, kind, _, _, unit in read(TRANSPORT / "map_identities.json")["places"]:
            if kind != "place" or place in self.owner:
                continue
            keys = {sea.key(name), sea.key(place.removeprefix("place:"))}
            matches = [node for (u, key), node in self.cities.items() if key in keys and
                       (sea.distance_km(xy, self.points[node]) <= 20 if node in self.points else unit == u)]
            if len(matches) == 1:
                self.aliases[place] = matches[0]
                self.points.setdefault(matches[0], xy)

    def market_stops(self):
        """The 151 aggregate stops and distinct census centers, without reweighting residents."""
        folder = ROOT / "data/historical_population_1900"
        manifest = read(folder / "runtime-manifest.json")
        version = manifest["current_version"]
        groups = {}
        while version:
            snapshot = read(folder / manifest["versions"][str(version)]["opening"])
            for group in snapshot["groups"]:
                groups.setdefault(group["unit_id"], group)
            version = snapshot.get("inherits")
        roots = read(HISTORY / "major_economy_polity_crosswalk_1900.json")["census_roots"]
        members, owner, candidates = {}, {}, defaultdict(set)
        for root, group in groups.items():
            mapping = {part: unit for unit, part in roots.get(root, {}).items()}
            for leaf in group.get("units", []):
                key = leaf["unit_id"]
                owner[key] = mapping.get(key, root)
                for place in leaf.get("place_ids", []):
                    candidates[key].add(self.aliases.get(place, place))
                if "statistical_parent" in leaf:
                    members[leaf["statistical_parent"], sea.key(leaf["name"])] = key
        sites = read(TRANSPORT / "residence_sites.json")
        for old, name, _ in sites["sites"]:
            key = members.get((old, sea.key(name)), sites["partition_successors"].get(old, old))
            candidates[key].add(self.cities[owner[key], sea.key(name)])
        stops = {n for n in self.edges if n.startswith("area:")}
        for key, places in candidates.items():
            node = min(places, key=lambda p: (p not in self.edges, p not in self.owner, p))
            if node in self.owner:
                if self.owner[node] != owner[key]:
                    raise AssertionError(f"{key}: foreign station {node}")
                stops.add(node)
        return stops


class Coast:
    """Coarse, offline continental crossing screen using the shipping audit's land layer."""

    def __init__(self):
        self.bands = defaultdict(list)
        for feature in read(WORLD / "world_coastlines.json")["features"]:
            for polygon in feature["polygons"]:
                for ring in [polygon["outer"], *polygon["holes"]]:
                    for (x, y), (u, v) in pairwise(ring):
                        if v == y:
                            continue
                        for band in range(math.floor(min(y, v)), math.ceil(max(y, v))):
                            self.bands[band].append((x, y, u, v))

    def land(self, lon, lat):
        # The country polygons share boundary segments. Their crossings cancel in pairs.
        return sum((y > lat) != (v > lat) and lon < x + (lat - y) * (u - x) / (v - y)
                   for x, y, u, v in self.bands[math.floor(lat)]) % 2

    def crossings(self, path):
        run = 0
        for a, b in pairwise(path):
            dx = (b[0] - a[0] + 180) % 360 - 180
            km = sea.distance_km(a, b)
            steps = math.ceil(km / 8)
            for i in range(steps):
                fraction = (i + 0.5) / steps
                x = (a[0] + fraction * dx + 180) % 360 - 180
                y = a[1] + fraction * (b[1] - a[1])
                # The coarse polygons close narrow waterways. Limit exemptions to
                # the canal / river approach and require ordered channel points below.
                channel = (32.2 < x < 34.1 and 27.4 < y < 31.4
                           or 9.05 < x < 10.25 and 53.85 < y < 54.46
                           or -73.7 < x < -70.5 and 45.4 < y < 47.1)
                if self.land(x, y) and not channel and min(
                        sea.distance_km((x, y), end) for end in (path[0], path[-1])) > 60:
                    if run == 0:
                        start = x, y
                    run += km / steps
                elif run:
                    yield run, start
                    run = 0
        if run:
            yield run, start


class TransportGeometryTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.table = read(TRANSPORT / "transport_compact.json")
        cls.geometry = read(TRANSPORT / "network_geometry.json")
        cls.net = Opening(cls.table, cls.geometry)
        cls.shipping = read(TOOLS / "wave1_c_shipping_audit_data.json")
        cls.coords = sea.coordinates(ROOT)

    def test_active_points_and_market_connectivity(self):
        graph = self.net.edges
        self.assertEqual(len(self.table["domestic_rows"]), 151)
        self.assertEqual(len(self.geometry["area_reference_points"]), 151)
        self.assertEqual(len(graph), 848)
        self.assertEqual(graph.keys(), self.net.points.keys())
        for node, xy in self.net.points.items():
            check_point(xy, node)
        markets = self.net.market_stops()
        self.assertEqual(len(markets), 230)
        self.assertLessEqual(markets, graph.keys())
        self.assertEqual(markets - reachable(graph, min(markets)), set())

    def test_rail(self):
        rows = read(TRANSPORT / "named_rail.json")
        via = self.geometry["rail_via"]
        self.assertEqual(len(rows), 245)
        self.assertEqual(len(via), len(rows))
        self.assertEqual(set(via), {row["id"] for row in rows})
        shared = {}
        for row in rows:
            key = row["id"]
            with self.subTest(rail=key):
                ends = []
                for side in ("origin", "destination"):
                    place = row[side + "_entity_id"], sea.key(row[side + "_city"])
                    xy = check_point(row[side + "_point"], key)
                    self.assertEqual(xy, shared.setdefault(place, xy), place)
                    # Settlement and railhead may differ within the loader's identity radius.
                    self.assertLessEqual(sea.distance_km(xy, self.net.points[self.net.cities[place]]), 20)
                    ends.append(xy)
                self.assertTrue(via[key])
                a, b = ends
                km = path_length(key, [a, *via[key], b], 350)
                self.assertGreater(sea.distance_km(a, b), 0)
                self.assertLessEqual(km, min(1500, 2 * sea.distance_km(a, b)))
                self.assertLess(km * 60 / row["profile"]["travel_minutes"], 80)

    def test_river(self):
        rows = self.table["river_rows"]
        self.assertEqual(len(rows), 16)
        self.assertEqual(self.geometry["river_gaps"], GAPS)
        via = self.geometry["river_via"]
        self.assertEqual(len(via), 33)
        self.assertEqual(via.keys(), self.net.reaches.keys())
        self.assertTrue(via.keys().isdisjoint(GAPS))
        for corridor, _, names, *_ in rows:
            with self.subTest(river=corridor):
                previous = None
                for i in range(len(names) - 1):
                    key = f"{corridor}:{i}"
                    if key in GAPS:
                        previous = None
                        continue
                    origin, destination = self.net.reaches[key]
                    if previous is not None:
                        self.assertEqual(previous, origin)
                    previous = destination
                    a, b = self.net.points[origin], self.net.points[destination]
                    self.assertTrue(via[key], key)
                    km = path_length(key, [a, *via[key], b], 160)
                    # Chicago to Detroit rounds Michigan through the Straits of Mackinac.
                    ratio = 3 if key == "river:great_lakes_st_lawrence:0" else 2
                    self.assertLessEqual(km, min(2200, ratio * sea.distance_km(a, b)), key)

    def test_shipping(self):
        rows, routes = self.table["maritime_rows"], self.shipping["routes"]
        approaches = self.shipping["port_approaches"]
        self.assertEqual(len(rows), 172)
        self.assertEqual(len(routes), len(rows))
        self.assertEqual(routes.keys(), {r[0] for r in rows})
        coast = Coast()
        crossings = set()
        for raw in rows:
            key, a, b, *_ = raw
            with self.subTest(sea=key):
                route = routes[key]
                row = dict(zip(self.table["maritime_field_order"], raw, strict=True))
                start = route.get("origin_approach", approaches.get(a, []))
                end = route.get("destination_approach", approaches.get(b, []))
                # Check the raw joins before route_path drops consecutive duplicates.
                path = [self.coords[sea.key(a)][0], *start, *route["via"], *reversed(end),
                        self.coords[sea.key(b)][0]]
                self.assertTrue(route["via"])
                path_length(key, path, 3000)
                self.assertEqual(path, sea.route_path(row, self.coords, self.shipping))
                chunks = sea.split_dateline(path)
                if len(chunks) > 1:
                    crossings.add(key)
                    self.assertEqual(len(chunks), 2)
                    self.assertEqual(chunks[0][-1][1], chunks[1][0][1])
                    self.assertEqual(chunks[0][-1][0], -chunks[1][0][0])
                for chunk in chunks:
                    path_length(key, chunk, 3000)
                    self.assertTrue(all(abs(p[0] - q[0]) <= 180 for p, q in pairwise(chunk)))
                for km, xy in coast.crossings(path):
                    self.assertLess(km, 60, f"{key}: {km:.0f} km of apparent land near {xy}")
        self.assertEqual(crossings, {"sea:023", "sea:047", "sea:048", "sea:142"})

    def test_passages_in_sailing_order(self):
        def through(ids, radius, *points):
            for number in ids:
                row = self.table["maritime_rows"][number - 1]
                key = f"sea:{number:03d}"
                self.assertEqual(row[0], key)
                path = iter(sea.route_path(dict(zip(self.table["maritime_field_order"], row)),
                                           self.coords, self.shipping))
                for point in points:
                    self.assertTrue(any(sea.distance_km(xy, point) < radius for xy in path),
                                    f"{key}: missed or reversed passage near {point}")

        suez = [(32.32, 30.91), (32.31, 30.57), (32.48, 30.27), (32.56, 29.98), (33.3, 28.4)]
        through([9, 10, 11, 18, 41, 42, 58, 110], 8, *suez, (43.3, 12.6))
        through([113], 8, *reversed(suez))
        through([9, 10, 11], 20, (-10.2, 43.5), (-5.5, 35.95), (10.5, 37.76), (12.24, 36.89))
        through([9, 42], 40, (80.7, 5.5), (82.25, 6.2))
        through([43], 35, (96, 6))
        through([125], 35, (95.43, 6.22), (96.65, 5.85))
        through([43, 125], 25, (99.7, 3.7), (101.9, 2), (103.6, 1.15))
        through([56], 100, (18.5, -36.2), (22, -37))
        through([98], 25, (18.37, -34.54), (20, -35.2))
        # The Liverpool service used Magellan, with no crossing at the Panama isthmus.
        through([57], 14, (-69.57, -52.46), (-70.5, -52.79), (-71.29, -53.95), (-72.46, -53.56))
        through([12], 25, (-66.1, 49.34), (-69.64, 47.91), (-71.24, 46.79))
        through([59], 10, (9.14, 53.89), (9.65, 54.3), (10.14, 54.37))
        through([49], 24, (122.1, 21.58), (116.4, 8.33), (142.44, -10.57))


if __name__ == "__main__":
    unittest.main(verbosity=2)

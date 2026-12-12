"""Audit the 1900 source-only opening. Run with Python 3.10+ from any directory.

Only the JSON report under docs/ is written. Network and population rules mirror
transport/historical, formal_population/opening and MarketBook::open with no
optional map atlas. No save, executable or build directory is needed.
"""
from __future__ import annotations

import json
import math
import re
import sys
from collections import Counter, defaultdict, deque
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REPORT = ROOT / "docs/market_graph_and_resource_audit.json"
TRANSPORT = "alpha/historical_transport_network_1900/"
HISTORY = "world_map/historical/"
POPULATION = "historical_population_1900/"
DATE = "1900-01-01"
TOTAL = 1_595_074_246
MINERALS = ("coal", "iron_ore", "copper_ore", "crude_petroleum")
GOODS = (*MINERALS, "raw_cotton")
TRANSPORT_FIELDS = {
    "domestic": "entity_id rail_route_km rail_lower_km rail_upper_km waterway_km port_capacity_index "
                "merchant_shipping_index network_class confidence_bp gateway_ports",
    "maritime": "corridor_id origin_port destination_port origin_entity_id destination_entity_id "
                "duration_days capacity_index mode confidence_bp",
    "river": "corridor_id entity_ids hubs capacity_index seasonality_bp",
}
COUNTRY_FIELDS = """rank entity_id primary_iso3 population_value population_lower population_upper
population_confidence_bp gdp_pc_value gdp_pc_lower gdp_pc_upper gdp_confidence_bp
urban_value_bp urban_lower_bp urban_upper_bp urban_confidence_bp agriculture_capacity_index
industrial_capacity_index steel_output_tonnes energy_coal_equivalent_tonnes coal_index
iron_ore_index copper_index petroleum_index timber_index production_confidence_bp rail_route_km
rail_lower_km rail_upper_km waterway_km port_capacity_index merchant_shipping_index
infrastructure_confidence_bp household_budget_template_id overall_confidence_bp
formal_simulation_allowed major_ports""".split()
DISTRICT_FIELDS = "admin_id market_polity longitude latitude cropland_km2 forest_km2 pasture_km2 coastal_km".split()
GOOD_TEXT = set("commodity_id name_zh category trade_class unit_name_zh historical_note".split())
GOOD_NUMBERS = set("""unit_mass_kg base_price_centimes base_daily_units_per_million income_elasticity_bp
spoilage_bp_per_day target_stock_days international_liquidity_units storage_priority""".split())


def read(path):
    return json.loads((ROOT / "data" / path).read_text(encoding="utf-8"))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def number(value):
    return type(value) in (int, float) and math.isfinite(value)


def index(rows, field):
    result = {}
    for row in rows:
        key = row[field]
        require(key and key not in result, f"Missing or duplicate {field}: {key!r}")
        result[key] = row
    return result


def validate(countries, accounts, political, catalogue, resources, registry):
    """Reconcile every country independently so compensating errors cannot cancel."""
    require(countries["schema_id"] == "historical_world_economy_1900_compact_country_table_v1"
            and countries["field_order"] == COUNTRY_FIELDS, "Unexpected country schema")
    require(political["schema_version"] == 1 and political["unit_count"] == 151, "Political roster schema")
    polities = index(political["units"], "id")
    totals = {}
    for row in countries["rows"]:
        require(len(row) == len(COUNTRY_FIELDS), "Country row width")
        require(all(type(n) is int for n in [row[0], *row[3:32], row[33]])
                and all(isinstance(row[i], str) and row[i].strip() for i in (1, 2, 32))
                and type(row[34]) is bool and isinstance(row[35], list)
                and all(isinstance(p, str) and p.strip() for p in row[35]), f"Country types: {row[1]}")
        require(row[1] in polities and row[1] not in totals and row[3] > 0, f"Country: {row[1]}")
        totals[row[1]] = row[3]
    require(len(totals) == 151 and totals.keys() == polities.keys(), "Political/economic roster mismatch")
    require(sum(totals.values()) == TOTAL, "Country population total")
    units = index(accounts["research_units"], "unit_id")
    allocations = countries["population_allocations"]
    require(len(units) == 160 and allocations.keys() <= units.keys(), "Research unit mismatch")
    counted = Counter()
    for key, unit in units.items():
        people = unit["population_value"]
        require(type(people) is int and people > 0, f"Population: {key}")
        if key in allocations:
            shares = allocations[key]
            require(all(type(n) is int and n >= 0 for n in shares.values())
                    and sum(shares.values()) == people, f"Population allocation: {key}")
            counted.update(shares)
        else:
            require(len(unit["candidate_polity_ids"]) == 1, f"Unresolved research unit: {key}")
            counted[unit["candidate_polity_ids"][0]] += people
    require(dict(counted) == totals, "Research allocations differ from country populations")

    require(catalogue["schema_id"] == "alpha_commodity_market_1900_v1"
            and catalogue["config_version"] == 1, "Commodity schema")
    goods = index(catalogue["commodities"], "commodity_id")
    require(len(goods) == 67 and set(GOODS) <= goods.keys(), "Commodity roster")
    for key, row in goods.items():
        require(row.keys() == GOOD_TEXT | GOOD_NUMBERS
                and all(isinstance(row[k], str) and row[k].strip() for k in GOOD_TEXT)
                and all(number(row[k]) for k in GOOD_NUMBERS), f"Commodity fields: {key}")
    for recipe in catalogue["recipes"]:
        for item in recipe["inputs"] + recipe["outputs"]:
            require(item["commodity_id"] in goods, f"Unknown recipe commodity: {recipe['recipe_id']}")

    require(resources["date"] == DATE and resources["district_columns"] == DISTRICT_FIELDS
            and not resources["strategic_calibration"]["market_aliases"], "District schema or alias")
    ids = set(registry.values())
    districts = {}
    for row in resources["districts"]:
        require(len(row) == len(DISTRICT_FIELDS), "District row width")
        i, unit, lon, lat, *areas = row
        require(type(i) is int and i in ids and i not in districts, f"Unknown or duplicate district: {i}")
        require(unit in totals, f"Empty or unknown market_polity: {i}")
        require(all(number(v) for v in row[2:]) and abs(lon) <= 180 and abs(lat) <= 90
                and min(areas) >= 0, f"District geography: {i}")
        districts[i] = row
    require(len(districts) == 8722 and {r[1] for r in districts.values()} == totals.keys(),
            "District count or polity coverage")
    return totals, polities, goods, districts


def slug(name):
    key = re.sub(r"[\W_]+", "_", name.lower()).strip("_")
    return {"saint_petersburg_petrograd": "st_petersburg", "saint_petersburg": "st_petersburg",
            "constantinople": "istanbul", "calcutta": "kolkata", "canton": "guangzhou",
            "nanking": "nanjing", "hankow": "hankou", "christiania": "oslo",
            "saint_louis": "st_louis"}.get(key, key)


def haversine(a, b):
    lon, lat = map(math.radians, a)
    x, y = map(math.radians, b)
    return math.sin((lat - y) / 2)**2 + math.cos(lat) * math.cos(y) * math.sin((lon - x) / 2)**2


class Network:
    """Physical stops, including non-market junctions. Segments are bidirectional."""

    def __init__(self):
        self.cities = {}
        self.owner = {}
        self.points = {}
        self.piers = {}
        self.aliases = {}
        self.edges = set()
        self.positions = {slug(name): xy for name, _, xy in read(TRANSPORT + "gateway_positions.json")["positions"]}

    def city(self, unit, name, point=None):
        key = slug(name)
        node = self.cities.setdefault((unit, key), f"hub:{unit}:{key}")
        self.owner[node] = unit
        if point or key in self.positions:
            self.points.setdefault(node, point or self.positions[key])
        return node

    def link(self, mode, a, b):
        require(a != b, f"Loop at {a}")
        self.edges.add((mode, *sorted((a, b))))

    def pier(self, city, river=False):
        if not river and city in self.piers:
            return self.piers[city]
        node = ("landing:" if river else "water:") + city.split(":", 1)[1]
        if not river:
            self.piers[city] = node
        self.link("transfer", city, node)
        return node

    def detailed(self, polities):
        parents = {"british_empire": "british_isles_1900", "japanese_empire": "empire_of_japan",
                   "united_states": "united_states_1900", "argentine_republic": "argentina_1900",
                   "country_bel": "kingdom_of_belgium", "austro_hungarian_empire": "austria_hungary"}
        for row in read("world_map/cities.json")["cities"]:
            name, parent = row["id"], row["parent_country_id"]
            unit = {"kolkata": "cshapes_gw_750", "alexandria": "khedivate_of_egypt"}.get(
                name, parents.get(parent, parent))
            require(unit in polities, f"Unknown city jurisdiction: {name}")
            self.cities[unit, slug(name)] = "place:" + name
            self.city(unit, name, row["lon_lat"])
        ports = index(read("world_map/ports.json")["ports"], "id")
        for key, port in ports.items():
            if not port.get("catalogue_only"):
                city = "place:" + port["city_id"]
                require(city in self.owner, f"Unknown port city: {city}")
                self.piers[city] = "place:" + key
                self.link("transfer", city, self.piers[city])
        for mode in ("road", "rail"):
            for row in read(f"world_map/{mode}_segments.json")["segments"]:
                if not row.get("catalogue_only"):
                    a, b = ("place:" + row[k + "_city_id"] for k in ("from", "to"))
                    require(a in self.owner and b in self.owner, f"Unknown {mode} endpoint")
                    self.link(mode, a, b)
        routes = read("world_map/shipping_routes.json")["routes"]
        for r in routes:
            if not r.get("catalogue_only"):
                a, b = ("place:" + r[k + "_port_id"] for k in ("from", "to"))
                require({a, b} <= set(self.piers.values()), f"Unknown port: {r['id']}")
                self.link("sea", a, b)
        return ports, routes

    def rivers(self, rows):
        bindings = {(c, name): unit for c, name, unit, _ in
                    read(TRANSPORT + "river_hub_bindings.json")["bindings"]}
        for corridor, units, names, capacity, _ in rows:
            require(capacity > 0, f"River capacity: {corridor}")
            stops = []
            for name in names:
                if name.endswith((" delta", " frontier")):
                    stops.append(None)
                    continue
                unit = bindings.get((corridor, name))
                if not unit:
                    matches = [u for u in units if len(units) == 1 or (u, slug(name)) in self.cities]
                    unit = matches[0] if len(matches) == 1 else corridor
                require(unit in units or unit == corridor, f"River binding: {name}")
                stops.append(self.city(unit, name))
            for name, a, b in zip(names, stops, stops[1:]):
                if a and b and (corridor, name) != ("river:congo", "Stanley Pool"):
                    self.link("river", self.pier(a, True), self.pier(b, True))

    def domestic(self, stats, capitals, external):
        # One current access per domestic land component, capital first.
        land = defaultdict(set)
        for mode, a, b in self.edges:
            if mode in ("rail", "road") and self.owner[a] == self.owner[b]:
                land[a].add(b)
                land[b].add(a)
        access = defaultdict(list)
        seen = set()
        for node in sorted(self.owner, key=lambda n: (n not in capitals, n)):
            unit = self.owner[node]
            if unit in stats and node not in seen:
                access[unit].append(node)
                seen.update(distances(land, node))
        for unit, name in external:
            matches = [v for (_, key), v in self.cities.items() if key == slug(name)]
            access[unit].append(matches[0] if len(matches) == 1 else self.city("external", name))
        # Equal national shares go to sorted segment IDs. Omit zero-capacity legs.
        base = {"continental_dense": 120, "national_dense": 90, "developing_trunk": 60}
        for unit, hubs in access.items():
            row = stats[unit]
            capacity = max(1, (base.get(row[7], 24) + row[5]) // 2)
            for hub in sorted(hubs)[:capacity]:
                self.link("domestic", "area:" + unit, hub)
        transfers = defaultdict(list)
        for city, pier in self.piers.items():
            if self.owner[city] in stats:
                transfers[self.owner[city]].append((pier, city))
        for unit, legs in transfers.items():
            for pier, city in sorted(legs)[stats[unit][5]:]:
                self.edges.remove(("transfer", *sorted((city, pier))))

    def load(self, polities):
        ports, routes = self.detailed(polities)
        capitals = set()
        for unit, polity in sorted(polities.items()):
            if polity["valid_from"] <= DATE <= polity["valid_to"] and polity.get("capital"):
                cap = polity["capital"]
                capitals.add(self.city(unit, cap["name"], [cap["lon"], cap["lat"]]))
        table = read(TRANSPORT + "transport_compact.json")
        require(table["schema_id"] == "historical_transport_network_1900_compact_tables_v1",
                "Transport schema")
        for kind, fields in TRANSPORT_FIELDS.items():
            columns = fields.split()
            rows = table[kind + "_rows"]
            require(table[kind + "_field_order"] == columns and all(len(r) == len(columns) for r in rows),
                    f"Transport columns: {kind}")
        require(all(set(row[1]) <= polities.keys() for row in table["river_rows"]), "River polity")
        stats = index(table["domestic_rows"], 0)
        require(stats.keys() <= polities.keys(), "Domestic transport polity")
        external = []
        for unit, row in stats.items():
            for name in row[-1]:
                if name.endswith(" (external gateway)"):
                    external.append((unit, name.removesuffix(" (external gateway)")))
                else:
                    self.city(unit, name)
        for key, a, b, u, v, days, capacity, mode, _ in table["maritime_rows"]:
            require(u in polities and v in polities and mode == "steamship" and min(days, capacity) > 0,
                    f"Sea corridor: {key}")
            self.link("sea", self.pier(self.city(u, a)), self.pier(self.city(v, b)))
        for row in routes:
            if row.get("naval_extension") and row["capacity_units"] > 0:
                ends = []
                for key in (row["from_port_id"], row["to_port_id"]):
                    port = ports[key]
                    pier = port["transport_node_id"]
                    if pier not in self.piers.values():
                        require(self.pier(self.city(port["market_unit"], port["name"], port["lon_lat"])) == pier,
                                f"Port binding: {key}")
                    ends.append(pier)
                self.link("sea", *ends)
        self.rivers(table["river_rows"])
        for path in ("international_rail.json", "named_rail.json"):
            for row in read(TRANSPORT + path):
                if row["opened_on"] <= DATE and row["profile"]["capacity_units"] > 0:
                    ends = []
                    for side in ("origin", "destination"):
                        unit = row[side + "_entity_id"]
                        require(unit in polities, f"Rail polity: {unit}")
                        ends.append(self.city(unit, row[side + "_city"], row.get(side + "_point")))
                    self.link("rail", *ends)
        self.domestic(stats, capitals, external)
        for place, name, _, xy, kind, _, _, unit in read(TRANSPORT + "map_identities.json")["places"]:
            if kind != "place" or place in self.owner:
                continue
            keys = {slug(name), slug(place.removeprefix("place:"))}
            matches = [node for (u, key), node in self.cities.items() if key in keys and
                       (haversine(xy, self.points[node]) <= math.sin(20 / 12742)**2
                        if node in self.points else unit == u)]
            if len(matches) == 1:
                self.aliases[place] = matches[0]
                self.points.setdefault(matches[0], xy)
        return self


def distances(graph, start, stops=()):
    """BFS, optionally stopping at the first other market along each route."""
    hops = {start: 0}
    queue = deque([start])
    while queue:
        here = queue.popleft()
        for there in graph.get(here, ()):
            if there not in hops:
                hops[there] = hops[here] + 1
                if there not in stops:
                    queue.append(there)
    return hops


def apportion(total, weights):
    denominator = sum(weights)
    parts = [divmod(total * w, denominator) for w in weights]
    counts = [n for n, _ in parts]
    for i in sorted(range(len(parts)), key=lambda i: -parts[i][1])[:total - sum(counts)]:
        counts[i] += 1
    return counts


def census(totals):
    manifest = read(POPULATION + "runtime-manifest.json")
    version = manifest["current_version"]
    groups = {}
    # Walk backwards. Each newer group replaces its predecessor as a whole.
    while version:
        snapshot = read(POPULATION + manifest["versions"][str(version)]["opening"])
        require(snapshot["version"] == version and 0 <= snapshot.get("inherits", 0) < version,
                f"Invalid opening inheritance: {version}")
        for key, group in index(snapshot["groups"], "unit_id").items():
            groups.setdefault(key, group)
        version = snapshot.get("inherits")
    crosswalk = read(HISTORY + "major_economy_polity_crosswalk_1900.json")
    require(not crosswalk["records"], "Expected one economic unit per polity")
    leaves, residuals = {}, {}
    by_unit = defaultdict(list)
    for root, group in groups.items():
        mapped = {part: unit for unit, part in crosswalk["census_roots"].get(root, {}).items()}
        residuals[root] = group.get("research_unlocated_balance", group.get("legacy_unlocated_balance", 0))
        for leaf in group.get("units", []):
            key = leaf["unit_id"]
            unit = mapped.get(key, root)
            require(unit in totals and key not in leaves and key not in totals
                    and type(leaf["population_value"]) is int and leaf["population_value"] > 0,
                    f"Census binding: {key}")
            leaves[key] = (unit, leaf)
            by_unit[unit].append(key)
    pools = {unit: (unit, total) for unit, total in totals.items()}
    for unit, keys in by_unit.items():
        keys.sort()
        weights = [leaves[k][1]["population_value"] for k in keys] + [residuals.get(unit, 0)]
        counts = apportion(totals[unit], weights)
        pools[unit] = (unit, counts.pop())
        pools.update({k: (unit, n) for k, n in zip(keys, counts)})
    return manifest["current_version"], leaves, pools


def stations(net, leaves):
    candidates = defaultdict(set)
    members = {}
    for key, (_, row) in leaves.items():
        for place in row.get("place_ids", []):
            candidates[key].add(net.aliases.get(place, place))
        if "statistical_parent" in row:
            members[row["statistical_parent"], slug(row["name"])] = key
    sites = read(TRANSPORT + "residence_sites.json")
    for old, name, _ in sites["sites"]:
        key = members.get((old, slug(name)), sites["partition_successors"].get(old, old))
        unit, _ = leaves[key]
        candidates[key].add(net.cities[unit, slug(name)])
    operational = {node for _, a, b in net.edges for node in (a, b)}
    result = {}
    for key, places in candidates.items():
        node = min(places, key=lambda p: (p not in operational, p not in net.owner, p))
        if node in net.owner:
            require(net.owner[node] == leaves[key][0], f"Foreign station: {key} -> {node}")
            result[key] = node
    return result


def opening_markets(net, totals, resources, districts, registry):
    version, leaves, pools = census(totals)
    station = stations(net, leaves)
    markets, residents, pool_market = {}, Counter(), {}
    domestic = {u: "market:legacy_aggregate:" + u for u in totals}
    cities = defaultdict(dict)
    for pool, (unit, people) in sorted(pools.items()):
        node = station.get(pool, "area:" + unit)
        market = "market:center:" + node if pool in station else domestic[unit]
        markets[market] = (unit, node)
        residents[market] += people
        pool_market[pool] = market
        if pool in station and node in net.points:
            cities[unit][market] = net.points[node]
    require(len(markets) == 230, f"Expected 230 markets, got {len(markets)}")
    counted = Counter()
    for key, (unit, _) in markets.items():
        counted[unit] += residents[key]
    require(dict(counted) == totals, "Market population does not reconcile by polity")
    bindings = bind_districts(resources, districts, registry, markets, pool_market, cities, domestic)
    return version, markets, residents, bindings


def bind_districts(resources, districts, registry, markets, pool_market, cities, domestic):
    by_region = {key: i for key, i in registry.items() if i in districts}
    for pool, i in resources["census_districts"].items():
        require(i in districts and pool not in by_region, f"Census district: {pool}")
        by_region[pool] = i
    parents = {}
    for key, children in resources["census_regions"].items():
        for i in children:
            require(i in districts and i not in parents, f"Census parent: {i}")
            parents[i] = key
    direct = {by_region[k]: market for k, market in pool_market.items()
              if k in by_region and k not in resources["census_regions"]}
    result = {}
    for i, unit, lon, lat, *_ in districts.values():
        # Source-only MarketBook: explicit census district, then its census
        # parent, then the nearest resident city within two great-circle degrees.
        for market in (direct.get(i), pool_market.get(parents.get(i))):
            if market and markets[market][0] == unit:
                result[i] = market
                break
        else:
            closest = min(((haversine((lon, lat), xy), market) for market, xy in cities[unit].items()),
                          default=(math.inf, None))
            result[i] = closest[1] if closest[0] <= math.sin(math.radians(1))**2 else domestic[unit]
        require(markets[result[i]][0] == unit, f"Cross-polity district: {i}")
    return result


def market_graph(markets, edges):
    physical = defaultdict(set)
    for _, a, b in edges:
        physical[a].add(b)
        physical[b].add(a)
    stops = {node: key for key, (_, node) in markets.items()}
    require(len(stops) == len(markets), "Multiple markets at a single station")
    graph = {}
    for node, key in stops.items():
        reachable = distances(physical, node, stops)
        graph[key] = {stops[v] for v in reachable if v != node and v in stops}
    return graph, physical


def high_hops(eccentricity):
    nonzero = sorted(n for n in eccentricity.values() if n)
    if not nonzero:
        return None, {}
    threshold = nonzero[math.ceil(0.9 * len(nonzero)) - 1]
    return threshold, {k: n for k, n in sorted(eccentricity.items()) if n >= threshold}


def graph_summary(graph):
    hops = {key: distances(graph, key) for key in graph}
    components = sorted({tuple(sorted(row)) for row in hops.values()}, key=lambda c: (-len(c), c))
    threshold, high = high_hops({key: max(row.values()) for key, row in hops.items()})
    cuts = []
    for key, neighbours in graph.items():
        if len(neighbours) > 1:
            # Stopping at key prevents crossing it but still includes key itself.
            if len(distances(graph, min(neighbours), {key})) < len(hops[key]):
                cuts.append(key)
    summary = {
        "market_edges": sum(map(len, graph.values())) // 2,
        "component_count": len(components),
        "component_sizes": dict(sorted(Counter(map(len, components)).items(), reverse=True)),
        "components": components,
        "isolated": sorted(k for k, adj in graph.items() if not adj),
        "dead_ends": {k: min(adj) for k, adj in sorted(graph.items()) if len(adj) == 1},
        "high_hop_threshold": threshold,
        "high_hop": high,
        "articulation_markets": sorted(cuts),
    }
    return summary, hops


def station_eccentricity(physical, markets):
    """Count actual transport legs, including transfers, to the farthest reachable market."""
    stops = {station for _, station in markets.values()}
    result = {}
    for market, (_, station) in markets.items():
        lengths = distances(physical, station)
        result[market] = max(length for node, length in lengths.items() if node in stops)
    return result


def renewable(good, lat, crops, forest, coast, profile):
    """Hundredths of km² or km -> milli-units/day, truncating at each step."""
    if good == "raw_cotton" and lat < 40_000:
        base, default = crops * 90 // 100, 1000
    elif good == "natural_rubber" and lat < 16_000:
        base, default = forest * 4 // 100, 0
    elif good == "salt" and lat < 45_000:
        base, default = coast * 3000 // 100, 10000
    else:
        return 0
    factor, available = profile or (default, 10000)
    return (base * factor // 10000) * available // 10000


def capacities(resources, districts, goods):
    limits = resources["site_daily_limits"]
    values = {g: Counter() for g in (*limits, "raw_cotton", "natural_rubber")}
    require(values.keys() <= goods.keys() and set(GOODS) <= values.keys(), "Resource catalogue")
    for i, good, source in resources["sites"]:
        require(i in districts and source and good in limits and limits[good] > 0,
                f"Invalid site: {i} {good}")
        # Different sources can describe the same slot.
        values[good][i] = math.floor(limits[good] * 1000 + 0.5)
    calibration = resources["strategic_calibration"]
    seen = set()
    for row in calibration["minerals"]:
        i, good = row["admin_id"], row["commodity_id"]
        cap, available = row["capacity_ceiling_milli"], row["available_1900_bp"]
        require((i, good) not in seen and i in districts and row["market_polity"] == districts[i][1]
                and good in limits and type(cap) is int and cap > 0 and type(available) is int
                and 0 <= available <= 10000 and row["opening_output_milli"] == 0 and row["source"],
                f"Mineral calibration: {i} {good}")
        seen.add((i, good))
        # Zero availability overrides even a pre-existing geological occurrence.
        values[good][i] = cap * available // 10000
    profiles = {}
    for row in calibration["renewables"]:
        good = row["commodity_id"]
        factor, available = row["capacity_bp"], row["available_1900_bp"]
        require(good in goods and type(factor) is int and 0 <= factor <= 20000
                and type(available) is int and 0 <= available <= 10000, f"Crop profile: {good}")
        for i in row["districts"]:
            require(i in districts and (i, good) not in profiles, f"Crop district: {i} {good}")
            profiles[i, good] = factor, available
    for i, _, _, lat, crops, forest, _, coast in districts.values():
        areas = [math.floor(x * 100 + 0.5) for x in (crops, forest, coast)]
        for good in ("raw_cotton", "natural_rubber", "salt"):
            amount = renewable(good, math.floor(abs(lat) * 1000 + 0.5), *areas, profiles.get((i, good)))
            if amount:
                values[good][i] += amount
    return {good: +amounts for good, amounts in values.items()}


def concentration(roster, amounts):
    ranked = dict(sorted(amounts.items(), key=lambda pair: (-pair[1], pair[0])))
    total = sum(ranked.values())
    blanks = sorted(set(roster) - ranked.keys())
    return {
        "covered_count": len(ranked),
        "blank_count": len(blanks),
        "hhi_10000": round(10000 * sum(x*x for x in ranked.values()) / total**2, 2) if total else None,
        "top3_share_pct": round(100 * sum(list(ranked.values())[:3]) / total, 2) if total else None,
        "capacity_milli_per_day": ranked,
        "blank_ids": blanks,
    }


def resource_summary(amounts, districts, bindings, totals, markets, hops):
    countries, local = Counter(), Counter()
    for i, amount in amounts.items():
        countries[districts[i][1]] += amount
        local[bindings[i]] += amount
    unreachable = sorted(key for key in markets if local.keys().isdisjoint(hops[key]))
    return {
        "covered_districts": len(amounts),
        "capacity_milli_per_day": sum(amounts.values()),
        "polities": concentration(totals, countries),
        "markets": concentration(markets, local),
        "unreachable_market_count": len(unreachable),
        "unreachable_markets": unreachable,
    }


def audit():
    countries = read("alpha/historical_world_economy_1900/countries_compact.json")
    accounts = read(POPULATION + "world_accounts.json")
    political = read(HISTORY + "political_units_1900.json")
    catalogue = read("alpha/commodity_market_1900.json")
    resources = read(HISTORY + "district_resources_1900.json")
    registry = read(HISTORY + "admin_id_registry.json")
    totals, polities, goods, districts = validate(countries, accounts, political, catalogue, resources, registry)
    net = Network().load(polities)
    version, markets, residents, bindings = opening_markets(net, totals, resources, districts, registry)
    graph, physical = market_graph(markets, net.edges)
    network, hops = graph_summary(graph)
    network["physical_links_by_mode"] = dict(sorted(Counter(mode for mode, _, _ in net.edges).items()))
    network["isolated_count"] = len(network["isolated"])
    network["dead_end_count"] = len(network["dead_ends"])
    network["high_hop_count"] = len(network["high_hop"])
    network["isolated_with_local_links"] = [m for m in network["isolated"] if physical[markets[m][1]]]
    network["no_station_link_count"] = network["isolated_count"] - len(network["isolated_with_local_links"])
    station_hops = station_eccentricity(physical, markets)
    network["high_leg_threshold"], network["high_leg_markets"] = high_hops(station_hops)
    network["single_station_exit"] = {key: min(physical[node]) for key, (_, node) in sorted(markets.items())
                                      if len(physical[node]) == 1}

    amounts = capacities(resources, districts, goods)
    coverage = {}
    for good in dict.fromkeys((*GOODS, *sorted(amounts))):
        coverage[good] = resource_summary(amounts[good], districts, bindings, totals, markets, hops)
    mineral_ids = {(i, g) for i, g, _ in resources["sites"]}
    mineral_ids.update((r["admin_id"], r["commodity_id"])
                       for r in resources["strategic_calibration"]["minerals"])
    slots = [{"commodity": g, "admin_id": i, "district_lon_lat": districts[i][2:4],
              "market": bindings[i], "capacity_milli_per_day": amounts[g][i]}
             for i, g in sorted(mineral_ids, key=lambda pair: (pair[1], pair[0])) if g in MINERALS]
    no_minerals = set.intersection(*(set(coverage[g]["unreachable_markets"]) for g in MINERALS))
    isolated_suppliers = {g: sorted(set(network["isolated"]) & coverage[g]["markets"]["capacity_milli_per_day"].keys())
                          for g in MINERALS}

    district_counts = Counter(bindings.values())
    component_ids = {m: j for j, component in enumerate(network["components"], 1) for m in component}
    market_rows = {}
    for key, (unit, node) in sorted(markets.items()):
        cap = polities[unit].get("capital")
        farthest = max(hops[key].values())
        market_rows[key] = {
            "polity": unit, "polity_name_zh": polities[unit]["name_zh"], "station": node,
            "station_lon_lat": net.points.get(node),
            "capital_reference_lon_lat": [cap["lon"], cap["lat"]] if cap else None,
            "population": residents[key], "district_count": district_counts[key],
            "component": component_ids[key], "degree": len(graph[key]),
            "station_degree": len(physical[node]), "eccentricity": farthest,
            "max_shortest_transport_legs": station_hops[key],
            "farthest_example": min(k for k, h in hops[key].items() if h == farthest) if farthest else None,
            "nearest_supply_hops": {
                g: min((hops[key][s] for s in coverage[g]["markets"]["capacity_milli_per_day"]
                        if s in hops[key]), default=None) for g in GOODS
            },
        }
    return {
        "scope": {
            "date": DATE, "population_version": version,
            "opening": "仓库数据开局。按普查居住地和运营站点生成市场，不加载可选行政地图。",
            "geography": "区县优先归属普查分区及其上级，其次取同政体大圆距离两度内最近的居民市场，最后归政体市场。政体首府坐标仅供定位。",
            "districts": "空区县指缺少有效政体或市场归属的区县。另列有居民但未分到资源区县的市场。",
            "network": "双向正容量路网。经非市场站点到达下一个市场为一跳。忽略实时运价、订舱、封锁和禁运。分量编号从 1 开始。",
            "bottleneck": "孤立和死胡同的市场度分别为 0 和 1。高跳数取非孤立市场分量内最大最短跳数的第 90 百分位及以上，含并列。另列割点和单出口站。",
            "transport_legs": "high_leg_markets 按实际路段数另算第 90 百分位。每次港口换装计一段。单出口站按相邻物理站点去重。",
            "capacity": "单位为千分之一目录单位/日。按区县和商品去重，校准覆盖旧矿点。记录开局可用上限，不推算实际产量、库存或销量。",
            "concentration": "按可用上限份额计算 HHI（份额平方和乘 10000）和前三占比。无供给时两者为空。",
            "gaps": "空白指本地无正上限。不可达指整个分量无正上限。最近供给跳数为 0 表示本地可供，null 表示不可达。",
        },
        "invariants": {
            "country_schema": countries["schema_id"], "commodity_schema": catalogue["schema_id"],
            "polities": len(totals), "research_units": len(accounts["research_units"]),
            "population": sum(totals.values()), "market_population": sum(residents.values()),
            "markets": len(markets), "city_centers": len(markets) - len(totals),
            "districts": len(districts), "empty_districts": len(districts) - len(bindings),
            "markets_without_districts": sorted(m for m in markets if residents[m] and not district_counts[m]),
            "commodities": len(goods), "schema_valid": True,
        },
        "network": network,
        "four_minerals": {
            "commodities": MINERALS,
            "isolated_suppliers": isolated_suppliers,
            "none_reachable_count": len(no_minerals),
            "none_reachable_population": sum(residents[m] for m in no_minerals),
            "none_reachable_markets": sorted(no_minerals),
            "slots": slots,
        },
        "resources": coverage, "markets": market_rows,
    }


def main():
    try:
        report = audit()
        REPORT.parent.mkdir(exist_ok=True)
        REPORT.write_text(json.dumps(report, ensure_ascii=False, indent=2, allow_nan=False) + "\n",
                          encoding="utf-8", newline="\n")
    except (OSError, KeyError, IndexError, TypeError, ValueError) as error:
        print(f"Audit failed: {error}", file=sys.stderr)
        return 1
    print(REPORT)
    print(report["invariants"])
    print({k: v for k, v in report["network"].items() if k.endswith("_count")})
    print("commodity  districts  blank_polities  blank_markets  unreachable_markets")
    for good, item in report["resources"].items():
        print(good, item["covered_districts"], item["polities"]["blank_count"],
              item["markets"]["blank_count"], item["unreachable_market_count"])
    return 0


if __name__ == "__main__":
    sys.exit(main())

"""Static 1900 catalogue, supply graph and district audit. Python 3.10+, no Git or game required."""
from __future__ import annotations

import argparse
import json
import math
import re
from collections import Counter, defaultdict
from decimal import Decimal
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "data"
HISTORY = DATA / "world_map/historical"
TRANSPORT = DATA / "alpha/historical_transport_network_1900"
POP = DATA / "historical_population_1900"
REPORT = ROOT / "docs/goods_recipe_margin_audit"
DATE = "1900-01-01"
# EnterpriseOpening::market_plants chooses at most one processor, then considers each extractor.
MILLS = ("cotton_mill", "wool_mill", "flour_mill", "oil_press")
EXTRACTORS = ("coal_mine", "iron_mine", "copper_mine", "cotton_plantation")
THIN_BP = 1000  # standard_margin floor in formal_macro/local.rs, not a stop rule
REPORTED_PLANTS, REPORTED_LOSSES = 398, 34  # scenario totals supplied for comparison


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read(path, **options):
    return json.loads(path.read_text(encoding="utf-8"), **options)


def index(rows, field):
    result = {}
    for row in rows:
        key = row[field]
        require(key and key not in result, f"Empty or duplicate {field}: {key}")
        result[key] = row
    return result


def apportion(total, weights):
    denominator = sum(weights)
    parts = [divmod(total * n, denominator) for n in weights]
    counts = [n for n, _ in parts]
    for i in sorted(range(len(parts)), key=lambda j: -parts[j][1])[:total - sum(counts)]:
        counts[i] += 1
    return counts


def census(totals):
    """Newest group wins. Reconcile v45 statistical partitions to country populations."""
    manifest = read(POP / "runtime-manifest.json")
    version = manifest["current_version"]
    groups = {}
    while version:
        snapshot = read(POP / manifest["versions"][str(version)]["opening"])
        require(snapshot["version"] == version and 0 <= snapshot.get("inherits", 0) < version,
                f"Invalid population inheritance at {version}")
        for key, group in index(snapshot["groups"], "unit_id").items():
            groups.setdefault(key, group)
        version = snapshot.get("inherits")
    crosswalk = read(HISTORY / "major_economy_polity_crosswalk_1900.json")
    require(not crosswalk["records"], "Review polity crosswalk")
    leaves, by_unit, residuals = {}, defaultdict(list), {}
    for root, group in groups.items():
        units = {part: unit for unit, part in crosswalk["census_roots"].get(root, {}).items()}
        residuals[root] = group.get("research_unlocated_balance", group.get("legacy_unlocated_balance", 0))
        for leaf in group.get("units", []):
            key = leaf["unit_id"]
            unit = units.get(key, root)
            require(key not in leaves and key not in totals and unit in totals
                    and leaf["population_value"] > 0, f"Invalid census pool: {key}")
            leaves[key] = unit, leaf
            by_unit[unit].append(key)
    pools = {unit: (unit, n) for unit, n in totals.items()}
    for unit, keys in by_unit.items():
        keys.sort()
        weights = [leaves[k][1]["population_value"] for k in keys] + [residuals.get(unit, 0)]
        counts = apportion(totals[unit], weights)
        pools[unit] = unit, counts.pop()
        pools.update({k: (unit, n) for k, n in zip(keys, counts)})
    return manifest["current_version"], leaves, pools


def slug(name):
    key = re.sub(r"[\W_]+", "_", name.lower()).strip("_")
    return {"saint_petersburg_petrograd": "st_petersburg", "saint_petersburg": "st_petersburg",
            "constantinople": "istanbul", "calcutta": "kolkata", "canton": "guangzhou",
            "nanking": "nanjing", "hankow": "hankou", "christiania": "oslo",
            "saint_louis": "st_louis"}.get(key, key)


def degrees(a, b):
    x, y = map(math.radians, a)
    lon, lat = map(math.radians, b)
    h = math.sin((y - lat) / 2)**2 + math.cos(y) * math.cos(lat) * math.sin((x - lon) / 2)**2
    return math.degrees(2 * math.asin(math.sqrt(min(h, 1))))


def stations(leaves, polities):
    """City stops for resident pools, without the optional map atlas (c61783d2)."""
    cities = {}
    coords = {}
    gateways = {slug(k): xy for k, _, xy in read(TRANSPORT / "gateway_positions.json")["positions"]}

    def city(unit, name, xy=None):
        key = slug(name)
        node = cities.setdefault((unit, key), f"hub:{unit}:{key}")
        if xy or key in gateways:
            coords.setdefault(node, xy or gateways[key])
        return node

    parents = {"british_empire": "british_isles_1900", "japanese_empire": "empire_of_japan",
               "united_states": "united_states_1900", "argentine_republic": "argentina_1900",
               "country_bel": "kingdom_of_belgium", "austro_hungarian_empire": "austria_hungary"}
    for row in read(DATA / "world_map/cities.json")["cities"]:
        name, parent = row["id"], row["parent_country_id"]
        unit = {"kolkata": "cshapes_gw_750", "alexandria": "khedivate_of_egypt"}.get(
            name, parents.get(parent, parent))
        cities[unit, slug(name)] = "place:" + name
        city(unit, name, row["lon_lat"])
    for unit, row in polities.items():
        cap = row.get("capital")
        if cap and row["valid_from"] <= DATE <= row["valid_to"]:
            city(unit, cap["name"], [cap["lon"], cap["lat"]])
    table = read(TRANSPORT / "transport_compact.json")
    for unit, *_, names in table["domestic_rows"]:
        for name in names:
            if not name.endswith(" (external gateway)"):
                city(unit, name)
    for _, start, end, u, v, *_ in table["maritime_rows"]:
        city(u, start)
        city(v, end)
    ports = index(read(DATA / "world_map/ports.json")["ports"], "id")
    for route in read(DATA / "world_map/shipping_routes.json")["routes"]:
        if route.get("naval_extension") and route["capacity_units"] > 0:
            for end in ("from_port_id", "to_port_id"):
                port = ports[route[end]]
                if "market_unit" in port:
                    city(port["market_unit"], port["name"], port["lon_lat"])
    rivers = {(k, name): u for k, name, u, _ in read(TRANSPORT / "river_hub_bindings.json")["bindings"]}
    for river, units, names, *_ in table["river_rows"]:
        for name in names:
            if not name.endswith((" delta", " frontier")):
                unit = rivers.get((river, name), units[0] if len(units) == 1 else None)
                if unit:
                    city(unit, name)
    for path in ("international_rail.json", "named_rail.json"):
        for row in read(TRANSPORT / path):
            if row["opened_on"] <= DATE and row["profile"]["capacity_units"] > 0:
                for side in ("origin", "destination"):
                    city(row[side + "_entity_id"], row[side + "_city"], row.get(side + "_point"))
    nodes = set(cities.values())
    aliases = {}
    for place, name, _, xy, kind, _, _, unit in read(TRANSPORT / "map_identities.json")["places"]:
        if kind != "place" or place in nodes:
            continue
        keys = {slug(name), slug(place.removeprefix("place:"))}
        matches = [node for (u, key), node in cities.items() if key in keys and
                   (degrees(xy, coords[node]) <= math.degrees(20 / 6371) if node in coords else unit == u)]
        if len(matches) == 1:
            aliases[place] = matches[0]
            coords.setdefault(matches[0], xy)
    members, candidates = {}, defaultdict(set)
    for key, (unit, row) in leaves.items():
        for place in row.get("place_ids", []):
            node = aliases.get(place, place)
            if node in nodes:
                candidates[key].add(node)
        if "statistical_parent" in row:
            members[row["statistical_parent"], slug(row["name"])] = key
    sites = read(TRANSPORT / "residence_sites.json")
    for old, name, _ in sites["sites"]:
        key = members.get((old, slug(name)), sites["partition_successors"].get(old, old))
        candidates[key].add(cities[leaves[key][0], slug(name)])
    owners = {node: unit for (unit, _), node in cities.items()}
    result = {}
    for pool, choices in candidates.items():
        node = min(choices)
        require(owners[node] == leaves[pool][0], f"Foreign city for {pool}")
        result[pool] = node, coords[node]
    return result


def domestic(unit):
    return "market:legacy_aggregate:" + unit


def markets(totals, polities, resources, districts, registry):
    version, leaves, pools = census(totals)
    station = stations(leaves, polities)
    cities, members = defaultdict(dict), defaultdict(dict)
    units, pool_market = {}, {}
    for key, (unit, people) in sorted(pools.items()):
        market = domestic(unit)
        if key in station:
            node, point = station[key]
            market = "market:center:" + node
            cities[unit][market] = point
        members[market][key] = people
        pool_market[key] = market
        units[market] = unit
    residents = {m: sum(row.values()) for m, row in members.items()}
    counted = Counter()
    for m, n in residents.items():
        counted[units[m]] += n
    require(dict(counted) == totals, "Population mismatch by polity")
    by_region = {key: i for key, i in registry.items() if i in districts}
    for pool, i in resources["census_districts"].items():
        require(i in districts and pool not in by_region, f"Census district: {pool}")
        by_region[pool] = i
    parents = {}
    for key, children in resources["census_regions"].items():
        for i in children:
            require(i in districts and i not in parents, f"Census parent: {i}")
            parents[i] = key
    direct = {by_region[k]: k for k in pool_market if k in by_region and k not in resources["census_regions"]}
    bindings, reasons = {}, {}
    for i, unit, x, y, *_ in districts.values():
        for source, key in (("census", direct.get(i)), ("parent", parents.get(i))):
            if key in pool_market and units[pool_market[key]] == unit:
                bindings[i], reasons[i] = pool_market[key], source
                break
        else:
            angle, nearest = min(((degrees((x, y), xy), m) for m, xy in cities[unit].items()),
                                 default=(math.inf, None))
            bindings[i], reasons[i] = (nearest, "nearest") if angle <= 2 else (domestic(unit), "domestic")
        require(units[bindings[i]] == unit, f"Cross-polity district {i}")
    return version, residents, units, members, pool_market, cities, bindings, reasons

# Same integer truncations and geographical cutoffs as resource_geography/endowments.rs.
def renewable(row, profiles):
    i, _, lon, lat, *areas = row
    x = math.copysign(math.floor(abs(lon) * 1000 + 0.5), lon)
    y = math.floor(abs(lat) * 1000 + 0.5)
    crops, forest, pasture, coast = (math.floor(v * 100 + 0.5) for v in areas)
    yields = {"timber": forest * 220, "livestock": pasture * 16,
              "wool": pasture * 45, "fish": coast * 3000}
    if y < 45000:
        yields["salt"] = coast * 3000
    if y < 67000:
        rates = {
            "wheat": 320 if y > 23000 else 0, "rye": 120 if y > 34000 else 0,
            "potatoes": 1200 if y > 18000 else 0, "maize": 380 if y < 48000 else 0,
            "rice": (850 if 60000 < x < 150000 else 150) if y < 43000 else 0,
            "pulses": 120, "oilseeds": 150, "sugar": 480 if y < 35000 else 120,
            "raw_cotton": 90 if y < 40000 else 0, "tobacco": 45 if y < 40000 else 0,
            "raw_silk": 12 if y < 42000 and 65000 <= x < 145000 else 0,
            "jute": 75 if y < 32000 and 60000 <= x < 130000 else 0,
            "tea": 45 if y < 32000 and 60000 <= x < 130000 else 0,
            "coffee": 75 if y < 24000 else 0, "cocoa": 40 if y < 16000 else 0,
        }
        yields.update({g: crops * rate for g, rate in rates.items()})
        if y < 16000:
            yields["natural_rubber"] = forest * 4
    for good, amount in yields.items():
        default = {"natural_rubber": 0, "raw_cotton": 1000}.get(good, 10000)
        factor, share = profiles.get((i, good), (default, 10000))
        available = amount // 100 * factor // 10000 * share // 10000
        if available:
            yield good, available


def capacities(data, districts, goods):
    """Working ceilings only. A calibration replaces a legacy mineral even at zero."""
    slots = defaultdict(Counter)
    limits = data["site_daily_limits"]
    for i, good, source in data["sites"]:
        require(i in districts and source and good in goods and limits[good] > 0, f"Site: {i} {good}")
        slots[good][i] = math.floor(limits[good] * 1000 + 0.5)
    calibration = data["strategic_calibration"]
    require(not calibration["market_aliases"], "Review district aliases")
    seen = set()
    for row in calibration["minerals"]:
        i, good = key = row["admin_id"], row["commodity_id"]
        cap, share = row["capacity_ceiling_milli"], row["available_1900_bp"]
        require(key not in seen and i in districts and row["market_polity"] == districts[i][1]
                and good in goods and type(cap) is int and cap > 0 and type(share) is int
                and 0 <= share <= 10000 and row["opening_output_milli"] == 0, f"Mineral: {key}")
        seen.add(key)
        slots[good][i] = cap * share // 10000
    profiles = {}
    for row in calibration["renewables"]:
        good, factor, share = row["commodity_id"], row["capacity_bp"], row["available_1900_bp"]
        require(good in goods and type(factor) is int and 0 <= factor <= 20000
                and type(share) is int and 0 <= share <= 10000, f"Renewable: {good}")
        for i in row["districts"]:
            require(i in districts and (i, good) not in profiles, f"Crop profile: {i} {good}")
            profiles[i, good] = factor, share
    for i, row in districts.items():
        for good, amount in renewable(row, profiles):
            require(good in goods, f"Unknown resource: {good}")
            slots[good][i] += amount
    return {good: +values for good, values in slots.items()}


def recipe_values(recipe, prices):
    """Quantities in milli-units, values in milli-centimes until final display."""
    def side(rows):
        amounts = {}
        for good, row in index(rows, "commodity_id").items():
            qty = Decimal(str(row["units"])) * 1000
            require(good in prices and qty.is_finite() and 1 <= qty <= 10**9 and qty == int(qty),
                    f"Invalid recipe item: {recipe['recipe_id']} {good}")
            amounts[good] = int(qty)
        return amounts, sum(n * prices[g] for g, n in amounts.items())

    inputs, cost = side(recipe["inputs"])
    outputs, value = side(recipe["outputs"])
    require(outputs and not inputs.keys() & outputs.keys() and recipe["workers_per_batch"] > 0,
            f"Invalid recipe: {recipe['recipe_id']}")
    profit = value - cost
    risk = "negative" if profit < 0 else "thin" if profit * 10000 < THIN_BP * value else "positive"
    # industrial_wage_bill at full crew, wage_bp=10000, no previous workshop wage.
    wage = 72 * max(10 * profit, value)  # millionths of a centime
    # With fixed inputs and one output, positive surplus requires value * 0.928 > cost.
    # Recompute the reference wage at the new price, not at the old one.
    minimum_price = None
    if len(outputs) == 1:
        minimum_price = cost * 1000 // (928 * next(iter(outputs.values()))) + 1
    return {
        "name_zh": recipe["name_zh"], "workers_per_batch": recipe["workers_per_batch"],
        "inputs_milli": inputs, "outputs_milli": outputs,
        "resource_key": None if inputs else next(iter(outputs)),
        "input_centimes": cost / 1000, "output_centimes": value / 1000,
        "gross_centimes": profit / 1000, "gross_margin_pct": round(100 * profit / value, 6),
        "risk": risk, "reference_wage_centimes": wage / 10**6,
        "after_wage_centimes": (profit * 1000 - wage) / 10**6,
        "min_output_price_for_positive_after_wage_centimes": minimum_price,
        "catalogue_sites": [], "historical_firms": [],
    }


def facilities(catalogue, recipes, historical, registry, units, pool_market, bindings):
    """Keep alpha scenarios separate from EnterpriseOpening::load_industry."""
    sites = {k: dict(s) for k, s in index(catalogue["production_sites"], "site_id").items()}
    for key, site in sites.items():
        name = site["recipe_id"]
        require(name in recipes and site["region_id"] in catalogue["region_overrides"]
                and 0 <= site["opening_operating_bp"] <= 10000
                and min(site["capacity_batches_per_day"], site["workers_capacity"]) >= 0,
                f"Invalid catalogue site: {key}")
        row = recipes[name]
        row["catalogue_sites"].append(key)
        site["worker_batch_limit"] = site["workers_capacity"] // row["workers_per_batch"]
        site["opening_line"] = (site["worker_batch_limit"] > 0 and site["capacity_batches_per_day"] > 0
                                and site["opening_operating_bp"] > 0)
        site["gross_centimes_per_batch"] = row["gross_centimes"]
        site["gross_margin_pct"] = row["gross_margin_pct"]
        site["risk"] = row["risk"]
    firms = {}
    occupied = set()
    for key, plant in index(historical["sites"], "key").items():
        unit, recipe = plant["polity"], plant["recipe"]
        pool = plant["labor_pool"]
        require(recipe in recipes and plant["daily_capacity"] > 0 and plant["district"] in registry
                and pool in pool_market and units[pool_market[pool]] == unit, f"Historical firm: {key}")
        require(all(g in recipes[recipe]["inputs_milli"] and type(n) is int and n >= 0
                    for g, n in plant["opening_stock_milli"].items()), f"Opening stock: {key}")
        # MarketBook::plant_market gives processors their workforce market for domestic sites.
        center = bindings.get(registry[plant["district"]])
        if units.get(center) != unit or (recipes[recipe]["inputs_milli"] and center == domestic(unit)):
            center = pool_market[pool]
        occupied.add(center)
        firm = "firm:" + key
        firms[firm] = recipe
        recipes[recipe]["historical_firms"].append(firm)
    for name, row in recipes.items():
        row["opening_selection"] = ("processor" if name in MILLS else
                                    "extractor" if name in EXTRACTORS else None)
        row["catalogue_sites"].sort()
        row["historical_firms"].sort()
    return sites, firms, occupied


def reachable(recipes, resources, allowed):
    """All required inputs must be reachable. One valid co-product route suffices."""
    available = {g for g, ids in resources.items() if ids}
    # A primary recipe consumes rights for its FIRST output, including joint production.
    produced = set()
    while True:
        before = len(produced)
        for name in allowed:
            row = recipes[name]
            inputs, outputs = row["inputs_milli"], row["outputs_milli"]
            if inputs:
                ready = inputs.keys() <= (produced | available)
            else:
                ready = row["resource_key"] in available
            if ready:
                produced.update(outputs)
        if len(produced) == before:
            return produced | available


def supply_graph(goods, tiers, recipes, sites, resources):
    # local::processes creates a smallholder process only for goods without a recipe.
    producers, consumers = defaultdict(list), defaultdict(list)
    for name, row in recipes.items():
        for g in row["outputs_milli"]:
            producers[g].append(name)
        for g in row["inputs_milli"]:
            consumers[g].append(name)
    active = {s["recipe_id"] for s in sites.values() if s["opening_line"]}
    primary = {g: ids for g, ids in resources.items()
               if not producers[g] or any(recipes[r]["resource_key"] == g for r in producers[g])}
    structural = reachable(recipes, primary, recipes)
    profitable = reachable(recipes, primary, [r for r, row in recipes.items() if row["gross_centimes"] > 0])
    graph = {}
    for g, good in goods.items():
        src, dst = sorted(producers[g]), sorted(consumers[g])
        slots = resources.get(g, {})
        graph[g] = {
            "name_zh": good["name_zh"], "base_price_centimes": good["base_price_centimes"],
            "household_tier": tiers.get(g), "positive_catalogue_demand": good["base_daily_units_per_million"] > 0,
            "produced_by": src, "required_by": dst,
            "catalogue_site_count": sum(len(recipes[r]["catalogue_sites"]) for r in src),
            "catalogue_opening_line": bool(active.intersection(src)),
            "historical_firm_count": sum(len(recipes[r]["historical_firms"]) for r in src),
            "market_seed_recipes": [r for r in src if recipes[r]["opening_selection"]],
            "resource_districts": len(slots), "capacity_milli_per_day": sum(slots.values()),
            "smallholder_fallback": not src, "reachable": g in structural,
            "reachable_at_positive_gross": g in profitable,
        }
    inputs = set(g for g, row in graph.items() if row["required_by"])
    no_alpha = {g for g in inputs if not graph[g]["catalogue_opening_line"]}
    no_slot = {g for g in inputs if not graph[g]["resource_districts"]}
    no_firm = {g for g in inputs if not graph[g]["historical_firm_count"]}
    orphans = {g for g in structural - inputs if g not in tiers}
    gaps = {
        # MacroEconomy::initialize sets inventory and prices, leaving produced at its default.
        "inputs_with_zero_produced_before_first_settlement": sorted(inputs),
        "inputs_without_recipe": sorted(g for g in inputs if not producers[g]),
        "inputs_without_catalogue_site": sorted(g for g in inputs if not graph[g]["catalogue_site_count"]),
        "inputs_without_catalogue_opening_line": sorted(no_alpha),
        "inputs_without_historical_firm": sorted(no_firm),
        "inputs_without_resource_district": sorted(no_slot),
        "inputs_without_catalogue_line_or_district": sorted(no_alpha & no_slot),
        "inputs_without_historical_firm_or_district": sorted(no_firm & no_slot),
        "inputs_without_any_listed_site_or_district": sorted(no_alpha & no_firm & no_slot),
        "inputs_without_named_or_seed_route_or_district": sorted(
            g for g in no_firm & no_slot if not graph[g]["market_seed_recipes"]),
        "unreachable_inputs": sorted(inputs - structural),
        "inputs_blocked_at_base_prices": sorted((inputs & structural) - profitable),
        "all_goods_blocked_at_base_prices": sorted(structural - profitable),
        "orphan_recipe_outputs": sorted(g for g in orphans if producers[g]),
        "orphan_resource_only_goods": sorted(g for g in orphans if not producers[g]),
        "orphan_outputs_by_catalogue_demand": sorted(
            g for g in structural - inputs if producers[g] and not graph[g]["positive_catalogue_demand"]),
    }
    return graph, gaps


def price_effects(recipes, raw_recipes, prices, graph):
    """One changed output price per case. Revalue immediate customers at unchanged sales prices."""
    effects = {}
    for key, recipe in recipes.items():
        floor = recipe["min_output_price_for_positive_after_wage_centimes"]
        if floor is None or recipe["after_wage_centimes"] > 0:
            continue
        good = next(iter(recipe["outputs_milli"]))
        downstream = {}
        for customer in graph[good]["required_by"]:
            new = recipe_values(raw_recipes[customer], {**prices, good: floor})
            downstream[customer] = {
                "extra_cost_centimes": (floor - prices[good]) * new["inputs_milli"][good] / 1000,
                "gross_centimes": new["gross_centimes"],
                "gross_margin_pct": new["gross_margin_pct"],
                "min_output_price_for_positive_after_wage_centimes":
                    new["min_output_price_for_positive_after_wage_centimes"],
            }
        if downstream:
            effects[key] = {"commodity": good, "base_price": prices[good], "scenario_price": floor,
                            "downstream": downstream}
    return effects


# Local follow-up suggestions for the five cases in c61783d2. These do not select the findings.
REVIEW = {
    "argentina_1900": (
        [1512], "核对圣菲省 ARG-1310 对应的 1512。按普查范围将核实的子区县挂到 "
        "ar_central_chaco_comparable，保留布宜诺斯艾利斯的 1509。"),
    "cshapes_gw_750": (
        [4438], "按贝拿勒斯普查边界拆分 4438 的东部并绑定 raj_agra_benares。"
        "保留阿拉哈巴德的份额，避免整区转走其唯一区县。"),
    "united_states_1900": (
        [9666], "在内布拉斯加州 9666 内核对奥马哈市界。只将市域份额绑定 us_city_nebraska_omaha，"
        "保留州内其余人口和资源，排除最近的艾奥瓦州。"),
    "kingdom_of_belgium": (
        [1747, 1749, 1734, 1730], "按列日、林堡、卢森堡、那慕尔四省边界分别核对 1747、1749、1734、1730 "
        "及边界碎片。用 census_regions 绑定到各省 be_census_* 人口池。"),
    "sultanate_of_zanzibar": (
        [8621, 8622, 8623, 8624], "核对奔巴岛 TZA-3380/3381 的 8621–8624。"
        "在 census_regions 下归入 zanzibar_pemba，乌古贾岛仍归桑给巴尔城。"),
}


def district_gaps(residents, units, members, cities, bindings, reasons, districts, polities, registry):
    counts = Counter(bindings.values())
    region = {i: k for k, i in registry.items()}
    result = []
    for market in sorted(residents):
        if not residents[market] or counts[market]:
            continue
        unit = units[market]
        point = cities[unit].get(market)
        ids = [i for i, row in districts.items() if row[1] == unit]
        pools = {k: n for k, n in members[market].items() if n}
        targets, advice = REVIEW.get(unit, ([], "核对普查分区、同政体边界及站点坐标。"))
        row = {
            "market_id": market, "polity": unit, "polity_name_zh": polities[unit]["name_zh"],
            "population": residents[market], "district_count": 0, "resident_pools": pools,
            "station_lon_lat": point, "polity_districts": len(ids),
            "recipient_counts": dict(Counter(bindings[i] for i in ids)),
            "assignment_counts": dict(Counter(reasons[i] for i in ids)),
            "recommendation": advice,
        }

        def detail(i):
            winner = bindings[i]
            xy = districts[i][2:4]
            data = {"admin_id": i, "region": region[i], "lon_lat": xy, "assigned_to": winner,
                    "rule": reasons[i]}
            if point:
                data["distance_deg"] = round(degrees(point, xy), 6)
            if winner in cities[unit]:
                data["winner_distance_deg"] = round(degrees(cities[unit][winner], xy), 6)
            return data

        row["review_districts"] = [detail(i) for i in targets if i in ids]
        if point and ids:
            ranked = sorted((degrees(point, districts[i][2:4]), i) for i in ids)
            near = [detail(i) for angle, i in ranked if angle <= 2]
            row["within_two_degrees"] = near
            row["nearest_district"] = closest = detail(ranked[0][1])
            reason = f"无普查直绑或上级分配。最近区县 {closest['admin_id']} 距 {closest['distance_deg']:.4f}°"
            if not near:
                reason += "，超出 2°。"
            elif closest["rule"] == "nearest":
                winner = closest["assigned_to"].split(":")[-1]
                reason += f"。半径内共 {len(near)} 个，最近区县距 {winner} 仅 {closest['winner_distance_deg']:.4f}°。"
            else:
                reason += "，已有优先归属。"
        else:
            reason = f"{len(pools)} 个普查分区未绑定城市，居民留在国内市场。"
            nearest = row["assignment_counts"].get("nearest", 0)
            if nearest == len(ids):
                reason += f"辖内 {nearest} 个区县全归 2° 内最近城市。"
            else:
                reason += f"辖内 {len(ids)} 个区县中有 {nearest} 个归最近城市，无国内回退。"
        row["reason"] = reason
        result.append(row)
    return result


def match_stops(stops, firms, residents, recipes):
    """Read an existing snapshot's enterprises.industry_daily_stops, never generate a save."""
    require(isinstance(stops, dict), "Expected industry_daily_stops dictionary")
    lookup = dict(firms)
    for market in residents:
        for recipe in MILLS + EXTRACTORS:
            lookup[f"firm:market_opening_{market.replace(':', '_')}_{recipe}"] = recipe
    counts, unknown = Counter(), 0
    days = set()
    for firm, row in stops.items():
        days.add(row["day"])
        if row["reason"] != "NegativeMargin":
            continue
        require(row["assessment"]["replacement_margin"] < 0, f"Inconsistent stop: {firm}")
        if firm in lookup:
            counts[lookup[firm]] += 1
        else:
            unknown += 1
    require(len(days) <= 1, "Expected a single settlement day")
    return {"day": next(iter(days), None), "negative_margin": sum(counts.values()) + unknown,
            "by_recipe": dict(counts), "unknown_firms": unknown,
            "negative_at_base": sum(n for r, n in counts.items() if recipes[r]["risk"] == "negative"),
            "negative_after_reference_wage": sum(n for r, n in counts.items() if recipes[r]["after_wage_centimes"] < 0)}


def market_inputs():
    resources = read(HISTORY / "district_resources_1900.json")
    registry = read(HISTORY / "admin_id_registry.json")
    countries = read(DATA / "alpha/historical_world_economy_1900/countries_compact.json")
    polities = index(read(HISTORY / "political_units_1900.json")["units"], "id")
    country_rows = [dict(zip(countries["field_order"], r, strict=True)) for r in countries["rows"]]
    totals = {k: r["population_value"] for k, r in index(country_rows, "entity_id").items()}
    require(totals.keys() == polities.keys() and len(totals) == 151
            and sum(totals.values()) == 1_595_074_246, "Opening country roster or population")
    require(resources["date"] == DATE and resources["district_columns"] ==
            "admin_id market_polity longitude latitude cropland_km2 forest_km2 pasture_km2 coastal_km".split(),
            "Unexpected district schema or date")
    districts = index(resources["districts"], 0)
    require(districts.keys() <= set(registry.values()) and {r[1] for r in districts.values()} == totals.keys(),
            "District coverage or registry")
    for i, row in districts.items():
        require(len(row) == 8 and all(math.isfinite(n) for n in row[2:]) and abs(row[2]) <= 180
                and abs(row[3]) <= 90 and min(row[4:]) >= 0, f"District geography: {i}")
    return totals, polities, resources, districts, registry


def audit(stops=None):
    path = DATA / "alpha/commodity_market_1900.json"
    return evaluate(read(path, parse_float=Decimal), market_inputs(), path.relative_to(ROOT).as_posix(), stops)


def evaluate(catalogue, geography, catalogue_reference, stops=None, *, expected_sites=56, historical=None):
    """Evaluate current or historical recipes, sites, prices and census assignments."""
    tiers = read(DATA / "alpha/household_demand_1900.json")["commodities"]
    if historical is None:
        historical = read(HISTORY / "industrial_enterprises_1900.json")
    require(historical["date"] == DATE, "Unexpected enterprise opening date")
    totals, polities, resources, districts, registry = geography
    goods = index(catalogue["commodities"], "commodity_id")
    raw_recipes = index(catalogue["recipes"], "recipe_id")
    require(catalogue["schema_id"] == "alpha_commodity_market_1900_v1" and tiers.keys() <= goods.keys()
            and set(MILLS + EXTRACTORS) <= raw_recipes.keys(), "Catalogue schema or references")
    prices = {k: row["base_price_centimes"] for k, row in goods.items()}
    require(all(type(n) is int and n > 0 for n in prices.values()), "Expected positive integer base prices")
    recipes = {k: recipe_values(row, prices) for k, row in raw_recipes.items()}
    version, residents, units, members, pm, cities, bindings, reasons = markets(
        totals, polities, resources, districts, registry)
    missing = district_gaps(residents, units, members, cities, bindings, reasons, districts, polities, registry)
    slots = capacities(resources, districts, goods)
    sites, firms, occupied = facilities(catalogue, recipes, historical, registry, units, pm, bindings)
    graph, gaps = supply_graph(goods, tiers, recipes, sites, slots)
    for good, row in graph.items():
        ids = slots.get(good, {})
        row["resource_markets"] = len({bindings[i] for i in ids})
        if len(ids) == 1:
            i = next(iter(ids))
            row["sole_district"] = {"admin_id": i, "market_id": bindings[i]}
    counts = {
        "commodities": len(goods), "recipes": len(recipes), "production_sites": len(sites),
        "catalogue_site_recipes": len({s["recipe_id"] for s in sites.values()}),
        "recipe_inputs": sum(bool(g["required_by"]) for g in graph.values()),
        "historical_firms": len(firms), "historical_recipes": len(set(firms.values())),
        "markets_with_historical_firms": len(occupied), "polities": len(totals),
        "markets": len(residents), "population": sum(residents.values()), "districts": len(bindings),
        "markets_without_districts": len(missing), "population_without_districts": sum(r["population"] for r in missing),
    }
    require((len(goods), len(recipes), len(sites)) == (67, 48, expected_sites), "Incomplete catalogue")
    require(len(residents) == 230 and len(bindings) == len(districts) == 8722, "Incomplete market coverage")
    risk = {tag: sorted(k for k, r in recipes.items() if r["risk"] == tag) for tag in ("negative", "thin")}
    risk["negative_after_reference_wage"] = sorted(k for k, r in recipes.items() if r["after_wage_centimes"] < 0)
    exposed = set(risk["negative_after_reference_wage"])
    historical_risk = {k: v for k, v in firms.items() if v in exposed}
    # The four processor recipes divide exactly into 1/100 batches (ventures.rs).
    # Without this check a rounding change might expose an additional small line.
    for name in MILLS:
        require(all(n % 100 == 0 for side in ("inputs_milli", "outputs_milli")
                    for n in recipes[name][side].values()), f"Review small-batch margin: {name}")
    return {
        "scope": {
            "opening": DATE, "population_version": version, "market_reference": "c61783d2",
            "catalogue_reference": catalogue_reference,
            "amounts": "每批目录数量以千分之一单位计。金额为生丁，联产品按基价合计。毛利率分母为产值。",
            "price_floor": "单产出配方固定原料基价和数量，重算参考工资后余量严格为正的最低整数单价。多产出留空。",
            "thin_below_bp": THIN_BP, "reference_wage": "满员标准工资率，0.72 × max(毛利, 产值 × 0.10)。",
            "production": "首次日结前 produced 初值为零。开局生产线只看目录设施的正开工率、产能与整批用工。库存和资源上限另计。",
            "graph": "全球静态供给。无配方商品按小农流程取正资源上限。加工须全部原料可达，联产品可择一来源。忽略运输、库存、资金和工时。",
            "markets": "无可选行政地图。普查直绑、上级、同政体两度内最近居民城市、国内市场依次分配。",
        },
        "counts": counts, "risk": risk, "gaps": gaps,
        "price_effects": price_effects(recipes, raw_recipes, prices, graph),
        "stop_comparison": {
            "reported_plants": REPORTED_PLANTS, "reported_negative_margin": REPORTED_LOSSES,
            "source": "任务提供的汇总。NegativeMargin 按当地售价扣除补货成本和工资，取首要停工原因。",
            "exposed_historical_firms": historical_risk,
            "exposed_seed_recipes": sorted(exposed.intersection(MILLS + EXTRACTORS)),
            "base_only_hypothesis": {
                "condition": "仅考虑历史厂与市场增设厂，假设全部负利润均由目录基价和参考工资解释。",
                "minimum_seed_losses_required": max(0, REPORTED_LOSSES - len(historical_risk)),
            },
            "observed": None if stops is None else match_stops(stops, firms, residents, recipes),
        },
        "markets_without_districts": missing, "goods": graph, "recipes": recipes, "production_sites": sites,
    }


def markdown(report):
    counts, gaps, risk = report["counts"], report["gaps"], report["risk"]
    comparison, recipes = report["stop_comparison"], report["recipes"]

    def names(values):
        return "、".join(report["goods"][g]["name_zh"] for g in values) or "无"

    lines = [
        "# 1900 年开局产业链体检", "",
        f"{counts['commodities']} 种商品，{counts['recipes']} 条配方，"
        f"{counts['production_sites']} 个目录设施实例（{counts['catalogue_site_recipes']} 种配方）。"
        f"正式开局另读 {counts['historical_firms']} 家历史企业，并在未覆盖市场选厂。"
        "逐项数据见 [JSON](goods_recipe_margin_audit.json)。", "",
        "## 每批基价毛利", "",
        f"毛利率 =（全部产值 − 原料成本）÷ 全部产值。微利区间为 0% 至不足 {THIN_BP / 100:g}%，"
        "取自 standard_margin 的下限。工资按满员、标准工资率、无既往工坊工资计算。金额单位为生丁。", "",
    ]
    flagged = risk["negative"] + risk["thin"]
    if flagged:
        lines += [
            "末列固定投入价格与配方数量，只调整产出单价，列出重算参考工资后余量严格为正的最低整数价。", "",
            "| 配方 | 原料 | 产值 | 毛利 | 毛利率 | 扣参考工资后 | 目录设施 / 历史厂 | 基价 → 最低价 |",
            "|---|---:|---:|---:|---:|---:|---:|---:|",
        ]
    else:
        lowest = min(recipes.values(), key=lambda r: r["gross_margin_pct"])
        lines.append(f"毛利率最低的是{lowest['name_zh']}，为 {lowest['gross_margin_pct']:.2f}%。")
    for name in sorted(flagged, key=lambda k: recipes[k]["gross_margin_pct"]):
        r = recipes[name]
        floor = r["min_output_price_for_positive_after_wage_centimes"]
        price = report["goods"][next(iter(r["outputs_milli"]))]["base_price_centimes"]
        change = f"{price} → {floor}" if floor is not None else "联产品"
        lines.append(f"| {r['name_zh']} `{name}` | {r['input_centimes']:g} | {r['output_centimes']:g} | "
                     f"{r['gross_centimes']:g} | {r['gross_margin_pct']:.2f}% | {r['after_wage_centimes']:g} | "
                     f"{len(r['catalogue_sites'])} / {len(r['historical_firms'])} | {change} |")
    exposed = "、".join(f"`{firm}`（{recipes[r]['name_zh']}）"
                       for firm, r in sorted(comparison["exposed_historical_firms"].items()))
    seeds = "、".join(recipes[r]["name_zh"] for r in comparison["exposed_seed_recipes"])
    needed = comparison["base_only_hypothesis"]["minimum_seed_losses_required"]
    hypothesis = (f"若只考虑开局厂，且全由基价与参考工资解释，至少要有 {needed} 家增设厂（{seeds}）亏损。"
                  if seeds else "按当前目录基价和参考工资，增设候选中没有亏损配方。")
    observed = comparison["observed"]
    if observed is None:
        status = "未提供逐厂日结，无法从汇总确定厂型和持续天数。"
    else:
        groups = "、".join(f"{k} × {n}" for k, n in sorted(observed["by_recipe"].items()))
        status = (f"输入日结记录有 {observed['negative_margin']} 家 NegativeMargin。"
                  f"已归类 {groups or '无'}，未识别 {observed['unknown_firms']} 家。")
    change = report["price_effects"].get("oil_press")
    if change and "soap_works" in change["downstream"]:
        soap = change["downstream"]["soap_works"]
        lines += ["", f"单项临界价相互影响。植物油调到 {change['scenario_price']} 后，肥皂每批多花 "
                  f"{soap['extra_cost_centimes']:g}，毛利变为 {soap['gross_centimes']:g}，"
                  f"最低售价随之升至 {soap['min_output_price_for_positive_after_wage_centimes']}。"]
    lines += [
        "", f"倒挂 {len(risk['negative'])} 条，微利 {len(risk['thin'])} 条。"
        f"扣参考工资后为负的历史厂有 {exposed or '零家'}。增设候选中有{seeds or '零种'}。", "",
        f"任务给出的停工数为 {comparison['reported_negative_margin']} / {comparison['reported_plants']}。"
        f"{hypothesis}"
        "实际日结以当地售价减补货成本和工资判定 NegativeMargin，另有优先停工原因。" + status,
        "", "## 供需缺口", "",
        f"首次日结前，{counts['recipe_inputs']} 种输入的实产字段均初始化为零。"
        "开局生产线按正产能、正开工率和整批用工判断。库存和资源上限另计。", "",
        "| 口径 | 数量 | 商品 |", "|---|---:|---|",
    ]
    for label, key in [
        ("缺目录开局线", "inputs_without_catalogue_opening_line"),
        ("同时缺目录开局线和直接资源", "inputs_without_catalogue_line_or_district"),
        ("同时缺历史厂和直接资源", "inputs_without_historical_firm_or_district"),
        ("两类清单均无厂且无直接资源", "inputs_without_any_listed_site_or_district"),
        ("全球无技术来源", "unreachable_inputs"),
        ("要求逐道毛利为正后断供的输入", "inputs_blocked_at_base_prices"),
        ("含终端的全部受阻商品", "all_goods_blocked_at_base_prices"),
        ("无居民消费层级且无下游的配方产物", "orphan_recipe_outputs"),
        ("仅有资源，无居民消费层级且无下游", "orphan_resource_only_goods"),
    ]:
        lines.append(f"| {label} | {len(gaps[key])} | {names(gaps[key])} |")
    single = [f"{row['name_zh']}（{row['sole_district']['admin_id']}）" for row in report["goods"].values()
              if "sole_district" in row and row["required_by"]]
    lines += [
        "", "正式市场可通过作坊和小农补足未设专厂的来源。全球可达只检查配方和资源，不保证本地有货或能运达。"
        "只有一个正上限区县的输入有" + ("、".join(sorted(single)) or "零种") + "。", "",
        *[f"{report['goods'][g]['name_zh']}供给受阻会影响" +
          "、".join(recipes[k]["name_zh"] for k in report["goods"][g]["required_by"]) + "。"
          for g in gaps["inputs_blocked_at_base_prices"]], "",
        "消费按 household_demand_1900.json 分层。黑麦有居民需求。货运另收运费，军需品另有政府需求。"
        "若仅看目录正日需求，孤儿清单为" + names(gaps["orphan_outputs_by_catalogue_demand"]) + "。", "",
        "## 有居民但无资源区县的市场", "",
        f"按 c61783d2 的无行政地图口径复算 {counts['markets']} 个市场、{counts['districts']:,} 个区县。"
        f"{counts['markets_without_districts']} 个市场共 {counts['population_without_districts']:,} 人。"
        "区县按普查直绑、上级、同政体两度内最近城市、国内市场依次归属。", "",
    ]
    if report["markets_without_districts"]:
        lines += ["| 市场 ID | 政体 | 人口 | 原因 | 修复建议 |", "|---|---|---:|---|---|"]
        for row in report["markets_without_districts"]:
            lines.append(f"| `{row['market_id']}` | {row['polity_name_zh']} | {row['population']:,} | "
                         f"{row['reason']} | {row['recommendation']} |")
        lines += ["", "候选编号供边界核对。拆分须保持人口、土地和资源总量，避免重复分配。"]
    else:
        lines.append("全部居民市场均有资源区县归属。")
    lines += [
        "", "## 复算", "",
        "在仓库根目录运行 `python -B scripts/audit_goods_recipe_margins.py`。"
        "可选 `--stops 文件路径` 读取单日 JSON 中的 `enterprises.industry_daily_stops` 或该字典本身。"
        "运行 `python -B tests/test_goods_recipe_margins.py` 检查本审计。", "",
        f"目录基点 `{report['scope']['catalogue_reference']}`。口径见 `rust/strategic-host/src/` 下的 `formal_macro.rs`、`formal_macro/local.rs`、`formal_macro/resources.rs`、"
        "`resource_geography/endowments.rs`、`formal_enterprise/industry.rs`、"
        "`formal_enterprise/market_production.rs` 和 `formal_bootstrap/administration/markets.rs`。",
    ]
    return "\n".join(lines) + "\n"


def render(report):
    return (json.dumps(report, ensure_ascii=False, sort_keys=True, indent=2, allow_nan=False) + "\n",
            markdown(report))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--summary", action="store_true", help="Print current results without writing report files")
    parser.add_argument("--stops", type=Path, help="Optional single-day JSON snapshot or industry_daily_stops map")
    args = parser.parse_args()
    try:
        stops = None
        if args.stops:
            data = read(args.stops)
            stops = data["enterprises"]["industry_daily_stops"] if "enterprises" in data else data
        report = audit(stops)
        if args.summary:
            rows = report["recipes"].values()
            gaps = report["gaps"]
            print(json.dumps({
                "counts": report["counts"], "risk": report["risk"],
                "orphan_resource_only_goods": gaps["orphan_resource_only_goods"],
                "orphan_recipe_outputs": gaps["orphan_recipe_outputs"],
                "inputs_without_catalogue_line_or_district": gaps["inputs_without_catalogue_line_or_district"],
                "unreachable_inputs": gaps["unreachable_inputs"],
                "recipes_meeting_target": sum(r["risk"] == "positive" and r["after_wage_centimes"] > 0
                                              for r in rows),
                "min_gross_margin_pct": min(r["gross_margin_pct"] for r in rows),
                "min_after_wage_centimes": min(r["after_wage_centimes"] for r in rows),
                "observed": report["stop_comparison"]["observed"],
            }, ensure_ascii=False))
            return
        for suffix, content in zip((".json", ".md"), render(report)):
            path = REPORT.with_suffix(suffix)
            path.write_text(content, encoding="utf-8", newline="\n")
            print(path.relative_to(ROOT))
    except (OSError, KeyError, TypeError, ValueError, ArithmeticError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()


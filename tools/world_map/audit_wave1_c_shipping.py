#!/usr/bin/env python3
"""Validate the formal sea graph and draw the Wave 1-C shipping audit.

Usage (repository root):
    python3 tools/world_map/audit_wave1_c_shipping.py

Only the output directory is written. Geometry is an audit approximation, never
runtime navigation data. The dated capital roster supplies additional port
positions. The port graph does not measure city access or run Rust tests.
"""

from __future__ import annotations

import argparse
import csv
import json
import math
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TRANSPORT = "data/alpha/historical_transport_network_1900/"
EXPECTED_FIELDS = ["corridor_id", "origin_port", "destination_port", "origin_entity_id",
                   "destination_entity_id", "duration_days", "capacity_index", "mode", "confidence_bp"]


def read(root, path):
    return json.loads((root / path).read_text(encoding="utf-8"))


def key(name):
    slug = "_".join("".join(c if c.isalnum() else " " for c in name.lower()).split())
    return {"saint_petersburg_petrograd": "st_petersburg", "saint_petersburg": "st_petersburg",
            "constantinople": "istanbul", "calcutta": "kolkata", "canton": "guangzhou",
            "nanking": "nanjing", "hankow": "hankou", "christiania": "oslo",
            "saint_louis": "st_louis"}.get(slug, slug)


def node(row, side):
    return (row[f"{side}_entity_id"], key(row[f"{side}_port"]))


def distance_km(a, b):
    lon1, lat1, lon2, lat2 = map(math.radians, (*a, *b))
    h = math.sin((lat2-lat1)/2)**2 + math.cos(lat1)*math.cos(lat2)*math.sin((lon2-lon1)/2)**2
    return 12742 * math.asin(math.sqrt(min(1, max(0, h))))


def components(rows, omitted=()):
    graph = defaultdict(set)
    for row in rows:
        if row["corridor_id"] in omitted:
            continue
        a, b = node(row, "origin"), node(row, "destination")
        graph[a].add(b)
        graph[b].add(a)
    remaining, groups = set(graph), []
    while remaining:
        stack, seen = [min(remaining)], set()
        while stack:
            point = stack.pop()
            if point in seen:
                continue
            seen.add(point)
            stack.extend(graph[point] - seen)
        remaining -= seen
        groups.append(sorted(seen))
    return sorted(groups, key=lambda group: (-len(group), group))


def coordinates(root):
    result = {}
    for row in read(root, TRANSPORT + "map_identities.json")["places"]:
        if row[4] == "place" and row[5] <= "1900-01-01" < row[6]:
            result[key(row[1])] = (row[3], "map_identities.json:" + row[0])
    for polity in read(root, "data/world_map/historical/political_units_1900.json")["units"]:
        capital = polity.get("capital")
        if capital:
            result.setdefault(key(capital["name"]), (
                [capital["lon"], capital["lat"]], "political_units_1900.json:" + polity["id"]))
    # Gateway positions take precedence; record the exact source in the report.
    for name, source, point in read(root, TRANSPORT + "gateway_positions.json")["positions"]:
        result[key(name)] = (point, "gateway_positions.json:" + source)
    return result


def continent(point):
    """Approximate regions for the port count only. Ownership comes from the table."""
    if not point:
        return "Unknown"
    lon, lat = point
    if lon < -30:
        if lon < -150 and lat < 30:
            return "Oceania"
        if lat < 8 or (-79 < lon < -62 and lat < 12):
            return "South America"
        return "North America"
    if (lon > 130 and lat < 0) or (lon > 110 and lat < -12):
        return "Oceania"
    if lon > 60 or (lon >= 44 and 12 <= lat < 40):
        return "Asia"
    if lat < 35 or (lon < 12 and lat < 37):
        return "Africa"
    return "Europe"


def route_path(row, coords, meta):
    a, b = row["origin_port"], row["destination_port"]
    if key(a) not in coords or key(b) not in coords:
        return None
    route = meta["routes"][row["corridor_id"]]
    approaches = meta["port_approaches"]
    points = [coords[key(a)][0], *route.get("origin_approach", approaches.get(a, [])),
              *route["via"],
              *reversed(route.get("destination_approach", approaches.get(b, []))), coords[key(b)][0]]
    return [p for i, p in enumerate(points) if i == 0 or p != points[i-1]]


def split_dateline(points):
    """Keep a Pacific crossing at the map edge instead of drawing across Eurasia."""
    chunks = [[points[0]]]
    for (a, y1), (b, y2) in zip(points, points[1:]):
        if abs(b-a) <= 180:
            chunks[-1].append((b, y2))
            continue
        shifted = b + (360 if b < a else -360)
        edge = 180 if shifted > a else -180
        y = y1 + (y2-y1)*(edge-a)/(shifted-a)
        chunks[-1].append((edge, y))
        chunks.append([(-edge, y), (b, y2)])
    return chunks


def validate(root, meta):
    errors, limitations = [], []
    data = read(root, TRANSPORT + "transport_compact.json")
    baseline = meta["baseline_document"]
    if data["schema_id"] != "historical_transport_network_1900_compact_tables_v1":
        errors.append("Unknown runtime schema")
    if data["maritime_field_order"] != EXPECTED_FIELDS:
        errors.append("Maritime columns changed")
    for field in ("domestic_field_order", "river_field_order"):
        if data[field] != baseline[field]:
            errors.append(f"Changed transport columns: {field}")
    if data["river_rows"][:len(baseline["river_rows"])] != baseline["river_rows"]:
        errors.append("Original river corridors changed")
    old_count = len(baseline["maritime_rows"])
    assert old_count == 30, "Baseline must contain the original 30 records"
    if any(len(row) != len(EXPECTED_FIELDS) for row in data["maritime_rows"]):
        raise ValueError("Malformed maritime row width")
    rows = [dict(zip(EXPECTED_FIELDS, row)) for row in data["maritime_rows"]]
    old_rows = rows[:old_count]
    economy = read(root, "data/alpha/historical_world_economy_1900/countries_compact.json")
    ei = economy["field_order"].index("entity_id")
    legal = {r[ei] for r in economy["rows"]}
    gateway_members = {r[0]: set(r[-1]) for r in data["domestic_rows"]}
    crosswalk = read(root, "data/world_map/historical/major_economy_polity_crosswalk_1900.json")
    # Resolve the frozen pre-split roster by declared census successors.
    # Keep the old gateways, operating parameters and original sea service order.
    successors = crosswalk["census_roots"]
    domestic = {r[0]: r for r in data["domestic_rows"]}
    for entity, *stats, ports in baseline["domestic_rows"]:
        units = successors.get(entity, [entity])
        current = [domestic[u] for u in units if u in domestic]
        if len(current) != len(units) or any(sum(r[i + 1] for r in current) != stats[i] for i in range(6)):
            errors.append(f"Original domestic totals changed: {entity}")
        if len(units) == 1 and current:
            if current[0][7:9] != stats[6:] or not set(ports) <= set(current[0][-1]):
                errors.append(f"Original domestic access changed: {entity}")
    for row, original in zip(old_rows, baseline["maritime_rows"], strict=True):
        expected = dict(zip(EXPECTED_FIELDS, original, strict=True))
        for side in ("origin", "destination"):
            field = side + "_entity_id"
            if expected[field] in successors:
                matches = [u for u in successors[expected[field]]
                           if expected[side + "_port"] in gateway_members.get(u, set())]
                if len(matches) == 1:
                    expected[field] = matches[0]
        if row != expected:
            errors.append(f"Original maritime service changed: {expected['corridor_id']}")
    polity_to_entity = {e: e for e in legal}
    for binding in crosswalk["records"]:
        for polity in binding["polity_ids"]:
            polity_to_entity[polity] = binding["economy_entity_id"]
    identities = {key(r[1]): r for r in read(root, TRANSPORT + "map_identities.json")["places"]
                  if r[4] == "place" and r[5] <= "1900-01-01" < r[6]}
    coords, seen_ids, seen_pairs, details, paths = coordinates(root), set(), set(), [], {}
    for i, row in enumerate(rows):
        rid = row["corridor_id"]
        if rid in seen_ids:
            errors.append(f"Duplicate corridor ID: {rid}")
        seen_ids.add(rid)
        pair = tuple(sorted((node(row, "origin"), node(row, "destination"))))
        if pair[0] == pair[1] or pair in seen_pairs:
            errors.append(f"Self-loop or duplicate undirected service: {rid}")
        seen_pairs.add(pair)
        if row["mode"] != "steamship":
            errors.append(f"Non-steamship row: {rid}")
        if not (isinstance(row["duration_days"], int) and row["duration_days"] > 0 and
                isinstance(row["capacity_index"], int) and 0 < row["capacity_index"] <= 100 and
                isinstance(row["confidence_bp"], int) and 0 <= row["confidence_bp"] <= 10000):
            errors.append(f"Invalid operational values: {rid}")
        for side in ("origin", "destination"):
            entity, name = row[side + "_entity_id"], row[side + "_port"]
            if entity not in legal:
                errors.append(f"Unknown runtime economic entity: {rid}/{entity}")
            if i >= old_count:
                if name not in gateway_members.get(entity, set()):
                    errors.append(f"New port/entity not an existing gateway pair: {rid}/{name}/{entity}")
                identity = identities.get(key(name))
                if identity and identity[7] and polity_to_entity.get(identity[7]) != entity:
                    errors.append(f"Map polity conflicts with endpoint entity: {rid}/{name}")
                if key(name) not in coords:
                    errors.append(f"New endpoint lacks approved coordinates: {rid}/{name}")
        specification = meta["routes"].get(rid)
        if specification is None:
            errors.append(f"Missing route audit geometry: {rid}")
            continue
        if i >= old_count and (not specification["sources"] or any(
                s not in meta["sources"] for s in specification["sources"])):
            errors.append(f"Missing historical source: {rid}")
        path = route_path(row, coords, meta)
        detail = {**row, "new": i >= old_count, "group": specification["group"]}
        if path is None:
            detail.update(distance_status="NOT_EVALUATED_LEGACY_COORDINATE_GAP", estimated_sea_km=None,
                          straight_line_km=None, average_service_knots=None)
            limitations.append(f"{rid}: {row['origin_port']} — {row['destination_port']}: legacy coordinate gap")
        else:
            if any(len(p) != 2 or not all(math.isfinite(x) for x in p) or
                   not -180 <= p[0] <= 180 or not -90 <= p[1] <= 90 for p in path):
                errors.append(f"Invalid coordinates: {rid}")
            length = sum(distance_km(a, b) for a, b in zip(path, path[1:]))
            chord = distance_km(path[0], path[-1])
            knots = length / 1.852 / (row["duration_days"] * 24)
            if length + 0.01 < chord or not 1 <= knots <= 24:
                errors.append(f"Implausible distance/duration: {rid}: {length:.0f} km / {knots:.2f} knots")
            band = meta["distance_bands_km"].get(rid)
            if band and not band[0] <= length <= band[1]:
                errors.append(f"Route outside coarse sea-distance range: {rid}: {length:.0f} not {band}")
            detail.update(distance_status="ESTIMATE_CHECKED", estimated_sea_km=round(length),
                          straight_line_km=round(chord), average_service_knots=round(knots, 2),
                          coordinate_sources=[coords[key(row[s + '_port'])][1] for s in ('origin', 'destination')])
            paths[rid] = path
        details.append(detail)
    if set(meta["routes"]) != seen_ids:
        errors.append("Route audit IDs do not match runtime rows")
    unknown = {r["corridor_id"] for r in details if r["estimated_sea_km"] is None}
    if unknown != set(meta["legacy_unlocated_routes"]):
        errors.append("Unexpected change in legacy coordinate gaps")
    groups = {r["group"] for r in details if r["new"]}
    if not set(meta["required_route_groups"]) <= groups:
        errors.append("Missing required ocean service family")
    before, after = components(old_rows), components(rows)
    if len(after) != 1:
        errors.append(f"Sea graph is disconnected: {len(after)} components")
    port_regions = {}
    for row in rows:
        for side in ("origin", "destination"):
            n = node(row, side)
            point = coords.get(key(row[side + "_port"]), (None,))[0]
            port_regions[n] = continent(point)
    if set(port_regions.values()) != {"Europe", "Asia", "Africa", "North America", "South America", "Oceania"}:
        errors.append("Six-continent port coverage missing")
    # These are geography assertions, independent of the graph connectivity test.
    if not any(28 <= y <= 32 and 32 <= x <= 34 for x, y in paths["sea:041"]):
        errors.append("Port Said–Bombay path omits Suez")
    cape = paths["sea:056"]
    if not any(10 <= x <= 30 and y < -34.5 for x, y in cape) or any(30 < x < 35 and 28 < y < 32 for x, y in cape):
        errors.append("Cape alternative does not round southern Africa, or incorrectly uses Suez")
    if not any(y < -51 for x, y in paths["sea:057"]):
        errors.append("Liverpool–Valparaiso must round South America; no 1900 Panama shortcut")
    for rid in ("sea:023", "sea:047", "sea:048"):
        chunks = split_dateline(paths[rid])
        if len(chunks) < 2 or any(abs(b[0]-a[0]) > 180 for c in chunks for a, b in zip(c, c[1:])):
            errors.append(f"Pacific dateline split failed: {rid}")
    report = {
        "status": "FAIL" if errors else ("PASS_WITH_LEGACY_COORDINATE_GAPS" if unknown else "PASS"),
        "scope": "Undirected formal maritime_rows only; no domestic/rail fallback, no 298-city recomputation, no Rust execution",
        "baseline_commit": meta["baseline_commit"],
        "before": {"routes": old_count, "ports": sum(map(len, before)), "components": len(before),
                   "component_sizes": list(map(len, before))},
        "after": {"routes": len(rows), "added_routes": len(rows)-old_count, "ports": len(port_regions),
                  "components": len(after), "component_sizes": list(map(len, after)),
                  "located_routes": len(paths), "new_routes_distance_checked": sum(r['new'] and r['estimated_sea_km'] is not None for r in details),
                  "ports_by_continent": dict(sorted(Counter(port_regions.values()).items()))},
        "errors": errors, "limitations": limitations,
        "method": "Haversine sums along declared estimated sea waypoints; 1–24 knot broad plausibility envelope (elapsed service includes port calls), coarse distance bands for principal corridors; canal/cape/dateline constraints. Not bathymetric or QWG navigation validation.",
        "distance_band_basis": meta["distance_band_basis"],
        "operating_parameters": "New duration/capacity/confidence values are scenario estimates, not measured schedules or throughput.",
        "deferred_rust_test": meta["deferred_rust_test"],
        "routes": details, "sources": meta["sources"],
    }
    return report, paths, coords


def draw(root, output, report, paths, coords):
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.patches import Polygon
    from matplotlib.lines import Line2D
    plt.rcParams.update({"font.family": "DejaVu Sans", "font.size": 10})
    fig = plt.figure(figsize=(24, 14), facecolor="#f7f9fb")
    fig.text(.035, .953, "WWO  /  1900 OCEAN SHIPPING", fontsize=27, weight="bold", color="#142c45")
    fig.text(.035, .921, "Wave 1-C · Formal steamship services · Existing registered gateways", fontsize=13, color="#476179")
    b, a = report["before"], report["after"]
    fig.text(.965, .951, f"{b['routes']} → {a['routes']} routes     |     {b['ports']} → {a['ports']} ports     |     {b['components']} → {a['components']} components",
             ha="right", fontsize=15, color="#174c73", weight="bold")
    ax = fig.add_axes([.035, .235, .93, .65], facecolor="#e9f3f8")
    coast = read(root, "data/world_map/world_coastlines.json")
    for feature in coast["features"]:
        if feature["name"] == "Antarctica":
            continue
        for polygon in feature["polygons"]:
            ax.add_patch(Polygon(polygon["outer"], closed=True, facecolor="#d6ddda", edgecolor="none", zorder=1))
    colors = {"existing": "#8babc2", "new": "#1466a1", "cape": "#d17b29"}
    for row in sorted(report["routes"], key=lambda r: (r["new"], r["group"] == "cape")):
        rid = row["corridor_id"]
        if rid not in paths:
            continue
        color = colors["cape" if row["group"] == "cape" else "new" if row["new"] else "existing"]
        for chunk in split_dateline(paths[rid]):
            x, y = zip(*chunk)
            ax.plot(x, y, color=color, lw=1.1 if row["new"] else .75, alpha=.82 if row["new"] else .65,
                    linestyle=(0, (4, 2)), zorder=3 if row["new"] else 2)
    names = {r[s + "_port"] for r in report["routes"] for s in ("origin", "destination")}
    for name in sorted(names):
        if key(name) in coords:
            x, y = coords[key(name)][0]
            ax.scatter(x, y, s=17, color="#174c73", edgecolor="white", linewidth=.5, zorder=5)
    labels = {
        "New York": (-81, 35), "Liverpool": (-19, 61), "London": (0, 59),
        "Marseille": (-1, 42), "Port Said": (38, 30), "Bombay": (59, 20),
        "Shanghai": (107, 31), "Yokohama": (148, 31), "Vancouver": (-138, 57),
        "San Francisco": (-141, 27), "Sydney": (161, -29), "Melbourne": (138, -47),
        "Rio de Janeiro": (-32, -19), "Buenos Aires": (-65, -40), "Valparaiso": (-87, -26),
    }
    for name, target in labels.items():
        point = coords[key(name)][0]
        ax.annotate(name, point, target, fontsize=10, color="#17354e", weight="medium",
                    arrowprops={"arrowstyle": "-", "color": "#7b8e9a", "lw": .65},
                    bbox={"facecolor": "#f7f9fb", "edgecolor": "none", "pad": 1.3, "alpha": .88}, zorder=7)
    ax.annotate("Cape passage", (20, -37), (35, -51), color="#a15d1b", fontsize=10,
                arrowprops={"arrowstyle": "-", "color": "#c67b33", "lw": .8}, zorder=7)
    ax.text(-169, -51, "Pacific paths wrap at ±180°\nNo Panama Canal in the 1900 snapshot", fontsize=10, color="#4b657c")
    ax.set(xlim=(-180, 180), ylim=(-59, 75), xlabel="Longitude", ylabel="Latitude")
    ax.set_xticks(range(-180, 181, 30)); ax.set_yticks(range(-45, 76, 15))
    ax.grid(alpha=.22, color="#8fa6b8", lw=.6)
    for spine in ax.spines.values():
        spine.set_color("#b7c7d1")
    ax.legend(handles=[Line2D([0],[0],color=colors[k],lw=2,ls="--",label=label) for k,label in
                       [("existing","Original services"),("new","Added services"),("cape","Added Cape alternative")]],
              loc="lower center", bbox_to_anchor=(.51, -.15), ncol=3, frameon=False, fontsize=11)
    fig.text(.035,.133,"DATA CHECKS",fontsize=12,weight="bold",color="#17354e")
    fig.text(.035,.105,f"{a['added_routes']}/{a['added_routes']} new routes: valid entity + gateway membership + registered coordinates\n"
             f"All {a['routes']} sea services form one connected graph across six continents.",fontsize=11,color="#476179",linespacing=1.65)
    fig.text(.52,.133,"GEOGRAPHIC LIMITS",fontsize=12,weight="bold",color="#17354e")
    fig.text(.52,.105,f"{a['located_routes']}/{a['routes']} routes drawn and distance-checked.\n"
             "Paths approximate service corridors and intermediate calls.",fontsize=11,color="#476179",linespacing=1.65)
    fig.text(.035,.047,"Estimated sea corridors and elapsed service times; waypoint labels do not create runtime ports."
             "  Distances are audit estimates, not navigation tracks.\n"
             "Land silhouette: existing Natural Earth 1:110m data (public domain); no historical borders asserted."
             "  Sources and per-route results: wave1_c_shipping_audit.json / wave1_c_shipping_distances.csv.",
             fontsize=9.5,color="#647b8e",linespacing=1.6)
    image = output / "wave1_c_global_shipping_map.png"
    fig.savefig(image, dpi=240, facecolor=fig.get_facecolor())
    plt.close(fig)
    return image


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--output", type=Path, default=ROOT / "local-artifacts/world-data-audit/wave1")
    parser.add_argument("--no-plot", action="store_true")
    args = parser.parse_args()
    meta = read(args.root, "tools/world_map/wave1_c_shipping_audit_data.json")
    report, paths, coords = validate(args.root, meta)
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "wave1_c_shipping_audit.json").write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n")
    fields = ["corridor_id", "origin_port", "destination_port", "new", "group", "duration_days",
              "estimated_sea_km", "straight_line_km", "average_service_knots", "distance_status"]
    with (args.output / "wave1_c_shipping_distances.csv").open("w", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, fieldnames=fields, extrasaction="ignore")
        writer.writeheader(); writer.writerows(report["routes"])
    print(json.dumps({k:report[k] for k in ("status", "before", "after", "errors", "limitations")}, indent=2))
    if report["errors"]:
        raise SystemExit(1)
    if not args.no_plot:
        print(draw(args.root, args.output, report, paths, coords))


if __name__ == "__main__":
    main()

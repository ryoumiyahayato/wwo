#!/usr/bin/env python3
"""Compare two formal-state city endpoint exports and draw the Wave 1-C maps.

Export with `wwo-formal-state export-city-transport-nodes` from each revision.
Run this script from the revised checkout with the two export filenames.
"""

import argparse
import json
import subprocess
import sys
from collections import defaultdict
from datetime import date
from pathlib import Path

from audit_wave1_c_shipping import ROOT, TRANSPORT, coordinates, key, node, read, route_path, split_dateline

sys.path.insert(0, str(ROOT / "rust/strategic-host/tools"))
from build_city_transport_inputs import EXCLUDED_CITIES, nearest_city, procedural_city_radius_m, read_roster

BASE = "407245ff3e9b79ddcef09d83597b686a045b655c"
OPENING = date(1900, 1, 1)
BACKGROUND = "#f5f2eb"
INK = "#182e36"
SEA = "#3f7796"
RAIL = "#a94b29"
LAND = "#e1ded0"

# WGS84 harbor display points, rounded from NGA World Port Index. The legacy
# routes preserve their gameplay records. These waypoints are for this map only.
# https://msi.nga.mil/Publications/WPI
LEGACY_HARBORS = {
    "callao": (-77.15, -12.05),
    "cartagena": (-75.52, 10.41),
    "la_guaira": (-66.93, 10.60),
    "zanzibar": (39.19, -6.16),
}
LEGACY_WAYPOINTS = {
    "sea:017": [(69.5, 16.0), (53, 4), (44, -4), (40.1, -5.0),
                (39.45, -5.55), (39.12, -5.84), (39.12, -6.17)],
    "sea:027": [(-80.8, -15.0), (-77.8, -23), (-75.3, -32), (-72, -33.1)],
    "sea:028": [(-76.8, 11.2), (-74.2, 18.9), (-73.85, 19.85), (-73.45, 21.15),
                (-73.2, 23.5),
                (-74.8, 29), (-74.3, 37.5)],
    "sea:029": [(-66.5, 12), (-67.85, 17.5), (-67.9, 19.7), (-70.8, 26),
                (-72.5, 33), (-73.7, 38)],
}


def read_base(name):
    return json.loads(subprocess.check_output(["git", "show", f"{BASE}:{TRANSPORT}{name}"], cwd=ROOT))


def groups(edges, vertices=()):
    adjacency = defaultdict(set, {v: set() for v in vertices})
    for a, b in edges:
        adjacency[a].add(b)
        adjacency[b].add(a)
    remaining = set(adjacency)
    result = []
    while remaining:
        todo = [remaining.pop()]
        size = 0
        while todo:
            new = adjacency[todo.pop()] & remaining
            remaining.difference_update(new)
            todo.extend(new)
            size += 1
        result.append(size)
    return sorted(result, reverse=True)


def rail_end(row, side):
    return row[f"{side}_entity_id"], key(row[f"{side}_city"])


def runtime_endpoints(filename, rail):
    exports = json.loads(filename.read_bytes())
    rows = defaultdict(list)
    for r in exports:
        if r["mode"] == "rail":
            rows[r["segment_id"]].append(r)
    formal = {rid: pair for rid, pair in rows.items() if not pair[0]["prototype_only"]}
    expected = {r["id"] for r in rail}
    if set(formal) != expected:
        raise ValueError(f"Rust rail IDs and formal table differ: extra {set(formal) - expected}, missing {expected - set(formal)}")
    physical = set()
    for rid, pair in rows.items():
        ends = frozenset(r["node_id"] for r in pair)
        if len(pair) != 2 or len(ends) != 2 or ends in physical:
            raise ValueError(f"Duplicate or invalid Rust rail edge {rid}")
        physical.add(ends)
    return exports, formal, len(rows)


def summary(cities, rows, formal, total, rail_rows, sea, coords):
    rail_edges = []
    rail_pairs = set()
    endpoints = {}
    for row in rail_rows:
        edge = tuple(rail_end(row, k) for k in ("origin", "destination"))
        profile = row["profile"]
        if (edge[0] == edge[1] or not date.fromisoformat(row["opened_on"]) <= OPENING
                or min(profile["travel_minutes"], profile["capacity_units"]) <= 0 or not row["source"]):
            raise ValueError(f"Invalid formal railway {row['id']}")
        pair = frozenset(edge)
        if pair in rail_pairs:
            raise ValueError(f"Duplicate formal railway pair {row['id']}")
        rail_pairs.add(pair)
        rail_edges.append(edge)
        # The export uses segment direction. A promoted prototype can retain the reverse direction.
        native = {r["node_id"].split(":")[-1]: r["point"] for r in formal[row["id"]]}
        for end, side in zip(edge, ("origin", "destination")):
            fallback = row.get(f"{side}_point") or coords[end[1]][0]
            endpoints[end] = native.get(end[1], fallback)

    sea_edges = [(node(row, "origin"), node(row, "destination")) for row in sea]
    for end in {v for e in sea_edges for v in e}:
        endpoints.setdefault(end, coords[end[1]][0])

    rail_groups = groups([tuple(r["node_id"] for r in pair) for pair in formal.values()])
    if rail_groups != groups(rail_edges):
        raise ValueError("Named railway components differ from the physical Rust graph")

    assigned = defaultdict(set)
    for r in rows:
        if not r["prototype_only"]:
            match = nearest_city(r["point"], cities)
            if match:
                assigned[match[1]].add(r["mode"])

    combined = rail_edges + sea_edges
    # Project the formal rail/steamship graph onto the 298 cities while keeping
    # other ports and waystations as through nodes. Cities without a direct
    # endpoint in this graph remain singleton components.
    city_vertices = {city["city_id"] for city in cities}
    links = list(combined)
    for endpoint, point in endpoints.items():
        match = nearest_city(point, cities)
        if match:
            links.append((match[1], endpoint))
    network_vertices = set(endpoints)
    projected = groups(links, city_vertices)
    empty_groups = len(projected) - len(groups(links, network_vertices))
    return {
        "formal_rail_segments": len(rail_edges),
        "runtime_rail_segments_including_prototype": total,
        "formal_endpoint_city_ids": sorted(assigned),
        "rail_city_ids": sorted(k for k, modes in assigned.items() if "rail" in modes),
        "rail_components": rail_groups,
        "sea_components": groups(sea_edges),
        "rail_sea_components": groups(combined),
        "rail_sea_components_with_298_cities": len(projected),
        "rail_sea_cities_without_a_rail_or_steamship_endpoint": empty_groups,
    }, endpoints, rail_edges


def land(ax, coast, box):
    from matplotlib.collections import PolyCollection
    ax.set_facecolor("#eaf0f0")
    ax.add_collection(PolyCollection(coast, facecolor=LAND, edgecolor="none"))
    ax.set(xlim=box[:2], ylim=box[2:])
    ax.tick_params(labelsize=7, length=0, colors="#687981")
    ax.grid(color="#c6cfcf", linewidth=.35, alpha=.6)
    for spine in ax.spines.values():
        spine.set_color("#c4ccc8")


def save_png(fig, output):
    from PIL import Image
    fig.savefig(output, dpi=245)
    with Image.open(output) as image:
        indexed = image.convert("RGB").quantize(colors=256)
    indexed.save(output, optimize=True)


def draw_map(output, coast, ep, rail, sea_paths):
    import matplotlib.pyplot as plt
    from matplotlib.collections import LineCollection
    from matplotlib.lines import Line2D

    fig = plt.figure(figsize=(20, 12), facecolor=BACKGROUND)
    fig.text(.06, .94, "Railways and steamship services in 1900", fontsize=32, weight="bold", color=INK)
    fig.text(.06, .895, f"WWO opening on 1 January 1900  •  {len(rail)} documented rail segments and {len(sea_paths)} formal steamship services",
             fontsize=14, color=INK)
    panels = [
        (fig.add_axes([.06, .365, .88, .483]), (-180, 180, -58, 75), None),
        (fig.add_axes([.06, .115, .275, .184]), (-12, 25, 36, 57), "Western and Central Europe"),
        (fig.add_axes([.365, .115, .27, .184]), (-102, -64, 27, 51), "Eastern North America"),
        (fig.add_axes([.665, .115, .275, .184]), (111, 146, 26, 45), "North China and Japan"),
    ]
    for ax, box, title in panels:
        land(ax, coast, box)
        ax.add_collection(LineCollection([c for p in sea_paths for c in split_dateline(p)], colors=SEA,
                                         linewidths=.9 if title else .75, linestyles=(0, (4, 2)), alpha=.55))
        ax.add_collection(LineCollection([(ep[a], ep[b]) for a, b in rail], colors=RAIL,
                                         linewidths=1.65 if title else 1.25, alpha=.92, zorder=3))
        points = {tuple(ep[v]) for edge in rail for v in edge}
        ax.scatter(*zip(*points), s=8 if title else 5, color=RAIL, zorder=4, linewidths=0)
        gateways = {tuple(p[i]) for p in sea_paths for i in (0, -1)}
        ax.scatter(*zip(*gateways), s=12, facecolor=BACKGROUND, edgecolor=SEA, linewidths=.5, zorder=5)
        if title:
            ax.set_title(title, fontsize=11, color=INK, loc="left", pad=6, weight="bold")
    world = panels[0][0]
    for end, label, offset in [
        (("russian_empire", "irkutsk"), "Irkutsk", (-8, 13)),
        (("russian_empire", "vladivostok"), "Vladivostok", (9, 9)),
        (("united_states_1900", "chicago"), "Chicago", (8, 8)),
        (("cshapes_gw_750", "bombay"), "Bombay", (-38, -12)),
        (("cshapes_gw_561", "cape_town"), "Cape Town", (5, -13)),
        (("argentina_1900", "buenos_aires"), "Buenos Aires", (6, -12)),
        (("australia_colonies_1900", "sydney"), "Sydney", (8, -3)),
    ]:
        world.annotate(label, ep[end], offset, textcoords="offset points", fontsize=8,
                       color=INK, zorder=7, arrowprops={"arrowstyle": "-", "lw": .45, "color": "#63777a"})
    fig.legend(handles=[
        Line2D([], [], color=RAIL, lw=1.8, label="Named railway"),
        Line2D([], [], color=SEA, lw=1.4, ls="--", label="Formal steamship service"),
        Line2D([], [], marker="o", markeredgecolor=SEA, markerfacecolor=BACKGROUND, linestyle="", label="Sea gateway"),
    ], loc="lower left", bbox_to_anchor=(.055, .319), frameon=False, ncol=3, labelcolor=INK, fontsize=10)
    fig.text(.06, .052, "Rail links join settlement display points. Dashed sea lines use schematic waypoints. Land silhouette from Natural Earth.",
             color="#455966", fontsize=10)
    save_png(fig, output)
    plt.close(fig)


def draw_coverage(output, coast, cities, before, after):
    import matplotlib.pyplot as plt
    from matplotlib.lines import Line2D

    fig = plt.figure(figsize=(19, 12), facecolor=BACKGROUND)
    fig.text(.07, .939, "Formal transport access across 298 frozen cities", fontsize=30, weight="bold", color=INK)
    b, a = (len(p["formal_endpoint_city_ids"]) for p in (before, after))
    r0, r1 = (len(p["rail_city_ids"]) for p in (before, after))
    fig.text(.07, .895, f"Any formal endpoint  {b}/298 → {a}/298   ({b/298:.1%} → {a/298:.1%})     •     Railway endpoint  {r0}/298 → {r1}/298",
             fontsize=15, color=INK)
    for y, state, name in [(.505, before, "Baseline"), (.13, after, "Expanded railway network")]:
        ax = fig.add_axes([.07, y, .86, .327])
        land(ax, coast, (-180, 180, -57, 75))
        rail, covered = map(set, (state["rail_city_ids"], state["formal_endpoint_city_ids"]))
        categories = [([], "#9ca9a9"), ([], SEA), ([], RAIL)]
        for city in cities:
            k = city["city_id"]
            categories[2 if k in rail else 1 if k in covered else 0][0].append(city["point"])
        for i, (pts, color) in enumerate(categories):
            if pts:
                ax.scatter(*zip(*pts), s=17 if i else 12, color=color, alpha=.9 if i else .66,
                           edgecolor=BACKGROUND, linewidth=.26, zorder=2+i)
        ax.set_title(name, color=INK, loc="left", fontsize=13, weight="bold", pad=6)
    fig.legend(handles=[Line2D([], [], marker="o", markersize=6, linestyle="", color=c, label=t) for c,t in [
        (RAIL, "Formal rail access"), (SEA, "Other formal endpoint"), ("#9ca9a9", "No formal endpoint")
    ]], loc="lower left", bbox_to_anchor=(.062, .063), frameon=False, ncol=3, labelcolor=INK, fontsize=10)
    fig.text(.07, .044, "An endpoint is assigned to the nearest frozen city within its existing city-generation radius. Paris and New York retain their authored inputs.",
             color="#455966", fontsize=10)
    save_png(fig, output)
    plt.close(fig)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before_nodes", type=Path)
    parser.add_argument("after_nodes", type=Path)
    parser.add_argument("--output", type=Path, default=ROOT / "local-artifacts/world-data-audit/wave1")
    args = parser.parse_args()
    roster = read_roster()
    cities = [dict(c, search_radius_m=procedural_city_radius_m(c["selected_observation"]["population_value"]))
              for c in roster["candidates"] if c.get("batch") in (7, 8, 9) and c["city_id"] not in EXCLUDED_CITIES]
    if len(cities) != 298 or roster["reference_date"] != OPENING.isoformat() or roster["status"] != "frozen":
        raise ValueError("Unexpected frozen city roster")
    coords = coordinates(ROOT)
    coords.update({k: (p, "NGA World Port Index") for k, p in LEGACY_HARBORS.items()})
    compact = read(ROOT, TRANSPORT + "transport_compact.json")
    if compact["maritime_rows"] != read_base("transport_compact.json")["maritime_rows"]:
        raise ValueError("The 58 formal sea rows changed")
    sea = [dict(zip(compact["maritime_field_order"], row, strict=True)) for row in compact["maritime_rows"]]
    meta = read(ROOT, "tools/world_map/wave1_c_shipping_audit_data.json")
    for rid, points in LEGACY_WAYPOINTS.items():
        meta["routes"][rid]["via"] = points
    sea_paths = [route_path(r, coords, meta) for r in sea]
    sea_groups = groups([(node(r, "origin"), node(r, "destination")) for r in sea])
    if len(sea_paths) != 58 or any(p is None for p in sea_paths) or len(sea_groups) != 1:
        raise ValueError("Expected 58 located sea services in one graph")
    older = read_base("international_rail.json")
    newer = read(ROOT, TRANSPORT + "international_rail.json") + read(ROOT, TRANSPORT + "named_rail.json")
    before, _, _ = summary(cities, *runtime_endpoints(args.before_nodes, older), older, sea, coords)
    after, points, rails = summary(cities, *runtime_endpoints(args.after_nodes, newer), newer, sea, coords)
    if not set(before["formal_endpoint_city_ids"]) <= set(after["formal_endpoint_city_ids"]):
        raise ValueError("A previously covered city lost formal endpoint access")
    for label, state in (("before", before), ("after", after)):
        print(label, json.dumps({k: len(v) if k.endswith("_city_ids") else v for k, v in state.items()}))
    coast = [p["outer"] for f in read(ROOT, "data/world_map/world_coastlines.json")["features"]
             if f["name"] != "Antarctica" for p in f["polygons"]]
    args.output.mkdir(parents=True, exist_ok=True)
    draw_map(args.output / "wave1_c_global_rail_shipping_map.png", coast, points, rails, sea_paths)
    draw_coverage(args.output / "wave1_c_city_coverage_before_after.png", coast, cities, before, after)


if __name__ == "__main__":
    main()

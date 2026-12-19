#!/usr/bin/env python3
"""Prepare real administrative geography and plot the native Wave 9-B snapshots.

Preparation reuses the released map's polity catalogue and the production
AdministrativeLayer source-polygon builder. It creates a source-only catalogue,
which the existing headless loader supports. Native office-seat registrations
are preserved with any neighboring-district geometry discrepancy disclosed.
It never manufactures QWG pixels.

Examples (from the repository root)::

    python tools/world_data/plot_wave9_b.py --prepare \
        --base-world rust/data/maps/regional-2026-11-14/world.json
    WWO_WAVE9_CATALOGUE=local-artifacts/world-data-audit/wave9/inputs/world.json \
        WWO_WAVE9_EXPORT_DIR=local-artifacts/world-data-audit/wave9 \
        cargo test --manifest-path rust/strategic-host/Cargo.toml --lib \
        wave9_b_native_180_day_preview -- --ignored --nocapture
    python tools/world_data/plot_wave9_b.py

The source-only previews show the existing district polygons, including their
documented historical/modern reference limits. Only the game renderer applies
the authoritative QWG coastline at every zoom level.
"""
from __future__ import annotations

import argparse
import gzip
import json
import os
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_OUTPUT = ROOT / "local-artifacts/world-data-audit/wave9"
CORE_PLACES = (
    "place:london", "place:paris", "place:berlin", "place:new_york",
    "place:shanghai", "place:tokyo",
)


def read(path):
    with Path(path).open(encoding="utf-8") as stream:
        return json.load(stream)


def write(path, value):
    Path(path).write_text(json.dumps(value, ensure_ascii=False, separators=(",", ":")),
                          encoding="utf-8")


def link_or_copy(source, destination):
    """Stage an immutable runtime asset without copying installed map packs."""
    source, destination = Path(source).resolve(), Path(destination)
    destination.parent.mkdir(parents=True, exist_ok=True)
    if destination.exists():
        if destination.samefile(source):
            return "linked"
        destination.unlink()
    try:
        os.link(source, destination)  # Works without symlink privileges on Windows.
        return "linked"
    except OSError:
        if source.stat().st_size > 32 * 1024 * 1024:
            raise RuntimeError(f"Cannot hard-link large existing asset ({source.stat().st_size} bytes): {source}")
        shutil.copyfile(source, destination)
        return "copied"


def stage_runtime_data(destination, catalogue):
    """Use native load_from with current/calibration population and exact maps."""
    source = Path(os.environ.get("WWO_DATA_DIR", ROOT / "data")).resolve()
    population = source / "historical_population_1900"
    manifest = read(population / "runtime-manifest.json")
    versions = manifest["versions"]
    files = {"runtime-manifest.json"}

    def opening_chain(version):
        entry = versions[str(version)]
        name = entry["opening"]
        if Path(name).name != name or not name.endswith(".json"):
            raise ValueError("invalid runtime population asset path")
        if name in files:
            return
        files.add(name)
        parent = read(population / name).get("inherits")
        if parent is not None:
            if not 0 < parent < version:
                raise ValueError("invalid runtime population inheritance")
            opening_chain(parent)

    for version in (manifest["current_version"], manifest["market_calibration_version"]):
        opening_chain(version)
        files.update(versions[str(version)].values())
    # These small native catalogues serve population/ideology provenance readers.
    # The archival collection and unused historical opening versions are not copied.
    files.update(("cities_1900.jsonl.gz", "geography_1900.jsonl.gz",
                  "population_1900.jsonl.gz", "demography_1900.jsonl.gz",
                  "sources.json", "structure_coverage_1900.json",
                  "collections/pop_traits/sources.json", "collections/pop_traits/traits.jsonl"))
    data = destination / "data"
    stages = {"linked_files": 0, "copied_files": 0, "copied_bytes": 0,
              "population_asset_bytes": 0, "city_model_asset_bytes": 0}
    for name in sorted(files):
        path = population / name
        size = path.stat().st_size
        mode = link_or_copy(path, data / "historical_population_1900" / name)
        stages[mode + "_files"] += 1
        stages["population_asset_bytes"] += size
        if mode == "copied":
            stages["copied_bytes"] += size
    # Keep the native absence of optional installed city plans. When present,
    # reuse their real files; no generated construction slots are introduced.
    models = source / "city-models"
    if models.is_dir():
        for path in sorted(models.rglob("*")):
            if path.is_file():
                size = path.stat().st_size
                mode = link_or_copy(path, data / "city-models" / path.relative_to(models))
                stages[mode + "_files"] += 1
                stages["city_model_asset_bytes"] += size
                if mode == "copied":
                    stages["copied_bytes"] += size
    installed_map = data / "maps/regional-2026-11-14/world.json"
    mode = link_or_copy(catalogue, installed_map)
    stages[mode + "_files"] += 1
    if mode == "copied":
        stages["copied_bytes"] += catalogue.stat().st_size
    stages["catalogue_bytes"] = catalogue.stat().st_size
    water = Path("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg")
    if (source / water).is_file():
        mode = link_or_copy(source / water, data / water)
        stages[mode + "_files"] += 1
        if mode == "copied":
            stages["copied_bytes"] += (source / water).stat().st_size
    stages["source_data_directory"] = str(source)
    return stages


def reconcile_opening_seats(world):
    """Honor existing native office registrations, keeping source geometry intact."""
    source_path = ROOT / "data/world_map/historical/government_offices_1900.json"
    rows = {row["admin_id"]: row for row in world["admin"] if row.get("admin_id")}
    registry = world["admin_id_registry"]
    changes = []
    for office in read(source_path)["governments"]:
        seat, district = office["seat"], office["district"]
        previous = world["administrative_places"].get(seat)
        if previous is None:
            continue  # Do not manufacture new map places for an absent seat.
        registered = registry[district]
        if previous == registered:
            continue
        if previous not in rows or registered not in rows or rows[registered]["id"] != district:
            raise ValueError(f"native office seat references an inactive district: {seat}")
        polity = office["polity"]
        if any(rows[key]["registration"]["polity_id"].removeprefix("state:") != polity
               for key in (previous, registered)):
            raise ValueError(f"native office seat would cross a polity boundary: {seat}")
        changes.append({"seat": seat, "polygon_admin_id": previous, "opening_admin_id": registered,
                        "polygon_region": rows[previous]["id"], "opening_region": district,
                        "source": "data/world_map/historical/government_offices_1900.json",
                        "basis_zh": "沿用已有原生官署驻地登记；地图显示坐标与登记政区存在邻区差异，几何与法理状态未改写"})
        world["administrative_places"][seat] = registered
    return changes


def prepare(base_world, output):
    """Use the production polygon builder; do not infer district ownership."""
    from shapely.geometry import mapping

    sys.path.insert(0, str(ROOT / "rust/strategic-host/tools"))
    from historical_admin_raster import AdministrativeLayer

    world = read(base_world)
    # All these points already enter formal_bootstrap::historical_places::load_map.
    # Extend the old release's display-only list with the current formal places,
    # then use exactly the packer's polygon membership rule to bind them.
    places = {place["id"]: place for place in world["places"]}
    for filename, key in (("cities.json", "cities"), ("ports.json", "ports"),
                          ("regions.json", "regions")):
        for place in read(ROOT / "data/world_map" / filename)[key]:
            if place.get("catalogue_only") or not place.get("lon_lat"):
                continue
            identifier = "place:" + place["id"]
            places[identifier] = {**places.get(identifier, {}), "id": identifier,
                                  # Match historical_places::load_map for cities still using
                                  # a legacy connector. The atlas label can lie off that network.
                                  "coordinates": place.get("legacy_simulation_lon_lat", place["lon_lat"]),
                                  "name": place["name"]}
    world["places"] = sorted(places.values(), key=lambda place: place["id"])
    layer = AdministrativeLayer(world, ROOT / "data/world_map", world)
    seat_adjustments = reconcile_opening_seats(world)
    resource_ids = {row[0] for row in read(
        ROOT / "data/world_map/historical/district_resources_1900.json")["districts"]}
    active_ids = {row["admin_id"] for row in world["admin"] if row.get("admin_id")}
    if len(resource_ids) < 8700 or not resource_ids <= active_ids:
        raise ValueError(f"source catalogue lacks resource districts: {sorted(resource_ids-active_ids)}")
    if not all(value in active_ids for value in world["administrative_places"].values()):
        raise ValueError("source polygon membership refers to an inactive district")
    missing_places = set(CORE_PLACES) - world["administrative_places"].keys()
    if missing_places:
        raise ValueError(f"core market places lack exact source polygon membership: {sorted(missing_places)}")
    # Explicitly enforce that metadata-only construction cannot generate a
    # substitute water mask or raster. These calls must fail before allocating.
    for function, arguments in ((layer.raster, ({"size": [1, 1]},)),
                                (layer.mask_water, (None, None))):
        try:
            function(*arguments)
        except ValueError as error:
            if "QWG" not in str(error):
                raise
        else:
            raise AssertionError("source-only catalogue bypassed mandatory QWG masking")

    destination = output / "inputs"
    destination.mkdir(parents=True, exist_ok=True)
    # No tile descriptors: this is a supported catalogue-only headless input,
    # not a playable map pack and not a differently encoded political texture.
    catalogue = {key: world[key] for key in (
        "admin", "admin_state", "admin_id_registry", "administrative_places",
        "administrative_sources",
    )}
    # Native AI reconstructs exact shared district edges from these outlines.
    # Keep them; dropping geometry before load_from would change its decisions.
    catalogue_path = destination / "world.json"
    write(catalogue_path, catalogue)
    staged = stage_runtime_data(destination, catalogue_path)
    # register() already resolved coverage priority, parent levels and tie breaks.
    # Reuse that painter order exactly; dictionary insertion order is not a map.
    painter_order = {identifier: index for index, identifier in enumerate(layer.part_tokens)}
    ordered = sorted(layer.rows.values(), key=lambda item: painter_order[item[1]["admin_id"]])
    shapes = [{"admin_id": row["admin_id"], "level": row["level"],
               "geometry": mapping(geometry)}
              for geometry, row, _ in ordered]
    with gzip.open(destination / "district_shapes.json.gz", "wt", encoding="utf-8") as stream:
        json.dump(shapes, stream, ensure_ascii=False, separators=(",", ":"))
    result = {"resource_districts": len(resource_ids), "active_administrative_rows": len(active_ids),
              "formal_place_bindings": len(world["administrative_places"]),
              "runtime_assets": staged,
              "opening_seat_adjustments": seat_adjustments,
              "opening_seat_note_zh": ("伦敦模拟驻地沿用萨里郡登记，地图显示坐标落在邻近米德尔塞克斯。"
                  if any(row["seat"] == "place:london" for row in seat_adjustments) else ""),
              "core_place_bindings": {place: world["administrative_places"][place] for place in CORE_PLACES},
              "geometry_basis_zh": "正式打包器的已登记政区源矢量；官署驻地沿用既有原生登记，邻区差异另列；不生成或替换正式水陆像素"}
    write(destination / "preparation.json", result)
    print(json.dumps(result, ensure_ascii=False, indent=2), flush=True)


def configure_plotting():
    import matplotlib
    matplotlib.use("Agg")
    from matplotlib import font_manager, rcParams

    candidates = sorted(font_manager.findSystemFonts())
    chosen = next((path for path in candidates if path.endswith("NotoSansCJK-Regular.ttc")), None)
    checked_in_font = ROOT / "assets/fonts/map/SourceHanSerifCN-Regular.otf"
    if chosen is None and checked_in_font.is_file():
        chosen = str(checked_in_font)
    if chosen is None:
        raise RuntimeError("A Chinese font is required; install Noto Sans CJK before plotting")
    font_manager.fontManager.addfont(chosen)
    rcParams.update({"font.family": font_manager.FontProperties(fname=chosen).get_name(),
                     "axes.unicode_minus": False, "font.size": 11,
                     "savefig.facecolor": "#f6f5ef", "figure.facecolor": "#f6f5ef"})


def polygon_paths(shapes):
    """Preserve real exterior and interior rings, including lakes and enclaves."""
    import numpy as np
    from matplotlib.path import Path as DrawPath

    result = []
    for feature in shapes:
        geometry = feature["geometry"]
        if geometry["type"] == "Polygon":
            polygons = [geometry["coordinates"]]
        elif geometry["type"] == "MultiPolygon":
            polygons = geometry["coordinates"]
        else:
            raise ValueError("administrative plot input must be polygonal")
        for polygon in polygons:
            vertices, codes = [], []
            for index, points in enumerate(polygon):
                ring = np.asarray(points, dtype="float64")
                if len(ring) < 4:
                    continue
                twice_area = (ring[:-1, 0] * ring[1:, 1] - ring[1:, 0] * ring[:-1, 1]).sum()
                if (twice_area > 0) != (index == 0):
                    ring = ring[::-1]
                vertices.extend(ring)
                codes.extend([DrawPath.MOVETO] + [DrawPath.LINETO] * (len(ring) - 2) + [DrawPath.CLOSEPOLY])
            if vertices:
                vertices = np.asarray(vertices)
                bounds = (vertices[:, 0].min(), vertices[:, 1].min(),
                          vertices[:, 0].max(), vertices[:, 1].max())
                result.append((feature["admin_id"], feature["level"], DrawPath(vertices, codes), bounds))
    return result


def draw_districts(axis, geometry, snapshot, field, bounds=(-180, -58, 180, 85), warnings=False):
    from matplotlib.collections import PathCollection

    west, south, east, north = bounds
    district = {row["admin_id"]: row for row in snapshot["districts"]}
    paths, colors, alert_paths = [], [], []
    for identifier, _level, path, box in geometry:
        if box[0] > east or box[2] < west or box[1] > north or box[3] < south:
            continue
        row = district.get(identifier)
        paths.append(path)
        colors.append(row[field] if row else snapshot["legends"]["no_data"]["rgba"])
        if warnings and row and any(crisis["name_zh"] in ("饥荒", "大罢工", "革命动荡")
                                    for crisis in row["active_crises"]):
            alert_paths.append(path)
    axis.set_facecolor("#e8eef1")
    axis.add_collection(PathCollection(paths, facecolors=colors, edgecolors="#65747845",
                                      linewidths=.15, transform=axis.transData))
    if alert_paths:
        axis.add_collection(PathCollection(alert_paths, facecolors="none", edgecolors="#9d332aa0",
                                          linewidths=.40, hatch="///", transform=axis.transData))
    axis.set(xlim=(west, east), ylim=(south, north))
    axis.set_aspect("equal", adjustable="box")
    axis.grid(color="#667f8c", alpha=.13, linewidth=.45)
    axis.tick_params(labelsize=9, colors="#51666d", length=2)
    for spine in axis.spines.values():
        spine.set_color("#b7c2c4")
        spine.set_linewidth(.65)


def add_legend(figure, snapshot, kind, rectangle, label):
    import numpy as np
    from matplotlib.colors import BoundaryNorm, ListedColormap
    from matplotlib.colorbar import ColorbarBase

    rows = snapshot["legends"][kind]
    # These are the actual runtime categories. A separate gray swatch below
    # records missing observations; missing data is never mapped to zero.
    colors = [row["rgba"] for row in rows]
    edges = [row["min_bps"] / 100 for row in rows] + [rows[-1]["max_bps"] / 100]
    axis = figure.add_axes(rectangle)
    norm = BoundaryNorm(edges, len(colors))
    bar = ColorbarBase(axis, cmap=ListedColormap(colors), norm=norm, boundaries=edges,
                       orientation="horizontal", ticks=(np.asarray(edges[:-1]) + np.asarray(edges[1:])) / 2)
    bar.set_ticklabels([row["label_zh"] for row in rows])
    bar.ax.tick_params(length=0, labelsize=11, pad=6)
    bar.outline.set_edgecolor("#b1bab7")
    bar.set_label(label, labelpad=10, fontsize=11, color="#3c5558")


def crisis_annotations(axis, snapshot):
    import textwrap

    candidates = [row for row in snapshot["districts"] if row["coordinates"] and any(
        crisis["name_zh"] in ("饥荒", "大罢工", "革命动荡") for crisis in row["active_crises"])]
    if not candidates:
        axis.text(.025, .035, "当前无饥荒、罢工或革命动荡警报", transform=axis.transAxes,
                  fontsize=11, color="#486158", bbox={"facecolor": "#f6f5ef", "alpha": .9,
                                                       "edgecolor": "none", "pad": 6})
        return
    candidates.sort(key=lambda row: (-row["unrest_bps"], row["admin_id"]))
    selected = []

    def separated(row):
        x, y = row["coordinates"]
        return all((x-other["coordinates"][0]) ** 2 + (y-other["coordinates"][1]) ** 2 > 25 ** 2
                   for other, _ in selected)

    # Cover each actual active kind before filling the remaining callouts by
    # severity and distance. A common famine must not hide a rarer native strike.
    for kind in ("饥荒", "大罢工", "革命动荡"):
        matching = [row for row in candidates if any(crisis["name_zh"] == kind
                    for crisis in row["active_crises"])]
        if not matching:
            continue
        unused = [row for row in matching if all(row["admin_id"] != other["admin_id"]
                  for other, _ in selected)]
        chosen = next((row for row in unused if separated(row)), None)
        chosen = chosen or (unused or matching)[0]
        focus = next(crisis for crisis in chosen["active_crises"] if crisis["name_zh"] == kind)
        existing = next((entry for entry in selected if entry[0]["admin_id"] == chosen["admin_id"]), None)
        if existing is not None:
            existing[1].append(focus)
        else:
            selected.append((chosen, [focus]))
    for row in candidates:
        if all(row["admin_id"] != other["admin_id"] for other, _ in selected) and separated(row):
            selected.append((row, []))
        if len(selected) == 4:
            break
    positions = [(-128, -31), (-20, -36), (94, -31), (147, 66)]
    selected.sort(key=lambda entry: entry[0]["coordinates"][0])
    for (row, focus), target in zip(selected, positions):
        causes = sorted({crisis["name_zh"] for crisis in row["active_crises"]
                         if crisis["name_zh"] in ("饥荒", "大罢工", "革命动荡")})
        name = row["name_zh"]
        if len(name) > 15:
            name = name[:14] + "…"
        cause = ("\n".join(textwrap.fill(crisis["name_zh"] + "主因：" + crisis["cause_zh"], width=22)
                           for crisis in focus) if focus else
                 textwrap.fill("主因：" + row["main_cause_zh"], width=22))
        text = f"{name}  {row['unrest_bps']/100:.1f}\n{'、'.join(causes)}\n{cause}"
        axis.annotate(text, xy=row["coordinates"], xytext=target, fontsize=9.5, color="#722d29",
                      ha="center", va="center", linespacing=1.45,
                      bbox={"boxstyle": "round,pad=.55", "facecolor": "#fbf7ed", "alpha": .96,
                            "edgecolor": "#c89986", "linewidth": .7},
                      arrowprops={"arrowstyle": "-", "color": "#963d31", "lw": .8}, zorder=9)


def plot_unrest(directory, geometry, opening, later, scenario):
    import matplotlib.pyplot as plt
    from matplotlib.patches import Patch

    figure, axes = plt.subplots(1, 2, figsize=(28, 11.3))
    figure.subplots_adjust(left=.035, right=.98, top=.83, bottom=.27, wspace=.035)
    figure.text(.035, .946, "政区动荡与动态危机", fontsize=29, weight="bold", color="#253f42")
    figure.text(.035, .902, "同一套原生指标、同一套颜色分级；斜线与红色边界标出当前已触发的危机。",
                fontsize=14, color="#536866")
    for axis, snapshot, title in zip(axes, (opening, later), ("1900年1月1日 · 开局", "1900年6月30日 · 第180天")):
        draw_districts(axis, geometry, snapshot, "unrest_rgba", warnings=True)
        crisis_annotations(axis, snapshot)
        rows = snapshot["districts"]
        observed = [row for row in rows if row["unrest_observed"]]
        active = sum(any(crisis["name_zh"] in ("饥荒", "大罢工", "革命动荡")
                         for crisis in row["active_crises"]) for row in rows)
        high = sum(row["unrest_bps"] >= 6000 for row in observed)
        axis.set_title(title, loc="left", fontsize=17, weight="bold", color="#334f50", pad=14)
        axis.text(.0, -.11, f"指标覆盖 {len(observed):,} / {len(rows):,} 政区    高危 {high:,}    活跃危机政区 {active:,}",
                  transform=axis.transAxes, color="#486066", fontsize=11)
    add_legend(figure, opening, "unrest", [.185, .188, .63, .026], "综合动荡指数：0—100（对应 0—10000 基点）")
    figure.legend(handles=[Patch(facecolor=opening["legends"]["no_data"]["rgba"],
                           label=opening["legends"]["no_data"]["label_zh"]),
                           Patch(facecolor="none", edgecolor="#9d332a", hatch="///", label="当前活跃危机")],
                  loc="lower right", bbox_to_anchor=(.977, .09), frameon=False, ncol=2, fontsize=11)
    counts = "  ·  ".join(f"{row['name_zh']} {row['active']} 处活跃 / {row['total']} 次触发"
                           for row in scenario["crisis_counts"])
    figure.text(.035, .099, "第180天原生记录：" + counts, color="#6e473a", fontsize=12)
    figure.text(.035, .062, "情景输入：德国—美国宣战；德国汉堡、美国纽约各原生征募120名步兵；第125天起柏林、东京、纽约供应政区进入争夺。",
                color="#526469", fontsize=11)
    figure.text(.035, .029, "图面使用已登记源矢量，保留其年代与几何精度限制；游戏水陆边界仍由正式水域几何决定。"
                + scenario["catalogue_adaptation_zh"], color="#6a7878", fontsize=10)
    target = directory / "wave9_b_unrest_and_crisis_overlay_preview.png"
    figure.savefig(target, dpi=250)
    plt.close(figure)
    print(target, flush=True)


def link_segments(start, end):
    if abs(start[0] - end[0]) <= 180:
        return [[start, end]]
    end = [end[0] + (360 if start[0] > end[0] else -360), end[1]]
    boundary = 180 if end[0] > 180 else -180
    fraction = (boundary - start[0]) / (end[0] - start[0])
    latitude = start[1] + (end[1] - start[1]) * fraction
    return [[start, [boundary, latitude]], [[-boundary, latitude],
            [end[0] - (360 if boundary > 0 else -360), end[1]]]]


def draw_hubs(axis, snapshot, detail=False):
    from matplotlib.collections import LineCollection

    segments = [segment for link in snapshot["supply_links"]
                for segment in link_segments(link["from"], link["to"])]
    axis.add_collection(LineCollection(segments, colors="#316e6633", linewidths=.65 if detail else .35,
                                      transform=axis.transData, zorder=3))
    hubs = snapshot["hubs"]
    axis.scatter([hub["coordinates"][0] for hub in hubs], [hub["coordinates"][1] for hub in hubs],
                 s=[18 + 220 * hub["capacity_bps"] / 10000 for hub in hubs], facecolors="none",
                 edgecolors="#205b60b3", linewidths=1.1, zorder=5)
    short = [hub for hub in hubs if hub["shortage_bps"] >= 4000]
    axis.scatter([hub["coordinates"][0] for hub in short], [hub["coordinates"][1] for hub in short],
                 marker="x", s=30, color="#ae4a35", linewidths=1.2, zorder=6)


def core_hubs(snapshot):
    return [hub for hub in snapshot["hubs"] if any(hub["market_id"].endswith(place) for place in CORE_PLACES)]


def annotate_hubs(axis, hubs, offsets):
    for hub, offset in zip(hubs, offsets):
        axis.annotate(f"{hub['name_zh']}\n{hub['capacity_bps']/100:.1f}", xy=hub["coordinates"],
                      xytext=offset, textcoords="offset points", fontsize=10, weight="bold",
                      color="#27494b", ha="center", va="center",
                      bbox={"boxstyle": "round,pad=.35", "facecolor": "#faf8ed", "alpha": .94,
                            "edgecolor": "#94a9a2", "linewidth": .7},
                      arrowprops={"arrowstyle": "-", "color": "#406d69", "lw": .8}, zorder=9)


def plot_market(directory, geometry, opening, catalogue_note_zh):
    import matplotlib.pyplot as plt
    from matplotlib.lines import Line2D
    from matplotlib.patches import Patch

    figure = plt.figure(figsize=(25, 16))
    figure.text(.04, .958, "1900年 · 市场能力与供应辐射", fontsize=29, weight="bold", color="#253f42")
    figure.text(.04, .924, "政区底色显示所属市场汇总能力（库存、交易、交通、企业、信贷）；圆环表示市场能级，连线仅显示实际可定位的供给辖区。",
                fontsize=13, color="#536866")
    axis = figure.add_axes([.04, .418, .92, .472])
    draw_districts(axis, geometry, opening, "market_rgba")
    draw_hubs(axis, opening)
    hubs = core_hubs(opening)
    # Label the widely separated world anchors here; Europe is resolved below.
    world_hubs = [hub for hub in hubs if not any(hub["market_id"].endswith(place)
                 for place in ("place:london", "place:paris", "place:berlin"))]
    offsets = {"place:new_york": (-65, -42), "place:shanghai": (-62, -28), "place:tokyo": (48, 28)}
    annotate_hubs(axis, world_hubs, [next(value for key, value in offsets.items()
                  if hub["market_id"].endswith(key)) for hub in world_hubs])
    add_legend(figure, opening, "market", [.20, .363, .60, .018], "市场能力指数：0—100（对应 0—10000 基点）")
    panels = [([-13, 43, 24, 59], "西欧 · 伦敦、巴黎、柏林"),
              ([-88, 33, -66, 48], "北美东北 · 纽约及周边"),
              ([113, 26, 145, 43], "东亚 · 上海与东京")]
    for index, (bounds, title) in enumerate(panels):
        detail = figure.add_axes([.045 + index * .322, .118, .286, .185])
        draw_districts(detail, geometry, opening, "market_rgba", tuple(bounds))
        draw_hubs(detail, opening, detail=True)
        selected = [hub for hub in hubs if bounds[0] <= hub["coordinates"][0] <= bounds[2]
                    and bounds[1] <= hub["coordinates"][1] <= bounds[3]]
        callouts = [(-38, 28), (-42, -31), (43, 26)] if index == 0 else [(15, -32), (24, 28)]
        annotate_hubs(detail, selected, callouts)
        detail.set_title(title, fontsize=13, weight="bold", color="#335454", pad=10)
    covered = sum(row["market_capacity_bps"] is not None for row in opening["districts"])
    figure.legend(handles=[Line2D([], [], color="#316e66", alpha=.5, lw=1, label="可定位供给辖区连线"),
                           Line2D([], [], marker="o", markerfacecolor="none", color="#205b60", ls="", markersize=9,
                                  label="中心市场能级圆环"),
                           Line2D([], [], marker="x", color="#ae4a35", ls="", markersize=7,
                                  label="关键品缺口≥40%"),
                           Patch(facecolor=opening["legends"]["no_data"]["rgba"],
                           label=opening["legends"]["no_data"]["label_zh"])],
                  loc="lower center", bbox_to_anchor=(.5, .063), ncol=4, frameon=False, fontsize=11)
    figure.text(.04, .047, f"覆盖 {covered:,} / {len(opening['districts']):,} 个政区  ·  {len(opening['hubs']):,} 个实际中心市场  ·  "
                "开局尚无已结算交易日；库存缺口表示开局备粮风险，不能当作历史饥荒结论。", fontsize=11, color="#526469")
    figure.text(.04, .021, "1900开局模拟能力梯度；权重为界面解释约定，未覆盖指标保持未知。"
                + catalogue_note_zh, fontsize=10, color="#6a7878")
    target = directory / "wave9_b_market_capacity_overlay_preview.png"
    figure.savefig(target, dpi=250)
    plt.close(figure)
    print(target, flush=True)


def render(directory):
    configure_plotting()
    opening, later = (read(directory / name) for name in ("wave9_b_1900.json", "wave9_b_day180.json"))
    if opening["day"] != 0 or later["day"] != 180:
        raise ValueError("expected exact native day-zero and day-180 snapshots")
    first = {row["admin_id"] for row in opening["districts"]}
    if len(first) < 8700 or first != {row["admin_id"] for row in later["districts"]}:
        raise ValueError("snapshot administrative identity coverage differs")
    with gzip.open(directory / "inputs/district_shapes.json.gz", "rt", encoding="utf-8") as stream:
        geometry = polygon_paths(json.load(stream))
    scenario_path = directory / "wave9_b_scenario.json"
    scenario = read(scenario_path)
    preparation = read(directory / "inputs/preparation.json")
    scenario["catalogue_adaptation_zh"] = preparation["opening_seat_note_zh"]
    scenario["opening_seat_adjustments"] = preparation["opening_seat_adjustments"]
    # Append input provenance only; retain every exported native simulation metric.
    write(scenario_path, scenario)
    plot_unrest(directory, geometry, opening, later, scenario)
    plot_market(directory, geometry, opening, scenario["catalogue_adaptation_zh"])


def main():
    # Windows Actions captures stdout with a legacy code page by default.
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--prepare", action="store_true")
    parser.add_argument("--base-world", type=Path,
                        default=ROOT / "rust/data/maps/regional-2026-11-14/world.json")
    args = parser.parse_args()
    if args.prepare:
        prepare(args.base_world, args.directory)
    else:
        render(args.directory)


if __name__ == "__main__":
    main()

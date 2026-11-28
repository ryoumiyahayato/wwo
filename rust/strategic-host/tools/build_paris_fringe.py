"""Place reconstructed buildings along mapped roads inside 1900 built-up areas."""

import argparse
import math
import json
from collections import defaultdict
from pathlib import Path

import shapely
from shapely.geometry import Point, box, shape
from shapely.ops import substring

from build_city_models import PARIS_CENTER, clean, features, lock_catalogue, pack, plan_bounds, read, rectangle, transform, transforms, write_catalogue
from build_paris_city_ground import GROUP, STREETS_GROUP
from build_city_water import METRES

RADIUS = 16_000.
CITY_ID = "survey:paris-outskirts"


def variations(road, index, side):
    seed = (road * 3761 + index * 8191 + side * 9649) % 65521
    return ((seed * factor) % 65521 / 65521 for factor in (941, 1571, 3571, 7907))


def placements(sources, water):
    reference = sources / "paris_reference"
    ptm = sources / "paris_1900_ptm"
    forward, backward = transforms(PARIS_CENTER)
    region = Point(0, 0).buffer(RADIUS)
    land = reference / "ile-de-france-land-cover-1900.geojson"
    urban = clean(transform(features(land, lambda row: str(row["codzon"]) == "3"), forward))
    dry = transform(water.land_geometry(backward.transform_bounds(*region.bounds)), forward)
    built = shapely.union_all([poly for poly in urban if region.intersects(poly)]).intersection(dry)
    boundary = built.boundary
    open_land = clean(transform(features(land, lambda row: str(row["codzon"]) not in ("1", "3")), forward))
    # Keep the entire existing street and block survey, including its open courtyards.
    central_survey = transform(box(*STREETS_GROUP), forward).buffer(8)
    versailles = Point(*forward.transform(2.1203, 48.8049)).buffer(690)
    roads = read(reference / "ile-de-france-routes-1900.geojson")["features"]
    road_shapes = transform(features(reference / "ile-de-france-routes-1900.geojson"), forward)
    outside = [poly for poly in open_land if region.intersects(poly)]
    streets = transform(features(ptm / "PTM_Paris1900_rues_epsg4326.geojson"), forward)
    guards = shapely.STRtree(shapely.get_parts(clean([
        *outside, central_survey, versailles,
        *shapely.buffer([line for line in road_shapes if region.intersects(line)], 4.5),
        *shapely.buffer(streets, 3.),
    ])))
    shapely.prepare(built)
    cells = defaultdict(list)
    roads = sorted(zip((row for row in roads if row["geometry"]), road_shapes, strict=True),
                   key=lambda road: int(road[0]["properties"]["objectid"]))
    for row, geometry in roads:
        if not geometry.intersects(region) or not geometry.intersects(built):
            continue
        road = int(row["properties"]["objectid"])
        for part, line in enumerate(shapely.get_parts(geometry)):
            if line.geom_type != "LineString" or line.length < 22:
                continue
            for i in range(math.floor((line.length - 8.) / 19.)):
                position = 8. + 19. * i
                point = line.interpolate(position)
                if not region.covers(point) or not built.covers(point):
                    continue
                for side in (-1, 1):
                    choice, form, setback, stature = variations(road, part * 193 + i, side)
                    frontage, plot, yard, _ = variations(road, part * 193 + i // 4, side)
                    # A run of neighbouring lots shares a frontage. Houses can sit
                    # at its road end or beside a yard on the same built-up patch.
                    for rear in (False, True):
                        depth_limit = 52. if rear else 0.
                        along = position + (frontage - .5) * 10. + (form - .5) * 7.
                        if rear:
                            along += (stature - .22) * 11.
                        along = min(line.length - 3., max(3., along))
                        entrance = line.interpolate(along)
                        before, after = line.interpolate(along - 3.), line.interpolate(along + 3.)
                        angle = math.atan2(after.y - before.y, after.x - before.x)
                        nx, ny = -math.sin(angle), math.cos(angle)
                        offset = 29. + 18. * yard + 8. * setback if rear else 8. + 10. * plot + 7. * setback
                        x, y = entrance.x + nx * side * offset, entrance.y + ny * side * offset
                        center = Point(x, y)
                        if not built.covers(center) or central_survey.covers(center):
                            continue
                        depth = boundary.distance(center)
                        survey_edge = min(1., max(0., (RADIUS - math.hypot(x, y)) / 1200.))
                        density = .24 + .32 * yard if rear else .75 + .22 * frontage
                        occupancy = setback if rear else choice
                        if depth < depth_limit or occupancy > density * min(1., .56 + depth / 49.) * survey_edge:
                            continue
                        angle += (stature - .5) * (.35 if rear else .13)
                        width, length = 5.5 + form * 8., 5.5 + setback * 5.5
                        plan = rectangle(x, y, angle, width, length)
                        if not built.covers(plan) or len(guards.query(plan, predicate="intersects")):
                            continue
                        cell = math.floor(x / 24.), math.floor(y / 24.)
                        if any(plan.distance(other) < 1.5 for dx in (-1, 0, 1) for dy in (-1, 0, 1)
                               for other in cells.get((cell[0] + dx, cell[1] + dy), ())):
                            continue
                        cells[cell].append(plan)
                        lon, lat = backward.transform(x, y)
                        height = 5.5 + stature * 4. + min(2., depth / 65.)
                        yield x, y, lon, lat, angle, width, length, height, 3 if form < .55 else 4


def build(sources, output, water):
    output.mkdir(parents=True, exist_ok=True)
    entry = pack(output, "paris-fringe", "Reconstructed roadside housing on mapped regional settlement land.",
                 "Institut Paris Region, land use and roads c. 1900 (Licence Ouverte).",
                 placements(sources, water), water=water)
    entry["name"] = "Paris outskirts"
    for tile in entry["tiles"]:
        tile["regional_coverage"] = True
    layout = road_plan(sources, water)
    entry.update(id=CITY_ID, plan="paris-fringe-roads.geojson", plan_bounds=plan_bounds(layout))
    (output / entry["plan"]).write_text(json.dumps(layout, separators=(",", ":")), encoding="utf-8")
    catalogue = output / "catalogue.json"
    with lock_catalogue(output):
        previous = read(catalogue) if catalogue.is_file() else {"version": "wwo-city-models-v1", "cities": []}
        cities = [city for city in previous["cities"] if city["name"] != entry["name"]]
        cities.append(entry)
        cities.sort(key=lambda city: city.get("id") or city["name"])
        write_catalogue(catalogue.with_suffix(".tmp"), catalogue, {**previous, "cities": cities})


def route_ranks(lines):
    # IPR has no road class. Follow mutual straight continuations through
    # junctions to display routes by their reach, including through villages.
    endpoints = defaultdict(list)
    for index, line in enumerate(lines):
        points = list(line.coords)
        for side, start, next_point in [(0, points[0], points[1]), (1, points[-1], points[-2])]:
            length = math.dist(start, next_point)
            if length > .01:
                key = tuple(round(value / 3.) for value in start)
                direction = tuple((b - a) / length for a, b in zip(start, next_point))
                endpoints[key].append((index, side, direction))
    continuations = {}
    for group in endpoints.values():
        for index, side, tangent in group:
            best = -.78
            for other, other_side, direction in group:
                alignment = sum(a * b for a, b in zip(tangent, direction))
                if index != other and alignment < best:
                    best = alignment
                    continuations[index, side] = (other, other_side)
    ranks = [0] * len(lines)
    for index in range(len(lines)):
        if ranks[index]:
            continue
        route = {index}
        pending = [index]
        while pending:
            current = pending.pop()
            for side in (0, 1):
                end = (current, side)
                other = continuations.get(end)
                if other is not None and continuations.get(other) == end and other[0] not in route:
                    route.add(other[0])
                    pending.append(other[0])
        reach = sum(lines[i].length for i in route)
        rank = 3 if reach >= 5200. else 2 if reach >= 1500. else 1
        for i in route:
            ranks[i] = rank
    return ranks


def road_plan(sources, water):
    lon, lat = PARIS_CENTER
    east = METRES * math.cos(math.radians(lat))
    project = lambda x, y: ((x - lon) * east, (y - lat) * METRES)
    region = shapely.transform(box(*GROUP), project, interleaved=False)
    core = shapely.transform(box(*STREETS_GROUP), project, interleaved=False)
    limits = region.difference(core.buffer(20.))
    reference = sources / "paris_reference"
    land = reference / "ile-de-france-land-cover-1900.geojson"
    urban = shapely.transform(features(land, lambda row: str(row["codzon"]) == "3"), project, interleaved=False)
    built = shapely.union_all([poly for poly in clean(urban) if region.intersects(poly)])
    dry = shapely.transform(water.land_geometry(GROUP), project, interleaved=False)
    water_polygons = shapely.get_parts(region.difference(dry))
    water_index = shapely.STRtree(water_polygons)

    source_lines = [part for row in read(reference / "ile-de-france-routes-1900.geojson")["features"]
                    if row["geometry"] for part in shapely.get_parts(shape(row["geometry"]))
                    if part.geom_type == "LineString" and not part.is_empty]
    projected = shapely.transform(source_lines, project, interleaved=False)

    def crossing_sections(road):
        # A source line continuing across two dry banks supports a visual
        # crossing over narrow water. Never join two separate road records.
        hits = water_index.query(road, predicate="intersects")
        if not len(hits):
            return
        wet = shapely.union_all(water_polygons[hits])
        for run in shapely.get_parts(road.intersection(wet)):
            if run.geom_type != "LineString" or not 3. <= run.length <= 48.:
                continue
            a, b = sorted(road.project(Point(p)) for p in [run.coords[0], run.coords[-1]])
            if a < 9. or b > road.length-9. or b-a > 50.:
                continue
            banks = [substring(road, a-9., a-.4), substring(road, b+.4, b+9.)]
            if any(wet.intersects(bank) for bank in banks):
                continue
            yield substring(road, a-2., b+2.)

    def road_sections():
        for index, (road, rank) in enumerate(zip(projected, route_ranks(projected), strict=True)):
            if not limits.intersects(road):
                continue
            road = road.intersection(limits)
            for geometry, radius, surface in [(road.intersection(built), 3.5, 1), (road.difference(built), 2.4, 0)]:
                clipped = geometry.simplify(1.2).intersection(dry_roads[radius])
                lines = [part for part in shapely.get_parts(clipped) if part.geom_type == "LineString"]
                if lines:
                    yield index, lines, radius, surface, False, rank
            bridges = [crossing for part in shapely.get_parts(road) if part.geom_type == "LineString"
                       for crossing in crossing_sections(part)]
            if bridges:
                yield index, bridges, 3.0, 1, True, max(rank, 2)

    dry_roads = {radius: dry.buffer(-radius) for radius in (2.4, 3.5)}
    rows = []
    for _, lines, radius, surface, bridge, rank in road_sections():
        for line in lines:
            points = []
            for x, y in line.coords:
                point = [round(lon + x/east, 8), round(lat + y/METRES, 8)]
                if not points or points[-1] != point:
                    points.append(point)
            if len(points) >= 2:
                rows.append({"type": "Feature", "geometry": {"type": "LineString", "coordinates": points},
                             "properties": {"kind": "road", "role": "district" if rank >= 2 else "local",
                                            "width_m": 2*radius, "bridge": bridge, "paved": bool(surface)}})
    return {"type": "FeatureCollection", "wwo": {"city_id": CITY_ID, "origin": PARIS_CENTER}, "features": rows}


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("sources", type=Path)
    cli.add_argument("output", type=Path)
    cli.add_argument("--terrain", type=Path, required=True, help="Directory holding the formal water-geometry.qwg")
    args = cli.parse_args()
    from build_natural_terrain import WaterGeometry

    with (args.terrain / "water-geometry.qwg").open("rb") as source:
        water = WaterGeometry(source)
        build(args.sources, args.output, water)

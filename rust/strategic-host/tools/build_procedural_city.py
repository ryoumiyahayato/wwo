"""Generate local city streets and plots using the formal terrain and transport inputs."""

import math
from functools import cache
from pathlib import Path

import shapely
from shapely.affinity import rotate
from shapely.geometry import LineString, Point, box, mapping, shape

from build_city_models import read, rectangle, roster_city, transform, transforms, wcb_metre_scales
from city_landscape_roster import procedural_city_radius_m


ROOT = Path(__file__).resolve().parents[3]
BINDINGS = ROOT / "data/world_map/historical/city_landscape_1900/procedural-inputs.json"
CIVILIAN_TRANSPORT = BINDINGS.with_name("civilian-transport.json")
PROTECTED_PLACES = BINDINGS.with_name("protected-places.json")
RENDER_SHARDS = ROOT / "data/local"
KIT_FILE = ROOT / "assets/settlements/city-kits-1900.json"
DATE = "1900-01-01"
RELIEF_SPACING = 610.0
MAX_STREET_GRADE = 0.12
ROAD_CLIP_MARGIN = 0.05
GEOMETRY_TOLERANCE = 1e-6
CIVILIAN_APPROACH_WIDTH = 7.0
ROLES = ("low_home", "street_row", "courtyard_home", "shop", "civic", "warehouse", "workshop",
         "transport_auxiliary")
RESIDENTIAL_ROLES = tuple(ROLES.index(role) + 1 for role in ("low_home", "street_row", "courtyard_home"))
RESIDENTIAL_DEPTH_SHARE = {7: 1.0, 8: 0.75, 9: 0.5}


def apply_residential_density(rows, anchor_latitude, density):
    density_tier = density.get("simulation_batch", density["nominal_batch"])
    if density_tier == 7:
        return
    shares = [RESIDENTIAL_DEPTH_SHARE[tier] for tier in range(8, density_tier + 1)]
    min_depth = math.ceil(density["kit_min_depth_m"] * 10)
    metres_per_tick = [scale / 1_000_000 for scale in wcb_metre_scales(anchor_latitude)]
    # WCB headings for the four street-facing sides, with the direction toward the street.
    frontage = {-18000: (1, -1), 0: (1, 1), 9000: (0, -1), -9000: (0, 1)}
    for index, (lon, lat, heading, width, depth, height, role, flags) in enumerate(rows):
        if role not in RESIDENTIAL_ROLES or depth <= min_depth:
            continue
        axis, streetward = frontage[heading]
        centre = [lon, lat]
        retained_depth = depth
        for share in shares:
            next_depth = min_depth + round(share * (depth - min_depth))
            # Round the centre shift inward to keep the new footprint inside the previous one.
            shift = math.floor((retained_depth - next_depth) / 20 / metres_per_tick[axis])
            centre[axis] += streetward * shift
            retained_depth = next_depth
        rows[index] = (*centre, heading, width, retained_depth, height, role, flags)


def in_period(row):
    return row["valid_from"] <= DATE < row["valid_to"]


@cache
def protected_place_sources():
    return read(PROTECTED_PLACES)


@cache
def protected_city_areas(city_id):
    """Read the boundaries and model envelopes used by independent civilian scenery."""
    areas = {}
    source = protected_place_sources()["cities"].get(city_id, {})
    for row in source.get("areas", []):
        if not in_period(row):
            continue
        geometry = shape(row["geometry"])
        if geometry.geom_type not in {"Polygon", "MultiPolygon"} or not geometry.is_valid or geometry.is_empty:
            raise ValueError(f"Invalid protected area for {city_id}: {row['id']}")
        areas[row["id"]] = geometry
    for binding in source.get("models", []):
        shard = read(RENDER_SHARDS / binding["shard"])
        models = {model["id"]: model for model in shard["metadata"]["landmark_visuals"]}
        model = models[binding["id"]]
        if not in_period(model):
            continue
        anchor = model.get("display_lon_lat", model["geometry"]["coordinates"])
        _, backward = transforms(anchor)
        heading = model["model_heading_degrees"]
        if "parts" in binding:
            local = shapely.union_all([rectangle(*part["east_north_m"], 0., *part["width_depth_m"])
                                       for part in binding["parts"]])
        else:
            dimensions = ([model["model_base_width_m"]] * 2 if binding.get("square_model_base")
                          else model["model_footprint_m"])
            local = rectangle(0., 0., 0., *dimensions)
        geometry = transform(rotate(local, heading, origin=(0., 0.)), backward)
        if not geometry.is_valid or geometry.is_empty:
            raise ValueError(f"Invalid protected model footprint for {city_id}: {model['id']}")
        areas[model["id"]] = geometry
    return areas


def clip_protected_area(geometry, exclusion):
    return geometry.difference(exclusion) if exclusion.intersects(geometry) else geometry


@cache
def civilian_transport_shards():
    return read(CIVILIAN_TRANSPORT)


def civilian_network_inputs(city_id):
    entry = civilian_transport_shards()[city_id]
    radius = entry["search_radius_m"]
    if type(radius) not in (int, float) or not math.isfinite(radius) or radius <= 0:
        raise ValueError(f"Invalid civilian network search radius for {city_id}")
    nodes = {}
    for node in entry["network_nodes"]:
        mode, node_id = node["mode"], node["node_id"]
        point, distance = node["point"], node["distance_m"]
        if (mode not in ("rail", "port", "main_road")
                or not all(isinstance(node[key], str) and node[key].strip() for key in
                           ("node_id", "coordinate_role", "source"))
                or not isinstance(point, list) or len(point) != 2
                or not all(type(value) in (int, float) for value in point)
                or not (-180 <= point[0] <= 180 and -90 <= point[1] <= 90)
                or type(distance) not in (int, float) or not 0 <= distance <= radius
                or (mode, node_id) in nodes):
            raise ValueError(f"Invalid or duplicate civilian network reference for {city_id}: {node_id}")
        nodes[mode, node_id] = node
    if not nodes:
        raise ValueError(f"No located civilian network references for {city_id}")
    return {"search_radius_m": radius, "network_nodes": sorted(
        nodes.values(), key=lambda node: (node["distance_m"], node.get("source_kind") != "local_facility",
                                          node["mode"], node["node_id"]))}


def civilian_port_inputs(city, data_dir):
    shard = civilian_transport_shards().get(city["city_id"])
    if shard is None:
        return []
    metadata = shard["metadata"]
    if metadata["anchor_place_id"] not in city["existing_place_ids"] or not in_period(metadata):
        raise ValueError(f"Civilian transport shard does not match {city['city_id']} in 1900")
    transport_network = data_dir / "alpha/historical_transport_network_1900/transport_compact.json"
    if not transport_network.is_file():
        raise ValueError(f"Missing formal transport network for {city['city_id']}: {transport_network}. "
                         "Use the formal data or data/local directory.")
    network = read(transport_network)
    fields = network["maritime_field_order"]
    records = (dict(zip(fields, row, strict=True)) for row in network["maritime_rows"])
    segments = {record["corridor_id"]: record for record in records}
    sources = {source["source_id"]: source for source in shard["source_registry"]["sources"]}
    anchors = []
    for fact in shard["evidence_catalog"]["facts"]:
        node = fact["value"]
        segment_id = node["network_segment_id"]
        segment = segments[segment_id]
        endpoints = {segment["origin_port"], segment["destination_port"]}
        if (node["geometry"]["type"] != "Point" or not in_period(node)
                or node["source_type"] != "HISTORICAL_EVIDENCE" or node["transport_symbol"] != "port"
                or node["coordinate_uncertainty_m"] <= 0
                or endpoints != {node["network_port"], node["network_peer_port"]}):
            raise ValueError(f"Invalid civilian port reference {fact['subject_id']} for {segment_id}")
        anchors.append({
            "id": fact["subject_id"],
            "shard": metadata["shard_id"],
            **node,
            "methodology": fact["methodology"],
            "sources": {
                source_id: sources[source_id]
                for source_id in [node["source_id"], *node["supporting_source_ids"]]
            },
        })
    return anchors


def official_inputs(city, transport_data):
    city_id = city["city_id"]
    binding = read(BINDINGS).get(city_id)
    if not binding or not binding.get("kit"):
        raise ValueError(f"No regional Kit is bound to {city_id}")
    kit = next((row for row in read(KIT_FILE) if row["id"] == binding["kit"]), None)
    if kit is None:
        raise ValueError(f"Unknown regional Kit {binding['kit']} for {city_id}")
    data_dir = transport_data.parent if transport_data.name.casefold() == "local" else transport_data
    network = civilian_network_inputs(city_id) if binding.get("civilian_transport") == "network_nodes" else None
    civilian_ports = [] if network is not None else civilian_port_inputs(city, data_dir)
    if "shard" not in binding:
        return kit, binding, [], [], {}, civilian_ports, network
    shard = read(data_dir / binding["shard"])
    metadata = shard["metadata"]
    if (binding["place"] not in city["existing_place_ids"]
            or metadata["anchor_place_id"] != binding["place"] or not in_period(metadata)):
        raise ValueError(f"Formal transport shard does not match {city_id} in 1900")
    facts = {fact["subject_id"]: fact["value"] for fact in shard["evidence_catalog"]["facts"]}
    anchors, rail_corridors = [], {}
    for pair in binding.get("rail", []):
        station, corridor = (facts[name] for name in (pair["station"], pair["corridor"]))
        if (not in_period(station) or not in_period(corridor)
                or station.get("source_type") != "HISTORICAL_EVIDENCE"
                or station.get("transport_symbol") != "station"
                or station["geometry"]["type"] != "Point"
                or corridor.get("kind") != "rail"
                or binding["place"] not in corridor["places"]):
            raise ValueError(f"Invalid formal railway reference for {pair['station']}")
        geometry = shape(corridor["geometry"])
        if geometry.is_empty or geometry.geom_type not in {"LineString", "MultiLineString"}:
            raise ValueError(f"Invalid formal railway geometry for {pair['corridor']}")
        rail_corridors[pair["corridor"]] = geometry
        anchors.append({
            "mode": "rail",
            "station_id": pair["station"],
            "point": station["geometry"]["coordinates"],
            "coordinate_role": station["coordinate_role"],
            "coordinate_uncertainty_m": station["coordinate_uncertainty_m"],
            "station_source_id": station["source_id"],
            "corridor_id": pair["corridor"],
            "line_id": corridor["line_id"],
            "corridor_geometry_status": corridor["geometry_status"],
            "corridor_uncertainty_m": corridor["estimated_spatial_error_m"],
            "corridor_historical_source": corridor["historical_source"],
        })
    for mode in ("main_road", "port"):
        for node_id in binding.get(mode, []):
            node = facts[node_id]
            if (node["geometry"]["type"] != "Point" or not in_period(node)
                    or node.get("source_type") != "HISTORICAL_EVIDENCE"
                    or node.get("transport_symbol") != mode):
                raise ValueError(f"Invalid formal {mode} node for {city_id}: {node_id}")
            anchors.append({"mode": mode, "node_id": node_id, "point": node["geometry"]["coordinates"],
                            "source_id": node["source_id"]})
    return kit, binding, anchors, metadata.get("landmark_visuals", []), rail_corridors, civilian_ports, network


def street_width(index):
    return 15.0 if index % 5 == 0 else 7.0


def city_bounds(backward, longitude, extent):
    west, south, east, north = backward.transform_bounds(-extent, -extent, extent, extent)
    # QWG reads ordered longitudes, including beyond ±180°. Both rectangles
    # must use the same branch when only the larger one crosses the seam.
    if east < west:
        if longitude < 0:
            west -= 360
        else:
            east += 360
    return west, south, east, north


def polygonal(geometry):
    if geometry.geom_type in {"Polygon", "MultiPolygon"}:
        return geometry
    return shapely.union_all([part for part in shapely.get_parts(geometry)
                              if part.geom_type in {"Polygon", "MultiPolygon"}])


def maximum_covered_grade(footprint, cell_grade):
    """Include every relief cell that touches the footprint."""
    left, bottom, right, top = footprint.bounds
    spacing = RELIEF_SPACING
    columns = range(math.ceil(left / spacing - 0.5), math.floor(right / spacing + 0.5) + 1)
    rows = range(math.ceil(bottom / spacing - 0.5), math.floor(top / spacing + 0.5) + 1)
    half = spacing / 2.0
    return max(
        cell_grade(column, row)
        for column in columns
        for row in rows
        if footprint.intersects(box(column * spacing - half, row * spacing - half,
                                    column * spacing + half, row * spacing + half))
    )


def waterfront_blocks(candidates, wet, block_size, reference, count):
    """Select a connected dry block group at a substantial QWG water edge."""
    shore_water = shapely.union_all([part for part in shapely.get_parts(wet) if part.area >= block_size**2])
    if shore_water.is_empty:
        return []
    waterfront = shore_water.buffer(block_size)
    shapely.prepare(waterfront)
    shore = {cell: block for cell, block in candidates.items() if waterfront.intersects(block)}
    if not shore:
        return []

    def priority(cell):
        block = shore[cell]
        return block.distance(reference), block.distance(shore_water), cell

    connected = []
    bordering = {min(shore, key=priority)}
    while bordering and len(connected) < count:
        cell = min(bordering, key=priority)
        bordering.remove(cell)
        block = shore.pop(cell)
        coast = Point(shapely.shortest_line(block.representative_point(), shore_water).coords[-1])
        connected.append((cell, coast))
        i, j = cell
        bordering.update(near for near in ((i - 1, j), (i + 1, j), (i, j - 1), (i, j + 1))
                         if near in shore and block.intersection(shore[near]).length > GEOMETRY_TOLERANCE)
    return connected


def service_buildings(parcel, towards, role, obstacles, backward):
    """Place the existing Kit role along a service frontage inside the dry parcel."""
    center = parcel.centroid
    dx, dy = towards.x - center.x, towards.y - center.y
    horizontal = abs(dy) >= abs(dx)
    left, bottom, right, top = parcel.bounds
    if horizontal:
        start, end, near, far = (left, right, top, bottom) if dy >= 0 else (left, right, bottom, top)
        angle = 0.0 if dy >= 0 else math.pi
    else:
        start, end, near, far = (bottom, top, right, left) if dx >= 0 else (bottom, top, left, right)
        angle = -math.pi / 2 if dx >= 0 else math.pi / 2
    count = 1 if role == "transport_auxiliary" else 3
    plot_width = (end - start - 8.0) / count
    width = min(plot_width - 3.0, 32.0)
    depth = min(abs(near - far) - 16.0, 20.0 if count == 1 else 36.0)
    if min(width, depth) < 8.0:
        return
    setback = 12.0 if role == "transport_auxiliary" else 5.0
    across = near + math.copysign(depth / 2 + setback, far - near)
    for lot in range(count):
        along = start + 4.0 + (lot + 0.5) * plot_width
        x, y = (along, across) if horizontal else (across, along)
        half_x, half_y = (width / 2, depth / 2) if horizontal else (depth / 2, width / 2)
        footprint = box(x - half_x, y - half_y, x + half_x, y + half_y)
        if not parcel.covers(footprint) or obstacles.intersects(footprint):
            continue
        lon, lat = backward.transform(x, y)
        yield (x, y, lon, lat, angle, width, depth, 6.4 if count == 1 else 8.0, ROLES.index(role) + 1), lot


def street_segment_id(edge, index):
    (i, j), (next_i, next_j) = edge
    return f"{i},{j}/{next_i},{next_j}/{index}"


def forecourt_frontages(cell, parcel, target, streets):
    i, j = cell
    center = parcel.centroid.coords[0]
    margin = CIVILIAN_APPROACH_WIDTH / 2 + ROAD_CLIP_MARGIN
    sides = (
        (((i, j), (i + 1, j)), 0, 1),
        (((i, j + 1), (i + 1, j + 1)), 0, -1),
        (((i, j), (i, j + 1)), 1, 1),
        (((i + 1, j), (i + 1, j + 1)), 1, -1),
    )
    bounds = parcel.bounds
    points = target.coords[0]
    for edge, along, inward in sides:
        across = 1 - along
        parcel_front = bounds[across + (2 if inward < 0 else 0)]
        for index, street in enumerate(streets.get(edge, ())):
            street_bounds = street.bounds
            low = max(bounds[along] + margin, street_bounds[along])
            high = min(bounds[along + 2] - margin, street_bounds[along + 2])
            if low > high:
                continue
            towards = list(center)
            towards[across] = street_bounds[across]
            positions = dict.fromkeys(max(low, min(high, pos)) for pos in (points[along], center[along]))
            for position in positions:
                junction = towards.copy()
                junction[along] = position
                entrance = junction.copy()
                entrance[across] = parcel_front + inward * margin
                yield (Point(entrance).distance(target), street_segment_id(edge, index), street,
                       LineString([entrance, junction]), Point(towards))


def civilian_street_access(node, target, max_distance, streets, backward, land, blocked, cell_grade,
                           include_street_id=False):
    candidates = (
        (piece.distance(target), edge, index, piece)
        for edge, pieces in streets.items()
        for index, piece in enumerate(pieces)
    )
    for distance, edge, index, piece in sorted(row for row in candidates if row[0] <= max_distance):
        approach = shapely.shortest_line(target, piece)
        at_junction = distance <= GEOMETRY_TOLERANCE
        if not at_junction:
            surface = approach.buffer(CIVILIAN_APPROACH_WIDTH / 2, cap_style="flat")
            if (not land.covers(surface) or blocked.intersects(surface)
                    or maximum_covered_grade(surface, cell_grade) > MAX_STREET_GRADE):
                continue
        junction = tuple(approach.coords[-1])
        access = {
            **node,
            "access_status": "at_generated_junction" if at_junction else "simulated_approach",
            "street_junction": list(backward.transform(*junction)),
            "generated_street": mapping(transform(piece, backward)),
            "approach": mapping(transform(approach, backward)) if not at_junction else None,
        }
        if include_street_id:
            access["generated_street_id"] = street_segment_id(edge, index)
        return access, None if at_junction else approach
    return {**node, "access_status": "no_buildable_approach"}, None


class NoBuildableCityLayout(ValueError):
    pass


def build_city(city, terrain, transport_data):
    origin = city["point"]
    try:
        return build_city_at(city, terrain, transport_data, origin)
    except NoBuildableCityLayout:
        construction = city["construction"]
        seed = construction.get("seed")
        if (not seed or seed == origin or len(seed) != 2
                or not (-180 <= seed[0] <= 180 and -90 <= seed[1] <= 90)):
            raise
        layout, rows = build_city_at(city, terrain, transport_data, seed)
        layout["wwo"]["layout_seed"] = {
            "kind": "frozen_construction_seed",
            "point": seed,
            "precision": construction.get("seed_precision"),
            "roster_point": origin,
            "roster_point_source": city.get("point_source"),
            "reason": "No buildable plots around the roster point using QWG land and QPK relief.",
        }
        return layout, rows


def build_city_at(city, terrain, transport_data, origin):
    kit, binding, anchors, _, rail_corridors, civilian_ports, network = official_inputs(city, transport_data)
    forward, backward = transforms(origin)
    peer = forward.transform(*roster_city(binding["peer"])["point"]) if "peer" in binding else None
    formal_roads = [anchor for anchor in anchors if anchor["mode"] == "main_road"]
    main_road = min(formal_roads, key=lambda anchor: math.hypot(*forward.transform(*anchor["point"])),
                    default=None)
    axis_origin = main_road["point"] if main_road else origin
    offset_x, offset_y = forward.transform(*axis_origin)
    missing = [mode for mode in ("rail", "port", "main_road") if not any(row["mode"] == mode for row in anchors)]
    population = city["selected_observation"]["population_value"]
    # Population sizes the reconstruction. It does not supply a surveyed urban boundary.
    radius = procedural_city_radius_m(population)
    spacing_x = 2 * kit["depth_m"][1] + 7 * kit["frontage_m"][1]
    spacing_y = 2 * kit["depth_m"][1] + 6 * kit["frontage_m"][1]
    block_size = max(spacing_x, spacing_y)
    shore_margin = radius + 2.0 * block_size
    center_lon = origin[0]
    extent = city_bounds(backward, center_lon, shore_margin)
    shoreline_land = terrain.land_geometry(extent)
    city_extent = city_bounds(backward, center_lon, radius)
    land = transform(shoreline_land.intersection(box(*city_extent)), forward)
    shapely.prepare(land)
    dry_blocks = land.buffer(-7.5)
    # Leave a margin when clipping centerlines, then check the actual full-width strip.
    dry_streets = {width: land.buffer(-width / 2 - ROAD_CLIP_MARGIN) for width in (7.0, 15.0)}
    # The search window is inside the QWG query. Its artificial edge cannot be a shore.
    water_window = radius + block_size
    wet = box(-water_window, -water_window, water_window, water_window).difference(
        transform(shoreline_land, forward))

    guards = {key: transform(geometry, forward) for key, geometry in protected_city_areas(city["city_id"]).items()}
    guarded = shapely.union_all(list(guards.values()))
    shapely.prepare(guarded)
    protected_block_margin = guarded.buffer(ROAD_CLIP_MARGIN)
    protected_street_margins = {width: guarded.buffer(width / 2 + ROAD_CLIP_MARGIN) for width in dry_streets}
    shapely.prepare(protected_block_margin)
    for margin in protected_street_margins.values():
        shapely.prepare(margin)

    @cache
    def height(x, y):
        return terrain.elevation(*backward.transform(x, y))

    @cache
    def cell_grade(column, row):
        # The QPK grid cannot resolve individual street grades.
        nx = column * RELIEF_SPACING
        ny = row * RELIEF_SPACING
        half = RELIEF_SPACING / 2.0
        return math.hypot(height(nx + half, ny) - height(nx - half, ny),
                          height(nx, ny + half) - height(nx, ny - half)) / RELIEF_SPACING

    features = []

    def feature(geometry, kind, **properties):
        properties["kind"] = kind
        features.append({"type": "Feature", "geometry": mapping(transform(geometry, backward)),
                         "properties": properties})
        return properties

    def street_point(node):
        return offset_x + node[0] * spacing_x, offset_y + node[1] * spacing_y

    def parcel_bounds(i, j):
        x, y = street_point((i, j))
        right, top = street_point((i + 1, j + 1))
        return (x + street_width(i) / 2, y + street_width(j) / 2,
                right - street_width(i + 1) / 2, top - street_width(j + 1) / 2)

    cells, roads = {}, {}
    for i in range(-math.ceil(radius / spacing_x), math.ceil(radius / spacing_x)):
        for j in range(-math.ceil(radius / spacing_y), math.ceil(radius / spacing_y)):
            x, y = offset_x + i * spacing_x, offset_y + j * spacing_y
            cx, cy = x + spacing_x / 2, y + spacing_y / 2
            distance = math.hypot(cx, cy)
            half_diagonal = math.hypot(spacing_x, spacing_y) / 2
            if distance > radius or (peer and math.hypot(cx - peer[0], cy - peer[1]) < distance + half_diagonal):
                continue
            block = box(x, y, *street_point((i + 1, j + 1)))
            footprint = block.buffer(7.5)
            if not land.covers(footprint):
                block = polygonal(block.intersection(dry_blocks))
                if block.is_empty:
                    continue
                footprint = block.buffer(7.5)
            clipped = clip_protected_area(block, protected_block_margin)
            if clipped is not block:
                block = polygonal(clipped)
                if block.is_empty:
                    continue
                footprint = block.buffer(7.5)
            slope = maximum_covered_grade(footprint, cell_grade)
            if slope > MAX_STREET_GRADE:
                continue
            parcel = polygonal(block.intersection(box(*parcel_bounds(i, j))))
            if parcel.is_empty:
                continue
            cells[i, j] = (block, parcel, distance, slope)
            corners = ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1))
            for first, second in zip(corners, corners[1:] + corners[:1]):
                edge = tuple(sorted((first, second)))
                roads[edge] = street_width(first[0] if first[0] == second[0] else first[1])

    if not cells:
        raise NoBuildableCityLayout(f"No buildable QWG land and QPK relief for {city['city_id']}")

    street_segments = {}
    for (first, second), width in roads.items():
        line = LineString([street_point(first), street_point(second)])
        main_axis = first[1] == second[1] == 0
        full_width = line.buffer(width / 2, cap_style="flat")
        dry_line = line if land.covers(full_width) else line.intersection(dry_streets[width])
        pieces = shapely.get_parts(clip_protected_area(dry_line, protected_street_margins[width]))
        segments = []
        for piece in pieces:
            if piece.geom_type != "LineString" or piece.length <= ROAD_CLIP_MARGIN:
                continue
            full_width = piece.buffer(width / 2, cap_style="flat")
            if (not land.covers(full_width) or guarded.intersects(full_width)
                    or maximum_covered_grade(full_width, cell_grade) > MAX_STREET_GRADE):
                continue
            # Clipping can separate the two ends of a street. Only a surviving
            # junction is shared with neighbouring streets.
            street_id = street_segment_id((first, second), len(segments))
            junctions = [list(node) for node in (first, second)
                         if piece.distance(Point(*street_point(node))) <= GEOMETRY_TOLERANCE]
            feature(piece, "road", street_id=street_id, junctions=junctions, width_m=width,
                    role="layout_axis" if main_axis else "district" if width > 7 else "local")
            segments.append(piece)
        street_segments[first, second] = segments

    access_clearance = []
    connected_rail = {}
    for anchor in anchors:
        target = Point(*forward.transform(*anchor["point"]))
        candidates = set()
        for segments in street_segments.values():
            for segment in segments:
                if segment.distance(target) <= 3 * block_size:
                    candidates.update((segment.coords[0], segment.coords[-1],
                                       segment.interpolate(segment.project(target)).coords[0]))
        usable_nodes = sorted(candidates, key=lambda point: (Point(point).distance(target), point))
        anchor_id = anchor.get("station_id", anchor.get("node_id"))
        own_guard = guards.get(anchor_id)
        station_margin = own_guard.buffer(3.5 + ROAD_CLIP_MARGIN) if own_guard is not None else None
        anchor["access_status"] = "no_buildable_approach"
        for point in usable_nodes:
            node = Point(point)
            if node.distance(target) <= GEOMETRY_TOLERANCE:
                anchor["access_status"] = "at_generated_junction"
                break
            approach = LineString([node, target])
            if approach.length > 3 * block_size:
                break
            if station_margin is not None:
                approach = clip_protected_area(approach, station_margin)
            if (approach.is_empty or approach.geom_type != "LineString"
                    or approach.distance(node) > GEOMETRY_TOLERANCE):
                continue
            clearance = approach.buffer(3.5, cap_style="flat")
            if (not land.covers(clearance) or guarded.intersects(clearance)
                    or maximum_covered_grade(clearance, cell_grade) > MAX_STREET_GRADE):
                continue
            access_clearance.append(clearance)
            feature(approach, "road", width_m=7.0, role="transport_approach", anchor_id=anchor_id)
            anchor["access_status"] = "simulated_approach"
            break
        feature(target, "transport_anchor", **anchor)
        if anchor["mode"] == "rail" and anchor["access_status"] != "no_buildable_approach":
            connected_rail[anchor_id] = target

    local_corridors = {key: transform(geometry, forward) for key, geometry in rail_corridors.items()}
    # A display clearance around the bounded reference, with its source uncertainty retained.
    rail_clearance = [line.buffer(12.0) for line in local_corridors.values()]
    clearance = shapely.union_all([*access_clearance, *rail_clearance])
    shapely.prepare(clearance)
    edge = [cell for cell, (block, _, distance, _) in cells.items()
            if distance >= radius * 0.83 and not clearance.intersects(block)]
    if len(edge) < 2:
        raise ValueError(f"No separate buildable industrial and military reserves for {city['city_id']}")
    industry_points = [Point(*forward.transform(*anchor["point"])) for anchor in anchors
                       if anchor["mode"] in {"rail", "port"}]
    if not industry_points:
        industry_points = [Point(offset_x - radius, offset_y)]
    industry = min(edge, key=lambda cell: min(
        cells[cell][0].distance(point) for point in industry_points
    ))
    # Reserve an unused generated perimeter parcel by its local game address.
    military = min(cell for cell in edge if cell != industry)
    reserves = {industry: "reserved_industrial", military: "reserved_military"}

    service = {}
    available = {cell: block for cell, (block, _, _, _) in cells.items()
                 if cell not in reserves and not clearance.intersects(block)}
    network_access = []
    network_road = None
    if network:
        major_streets = {edge: segments for edge, segments in street_segments.items()
                         if roads[edge] > CIVILIAN_APPROACH_WIDTH}
        blocked = shapely.union_all([guarded, clearance, *(
            parcel for cell, (_, parcel, _, _) in cells.items() if cell not in available)])
        surfaces = []
        primary_nodes = {}
        local_approaches = [(anchor, Point(*forward.transform(*anchor["point"])))
                            for anchor in anchors if anchor["access_status"] != "no_buildable_approach"]
        for node in network["network_nodes"]:
            mode = node["mode"]
            target = Point(*forward.transform(*node["point"]))
            position = (mode, tuple(node["point"]))
            previous = primary_nodes.get(position)
            if previous is not None:
                network_access.append({**node, "shared_network_node_id": previous["node_id"]})
                continue
            local_anchor = next((anchor for anchor, point in local_approaches
                                 if anchor["mode"] == mode and point.distance(target) <= GEOMETRY_TOLERANCE), None)
            if local_anchor is not None:
                access = {**node, "access_status": local_anchor["access_status"],
                          "shared_local_anchor_id": local_anchor.get("station_id", local_anchor.get("node_id"))}
                primary_nodes[position] = access
                network_access.append(access)
                continue
            access, approach = civilian_street_access(
                node, target, 3 * block_size, major_streets if mode == "main_road" else street_segments,
                backward, land, blocked, cell_grade, include_street_id=True)
            primary_nodes[position] = access
            network_access.append(access)
            if approach is not None:
                feature(approach, "road", width_m=CIVILIAN_APPROACH_WIDTH, role="transport_approach",
                        anchor_id=node["node_id"], mode=mode, access="civilian")
                surfaces.append(approach.buffer(CIVILIAN_APPROACH_WIDTH / 2, cap_style="flat"))
        clearance = shapely.union_all([clearance, *surfaces])
        shapely.prepare(clearance)
        available = {cell: block for cell, block in available.items() if not clearance.intersects(block)}

        def place_network_service(access, candidates, limit, use, role):
            keys = ("mode", "node_id", "point", "coordinate_role", "source", "source_kind", "coordinate_uncertainty_m")
            if access["access_status"] == "simulated_forecourt_approach":
                keys += ("entrance_point", "entrance_offset_m", "generated_street_id")
            source = {"kind": "civilian_network_reference", **{key: access[key] for key in keys if key in access}}
            chosen = []
            for cell, towards in candidates:
                if cell in service or not any(service_buildings(cells[cell][1], towards, role, clearance, backward)):
                    continue
                service[cell] = (use, role, towards, source)
                chosen.append(list(cell))
                if len(chosen) == limit:
                    break
            return chosen

        def snap_forecourt(access, target):
            source_error = access.get("coordinate_uncertainty_m")
            search_radius = network["search_radius_m"]
            limit = min(2 * block_size, search_radius)
            if source_error is not None:
                limit = min(limit, source_error)
            search_center = Point(*forward.transform(*city["point"]))
            nearest = sorted((cells[cell][1].distance(target), cell) for cell in available if cell not in service)
            for distance, cell in nearest:
                if distance > limit:
                    break
                block, parcel, _, _ = cells[cell]
                frontages = sorted(forecourt_frontages(cell, parcel, target, street_segments), key=lambda row: row[:2])
                for offset, street_id, street, approach, towards in frontages:
                    entrance, junction = map(Point, approach.coords)
                    if offset > limit or entrance.distance(search_center) > search_radius:
                        continue
                    surface = approach.buffer(CIVILIAN_APPROACH_WIDTH / 2, cap_style="flat")
                    if (not parcel.covers(entrance.buffer(CIVILIAN_APPROACH_WIDTH / 2))
                            or street.distance(junction) > GEOMETRY_TOLERANCE
                            or not block.covers(surface) or not land.covers(surface)
                            or blocked.intersects(surface) or clearance.intersects(surface)
                            or maximum_covered_grade(surface, cell_grade) > MAX_STREET_GRADE):
                        continue
                    new_clearance = clearance.union(surface)
                    if any(service_buildings(parcel, towards, "transport_auxiliary", new_clearance, backward)):
                        access.update(access_status="simulated_forecourt_approach",
                                      entrance_point=list(backward.transform(*entrance.coords[0])),
                                      entrance_offset_m=round(offset, 3),
                                      street_junction=list(backward.transform(*junction.coords[0])),
                                      generated_street_id=street_id,
                                      generated_street=mapping(transform(street, backward)),
                                      approach=mapping(transform(approach, backward)))
                        feature(approach, "road", width_m=CIVILIAN_APPROACH_WIDTH, role="transport_approach",
                                anchor_id=access["node_id"], mode="rail", access="civilian")
                        return cell, towards, entrance, new_clearance
            return None

        for access in primary_nodes.values():
            mode = access["mode"]
            target = Point(*forward.transform(*access["point"]))
            parcels = {}
            if "shared_local_anchor_id" in access:
                access["placement_status"] = "shared_local_reference"
                continue
            if mode == "rail":
                nearby = sorted((block.distance(target), cell) for cell, block in available.items()
                                if cell not in service and block.distance(target) <= 2 * block_size)
                snapped = snap_forecourt(access, target) if access["access_status"] == "no_buildable_approach" else None
                if snapped is not None:
                    cell, towards, target, clearance = snapped
                    shapely.prepare(clearance)
                    parcels["station_forecourt"] = place_network_service(
                        access, ((cell, towards),), 1, "station_forecourt", "transport_auxiliary")
                    nearby.sort(key=lambda row: (available[row[1]].distance(target), row[1]))
                else:
                    parcels["station_forecourt"] = place_network_service(
                        access, ((cell, target) for distance, cell in nearby if distance <= block_size),
                        1, "station_forecourt", "transport_auxiliary")
                parcels["rail_industry"] = place_network_service(
                    access, ((cell, target) for _, cell in nearby), 2, "rail_industry", "workshop")
            if mode == "port":
                coastal_sites = {cell: block for cell, block in available.items() if cell not in service}
                if access.get("source_kind") != "network_settlement":
                    coastal_sites = {cell: block for cell, block in coastal_sites.items()
                                     if block.distance(target) <= 2 * block_size}
                count = min(6, 1 + math.ceil(math.sqrt(population / 100_000)))
                parcels["waterfront_storage"] = place_network_service(
                    access, waterfront_blocks(coastal_sites, wet, block_size, target, count),
                    count, "waterfront_storage", "warehouse")
                waterfront = [available[tuple(cell)] for cell in parcels["waterfront_storage"]]
                if waterfront:
                    shore = shapely.union_all(waterfront)
                    nearby = sorted((block.distance(shore), cell) for cell, block in available.items()
                                    if cell not in service and block.distance(shore) <= block_size)
                    parcels["port_industry"] = place_network_service(access, (
                        (cell, Point(shapely.shortest_line(available[cell].centroid, shore).coords[-1]))
                        for _, cell in nearby
                    ), 2, "port_industry", "workshop")
            access["parcel_ids"] = parcels
            if any(parcels.values()):
                access["placement_status"] = "simulated_layout"
            elif mode == "port":
                access["placement_status"] = "no_buildable_waterfront"
            elif mode == "rail":
                access["placement_status"] = "no_buildable_station_area"
            else:
                access["placement_status"] = access["access_status"]
            if mode in missing and (any(parcels.values()) or
                                    (mode == "main_road" and access["access_status"] != "no_buildable_approach")):
                missing.remove(mode)

        if main_road is None and "rail" in missing and "port" in missing:
            network_road = next((access for access in primary_nodes.values()
                                 if access["mode"] == "main_road" and "street_junction" in access), None)
            if network_road is not None:
                junction = Point(*forward.transform(*network_road["street_junction"]))
                frontage = sorted(cell for cell, block in available.items()
                                  if block.distance(junction) <= GEOMETRY_TOLERANCE)
                network_road["parcel_ids"]["main_road_frontage"] = place_network_service(
                    network_road, ((cell, junction) for cell in frontage), 1, "main_road_frontage", "shop")

        for access in network_access:
            if "shared_network_node_id" in access:
                primary = primary_nodes[access["mode"], tuple(access["point"])]
                for key in ("access_status", "street_junction", "generated_street_id", "shared_local_anchor_id",
                            "entrance_point", "entrance_offset_m", "placement_status", "parcel_ids"):
                    if key in primary:
                        access[key] = primary[key]

    formal_port = min((anchor for anchor in anchors if anchor["mode"] == "port"),
                      key=lambda anchor: math.hypot(*forward.transform(*anchor["point"])), default=None)
    shore_reference = Point(*forward.transform(*formal_port["point"])) if formal_port else (
        Point(*forward.transform(*network_road["street_junction"])) if network_road else Point(offset_x, offset_y))
    shore_source = {"kind": "qwg_shore",
                    "guidance": "formal_port_reference" if formal_port else
                    "generated_main_road_junction" if network_road else
                    "formal_main_road_node" if main_road else "frozen_city_point_axis"}
    if formal_port or main_road or network_road:
        shore_source["node_id"] = (formal_port or main_road or network_road)["node_id"]
    if not any(placement[0] == "waterfront_storage" for placement in service.values()):
        available_shore = {cell: block for cell, block in available.items() if cell not in service}
        for cell, coast in waterfront_blocks(available_shore, wet, block_size,
                                             shore_reference, min(6, 1 + math.ceil(math.sqrt(population / 100_000)))):
            service[cell] = ("waterfront_storage", "warehouse", coast, shore_source)

    for anchor in anchors:
        if anchor["mode"] != "rail":
            continue
        station_id, corridor_id = anchor["station_id"], anchor["corridor_id"]
        corridor = local_corridors[corridor_id]
        station = connected_rail.get(station_id)
        if station is not None:
            front = min((cell for cell in available if cell not in service
                         and available[cell].distance(station) <= block_size),
                        key=lambda cell: (available[cell].distance(station), cell), default=None)
            if front is not None:
                source = {"kind": "formal_rail_station_reference", "station_id": station_id,
                          "uncertainty_m": anchor["coordinate_uncertainty_m"]}
                service[front] = ("station_forecourt", "transport_auxiliary", station, source)
        industry_blocks = sorted((cell for cell in available if cell not in service
                                  and available[cell].distance(corridor) <= 2 * block_size),
                                 key=lambda cell: (available[cell].distance(corridor),
                                                   available[cell].distance(Point(offset_x, offset_y)), cell))
        for cell in industry_blocks[:2]:
            toward = Point(shapely.shortest_line(available[cell].centroid, corridor).coords[-1])
            source = {"kind": "formal_rail_corridor_reference", "corridor_id": corridor_id,
                      "uncertainty_m": anchor["corridor_uncertainty_m"]}
            service[cell] = ("rail_industry", "workshop", toward, source)

    civilian_access = []
    frontage_clearance = clearance
    if civilian_ports:
        occupied = (parcel for cell, (_, parcel, _, _) in cells.items() if cell not in available or cell in service)
        blocked = shapely.union_all([guarded, *occupied])
        approach_surfaces = []
        for port in civilian_ports:
            target = Point(*forward.transform(*port["geometry"]["coordinates"]))
            access, approach = civilian_street_access(
                port, target, port["coordinate_uncertainty_m"], street_segments, backward, land, blocked, cell_grade,
            )
            civilian_access.append(access)
            if approach is not None:
                feature(approach, "road", width_m=CIVILIAN_APPROACH_WIDTH, role="transport_approach",
                        anchor_id=access["id"], access="civilian")
                approach_surfaces.append(approach.buffer(CIVILIAN_APPROACH_WIDTH / 2, cap_style="flat"))
        frontage_clearance = shapely.union_all([clearance, *approach_surfaces])
        shapely.prepare(frontage_clearance)
        if "port" in missing and any(access["access_status"] != "no_buildable_approach" for access in civilian_access):
            missing.remove("port")

    def placements():
        for (i, j), (block, parcel, distance, slope) in cells.items():
            left, bottom, right, top = parcel_bounds(i, j)
            parcel_id = [i, j]
            if (i, j) in reserves:
                point = parcel.representative_point()
                reserve = {"type": reserves[i, j], "parcel_id": parcel_id, "availability": "unallocated",
                           "point": list(backward.transform(point.x, point.y)),
                           "heading_degrees": 90.0, "capacity_m2": round(parcel.area)}
                reserve_metadata.append(reserve)
                feature(parcel, "landuse", use=reserve["type"],
                        **{key: value for key, value in reserve.items() if key != "type"})
                continue
            if (i, j) in service:
                use, role, towards, source = service[i, j]
                rows = list(service_buildings(parcel, towards, role, clearance, backward))
                if rows:
                    service_plot = feature(parcel, "landuse", parcel_id=parcel_id, use=use, source=source,
                                           status="simulated_layout", coarse_grade=round(slope, 4))
                    for row, lot in rows:
                        yield (*row, (service_plot, "service", lot))
                    continue
            if frontage_clearance.intersects(parcel):
                parcel = polygonal(parcel.difference(frontage_clearance))
                if parcel.is_empty:
                    continue
            shapely.prepare(parcel)
            plot = feature(parcel, "block", parcel_id=parcel_id, role="street_frontage", coarse_grade=round(slope, 4))
            maximum_depth = kit["depth_m"][1] + kit["setback_m"][1]
            court = box(left + maximum_depth, bottom + maximum_depth,
                        right - maximum_depth, top - maximum_depth)
            court = polygonal(parcel.intersection(court))
            if not court.is_empty:
                feature(court, "landuse", use="courtyard" if kit["court"] == "enclosed" else "rear_open_space")
            for side, (edge, start, end, front, direction, horizontal, district) in enumerate((
                (((i, j), (i + 1, j)), left, right, bottom, 1, True, j % 5 == 0),
                (((i, j + 1), (i + 1, j + 1)), left, right, top, -1, True, (j + 1) % 5 == 0),
                (((i, j), (i, j + 1)), bottom + maximum_depth, top - maximum_depth, left, 1, False, i % 5 == 0),
                (((i + 1, j), (i + 1, j + 1)), bottom + maximum_depth, top - maximum_depth, right, -1, False, (i + 1) % 5 == 0),
            )):
                segments = street_segments.get(edge, [])
                if not segments:
                    continue
                street_x, street_y = street_point(edge[0])
                frontage_min, frontage_max = kit["frontage_m"]
                target = (frontage_min + frontage_max) / 2
                count = max(1, round((end - start) / target))
                frontage = (end - start) / count
                for lot in range(count):
                    along = start + (lot + 0.5) * frontage
                    variation = ((i * 7 + j * 11 + side * 5 + lot * 3) % 17) / 16
                    depth = kit["depth_m"][0] + variation * (kit["depth_m"][1] - kit["depth_m"][0])
                    setback = kit["setback_m"][0] + variation * (kit["setback_m"][1] - kit["setback_m"][0])
                    inward = front + direction * (setback + depth / 2)
                    x, y = (along, inward) if horizontal else (inward, along)
                    width = min(frontage_max, frontage - 0.2)
                    half_x, half_y = (width / 2, depth / 2) if horizontal else (depth / 2, width / 2)
                    footprint = box(x - half_x, y - half_y, x + half_x, y + half_y)
                    if not parcel.covers(footprint) or frontage_clearance.intersects(footprint):
                        continue
                    access = Point(along, street_y) if horizontal else Point(street_x, along)
                    if (not any(segment.distance(access) <= GEOMETRY_TOLERANCE for segment in segments)
                            or not block.covers(LineString([access.coords[0], (x, y)]))):
                        continue
                    floor_count = kit["storeys"][0] + (i + j + side + lot) % (
                        kit["storeys"][1] - kit["storeys"][0] + 1)
                    lon, lat = backward.transform(x, y)
                    if district and lot % 3 == 0:
                        role = "shop"
                    elif distance > radius * 0.8 and variation < 0.5:
                        role = "low_home"
                    elif kit["court"] in {"enclosed", "passage"} and lot % 3 == 1:
                        role = "courtyard_home"
                    else:
                        role = "street_row"
                    if horizontal:
                        angle = math.pi if direction > 0 else 0.0
                    else:
                        angle = direction * math.pi / 2
                    yield (x, y, lon, lat, angle, width, depth, floor_count * 3.2, ROLES.index(role) + 1,
                           (plot, str(side), lot))

    reserve_metadata = []
    fallback_kind = "frozen_city_point_axis" if origin == city["point"] else "frozen_construction_seed_axis"
    transport = {
        "shard": binding.get("shard"), "anchors": anchors, "missing": missing,
        "layout_fallback": {"kind": "formal_main_road_node" if main_road else fallback_kind,
                            "point": axis_origin, "node_id": main_road["node_id"] if main_road else None,
                            "point_surface": "land" if terrain.water_area(*axis_origin) == 1 else "water",
                            "for_modes": [mode for mode in missing if mode in {"rail", "port"}]},
    }
    if network_road is not None:
        transport["layout_fallback"].update(kind="generated_main_road_junction",
                                            point=network_road["street_junction"], point_surface="land",
                                            node_id=network_road["node_id"],
                                            street_id=network_road["generated_street_id"],
                                            parcel_ids=network_road["parcel_ids"]["main_road_frontage"])
    if civilian_access:
        transport["civilian_ports"] = civilian_access
    if network_access:
        transport["network_nodes"] = network_access
        transport["search_radius_m"] = network["search_radius_m"]
    nominal_batch = city["nominal_batch"]
    density_tier = nominal_batch if nominal_batch is not None else city["batch"]
    metadata = {
        "city_id": city["city_id"], "name": city["name"], "origin": origin,
        "population": city["selected_observation"], "kit": kit["id"], "transport": transport,
        "residential_density": {
            "nominal_batch": nominal_batch,
            "kit_min_depth_m": kit["depth_m"][0],
            "extra_depth_share": RESIDENTIAL_DEPTH_SHARE[density_tier],
            "basis": "Simulation parameter derived from the frozen adopted population tier.",
        },
        "reserves": reserve_metadata, "adjacent_city": binding.get("peer"),
        "method": "Simulated circa-1900 layout. Land comes from QWG. Grades use coarse QPK elevation.",
    }
    if nominal_batch is None:
        metadata["residential_density"].update(
            simulation_batch=density_tier,
            basis="Simulation parameter from the frozen construction batch; no nominal population tier.",
        )
    if guards:
        metadata["protected_place_ids"] = list(guards)
    return {"type": "FeatureCollection", "wwo": metadata, "features": features}, placements()

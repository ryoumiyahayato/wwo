"""Bind 1900 civilian city layouts to local facts and the opening game network.

Pass the JSON array from wwo-formal-state export-city-transport-nodes. Network
display points can guide simulated layouts; only local facts locate facilities.
"""

import argparse
import json
import math
from collections import Counter, defaultdict
from pathlib import Path

from city_landscape_roster import DATA, REFERENCE_DATE, ROOT, json_file, procedural_city_radius_m, read_roster


# Paris and New York already have authored transport inputs.
EXCLUDED_CITIES = {"reba:chandler:1081", "reba:chandler:996"}
LOCAL_MODES = {"station": "rail", "port": "port", "main_road": "main_road"}
NETWORK_ROLES = {"SETTLEMENT_DISPLAY_ONLY", "PROTOTYPE_PORT_DISPLAY_POINT"}
NETWORK_BINDING = "network_nodes"


def distance_m(left, right):
    lon1, lat1 = map(math.radians, left)
    lon2, lat2 = map(math.radians, right)
    h = (math.sin((lat2 - lat1) / 2) ** 2
         + math.cos(lat1) * math.cos(lat2) * math.sin((lon2 - lon1) / 2) ** 2)
    return 2 * 6_371_000 * math.asin(math.sqrt(min(1.0, h)))


def nearest_city(point, cities):
    matches = []
    for city in cities:
        distance = distance_m(point, city["point"])
        if distance <= city["search_radius_m"]:
            matches.append((distance, city["city_id"]))
    return min(matches, default=None)


def local_points():
    for path in sorted((ROOT / "data/local").glob("*.json")):
        shard = json_file(path)
        metadata = shard.get("metadata", {})
        anchor = metadata.get("anchor_place_id")
        if metadata.get("schema_id") != "local_spatial_content_r1" or not anchor:
            continue
        if not metadata["valid_from"] <= REFERENCE_DATE < metadata["valid_to"]:
            continue
        sources = {row["source_id"] for row in shard.get("source_registry", {}).get("sources", ())}
        for fact in shard.get("evidence_catalog", {}).get("facts", ()):
            value = fact["value"]
            if not isinstance(value, dict):
                continue
            mode = LOCAL_MODES.get(value.get("transport_symbol"))
            geometry = value.get("geometry", {})
            if not mode or geometry.get("type") != "Point":
                continue
            if (fact.get("review_status") != "HISTORICAL_EVIDENCE"
                    or value.get("source_type") != "HISTORICAL_EVIDENCE"
                    or fact["source_id"] not in sources
                    or not value["valid_from"] <= REFERENCE_DATE < value["valid_to"]):
                continue
            yield anchor, {
                "mode": mode,
                "node_id": fact["subject_id"],
                "point": geometry["coordinates"],
                "coordinate_role": value["coordinate_role"],
                "source": path.relative_to(ROOT).as_posix(),
                "source_kind": "local_facility",
                "source_id": fact["source_id"],
                "source_version": fact["source_version"],
                "source_locator": fact["source_locator"],
                "fact_id": fact["fact_id"],
                "coordinate_uncertainty_m": value["coordinate_uncertainty_m"],
                "transport_evidence_class": value["transport_evidence_class"],
                "historical_connection_ids": value.get("historical_connection_ids", []),
                "network_evidence": [],
                "prototype_only": False,
            }


def network_points(path):
    grouped = defaultdict(list)
    for row in json_file(path):
        if row["mode"] not in LOCAL_MODES.values() or row["coordinate_role"] not in NETWORK_ROLES:
            raise ValueError(f"Unexpected opening transport node: {row['node_id']}")
        grouped[row["mode"], row["node_id"]].append(row)

    for (mode, node_id), rows in sorted(grouped.items()):
        first = rows[0]
        if any(row["point"] != first["point"] or row["coordinate_role"] != first["coordinate_role"]
               for row in rows):
            raise ValueError(f"Conflicting coordinates or roles for {mode} node {node_id}")
        evidence = sorted({(row["prototype_only"], row["segment_id"], row["source"]) for row in rows})
        prototype_only, segment_id, source = evidence[0]
        yield {
            "mode": mode,
            "node_id": node_id,
            "point": first["point"],
            "coordinate_role": first["coordinate_role"],
            "source": source,
            "source_kind": "network_settlement",
            "segment_id": segment_id,
            "coordinate_uncertainty_m": None,
            "prototype_only": prototype_only,
            "network_evidence": [
                {"segment_id": segment, "source": citation, "prototype_only": prototype}
                for prototype, segment, citation in evidence
            ],
        }


def bind_nodes(cities, node_path):
    by_place = defaultdict(list)
    for city in cities:
        for place_id in city.get("existing_place_ids", ()):
            by_place[place_id].append(city)

    assigned = defaultdict(dict)
    for place_id, node in local_points():
        match = nearest_city(node["point"], by_place[place_id])
        if match and match[1] not in EXCLUDED_CITIES:
            distance, city_id = match
            assigned[city_id][node["mode"], node["node_id"]] = {**node, "distance_m": distance}

    local_modes = {city_id: {mode for mode, _ in nodes} for city_id, nodes in assigned.items()}
    for node in network_points(node_path):
        match = nearest_city(node["point"], cities)
        if not match:
            continue
        distance, city_id = match
        mode = node["mode"]
        if city_id not in EXCLUDED_CITIES and mode not in local_modes.get(city_id, ()):
            assigned[city_id][mode, node["node_id"]] = {**node, "distance_m": distance}
    return assigned


def format_table(path, table, compact_rows=False):
    # Preserve the existing spelling and formatting of unedited rows, including authored inputs.
    original = path.read_text(encoding="utf-8-sig")
    decoder = json.JSONDecoder()
    old_entries = {}
    cursor = original.index("{") + 1
    for _ in json.loads(original):
        entry = original[cursor:].lstrip(" ,\t\r\n")
        key, key_end = decoder.raw_decode(entry)
        start = entry.index(":", key_end) + 1
        value_text = entry[start:].lstrip()
        value, value_end = decoder.raw_decode(value_text)
        cursor = len(original) - len(value_text) + value_end
        old_entries[key] = (value, value_text[:value_end])

    entries = []
    for key, value in table.items():
        if key in old_entries and old_entries[key][0] == value:
            rendered = old_entries[key][1]
        else:
            indent = None if compact_rows and all(not isinstance(v, (list, dict)) for v in value.values()) else 2
            rendered = json.dumps(value, ensure_ascii=False, indent=indent).replace("\n", "\n  ")
        entries.append(f"  {json.dumps(key, ensure_ascii=False)}: {rendered}")
    return "{\n" + ",\n".join(entries) + "\n}\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("opening_transport_nodes", type=Path)
    args = parser.parse_args()

    roster = read_roster()
    if roster["status"] != "frozen" or roster["reference_date"] != REFERENCE_DATE:
        raise ValueError(f"Expected the frozen {REFERENCE_DATE} city roster")
    cities = [
        {**city, "search_radius_m": procedural_city_radius_m(city["selected_observation"]["population_value"])}
        for city in roster["candidates"] if city.get("batch") in (7, 8, 9)
    ]
    shards_path = DATA / "civilian-transport.json"
    bindings_path = DATA / "procedural-inputs.json"
    shards = json_file(shards_path)
    bindings = json_file(bindings_path)
    assigned = bind_nodes(cities, args.opening_transport_nodes)
    for city in sorted(cities, key=lambda row: row["city_id"]):
        city_id = city["city_id"]
        if city_id in EXCLUDED_CITIES:
            continue
        binding = bindings[city_id]
        shard = shards.get(city_id, {}).copy()
        nodes = assigned.get(city_id)
        if nodes:
            radius = round(city["search_radius_m"], 3)
            shard[NETWORK_BINDING] = [
                {**node, "distance_m": min(round(node["distance_m"]), radius)}
                for _, node in sorted(nodes.items())
            ]
            shard["search_radius_m"] = radius
            binding["civilian_transport"] = NETWORK_BINDING
        elif NETWORK_BINDING in shard:
            del shard[NETWORK_BINDING], shard["search_radius_m"]
            if binding.get("civilian_transport") == NETWORK_BINDING:
                del binding["civilian_transport"]
        if shard:
            shards[city_id] = shard
        else:
            shards.pop(city_id, None)

    rendered_shards = format_table(shards_path, shards)
    rendered_bindings = format_table(bindings_path, bindings, compact_rows=True)
    for path, rendered in ((shards_path, rendered_shards), (bindings_path, rendered_bindings)):
        if path.read_text(encoding="utf-8-sig") != rendered:
            path.write_text(rendered, encoding="utf-8", newline="\n")
    counts = Counter(
        (node["source_kind"], node["prototype_only"], node["mode"])
        for nodes in assigned.values() for node in nodes.values()
    )
    print(f"Cities bound: {len(assigned)} / {len(cities) - len(EXCLUDED_CITIES)}")
    print(dict(sorted(counts.items())))
    print(" ".join(sorted(assigned)))


if __name__ == "__main__":
    main()

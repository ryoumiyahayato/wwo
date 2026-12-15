"""Build the separate 1900 gazetteer and validate its committed copy offline."""
import argparse
import csv
import gzip
import json
from collections import Counter
from decimal import Decimal
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
POP = ROOT / "data/historical_population_1900"
OUT = POP / "gazetteer"
MAP = ROOT / "data/world_map/historical/city_landscape_1900"
CONTINENTS = ("AF", "AS", "EU", "NA", "SA", "OC", "AN")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read(path):
    return json.loads(path.read_text(encoding="utf8"))


def index(rows, field="city_key"):
    result = {}
    for row in rows:
        key = row[field]
        require(key and key not in result, f"duplicate or empty {field}: {key}")
        result[key] = row
    return result


def inputs():
    with gzip.open(POP / "cities_1900.jsonl.gz", "rt", encoding="utf8") as f:
        raw = index(map(json.loads, f))
    with (OUT / "review.csv").open(encoding="utf8", newline="") as f:
        decisions = index(csv.DictReader(f))
    with (MAP / "candidates.jsonl").open(encoding="utf8") as f:
        candidates = index(map(json.loads, f), "city_id")
    missing = {k for k, r in raw.items() if r["latitude"] is None}
    require(missing == {k for k, r in raw.items() if r["longitude"] is None},
            "partially specified point")
    require(len(raw) == 1698 and len(missing) == 1074 and missing == decisions.keys(),
            "expected 624 unchanged cities and a decision for each of 1074 missing points")
    return raw, decisions, candidates


def original_continent(row, region):
    # The scheduling regions mix continents and classify much of imperial Russia as Europe.
    name = row["name"]
    if name in {"Омск", "Томск", "Екатеринбург", "Тифлис"}:
        return "AS"
    if region == "West Asia and North Africa":
        african = {"Omdurman", "Oran", "Tanta", "Tunis", "Cairo", "Constantine",
                   "Alexandria", "Algiers", "Fez", "Marrakech", "Meknes"}
        return "AF" if name in african else "AS"
    if region == "Latin America and Caribbean":
        return "NA" if name in {"Port-au-Prince", "Port-of-Spain", "Puebla", "San Luis Potosi",
                                "San Salvador", "Guadalajara", "Guatemala City", "Havana",
                                "Leon", "Monterrey", "Mexico City"} else "SA"
    return {"Europe": "EU", "North America": "NA", "Oceania": "OC", "Sub-Saharan Africa": "AF",
            "Central Asia": "AS", "East Asia": "AS", "South Asia": "AS", "Southeast Asia": "AS"}[region]


def build_land(zip_path, target):
    """Natural Earth 1:10m land. Each row starts at 180 W, north first."""
    import shapefile
    from PIL import Image, ImageDraw

    image = Image.new("1", (18000, 9000))
    draw = ImageDraw.Draw(image)
    with shapefile.Reader(str(zip_path)) as reader:
        for feature in reader.iterShapes():
            for start, end in zip(feature.parts, list(feature.parts[1:]) + [len(feature.points)]):
                ring = feature.points[start:end]
                draw.polygon([((180+x)*50, (90-y)*50) for x, y in ring], fill=1)
    target.write_bytes(gzip.compress(image.tobytes(), mtime=0))


def water_check(mask, row):
    lon, lat = row["longitude"], row["latitude"]
    key = row["city_key"]
    require(all(type(v) in (int, float) for v in (lon, lat)) and
            -180 <= lon <= 180 and -90 <= lat <= 90, f"{key}: invalid point")
    x = min(17999, int((lon + 180) * 50))
    y = min(8999, int((90 - lat) * 50))
    cells = []
    for j in range(max(0, y - 1), min(9000, y + 2)):
        for i in range(x - 1, x + 2):
            bit = j * 18000 + i % 18000
            cells.append(bool(mask[bit // 8] & (128 >> (bit % 8))))
    require(any(cells), f"{key}: no land in 3x3 neighborhood")
    if not all(cells):
        row["coastal_review"] = "shoreline_grid_no_shift"


def supplement(row, d, candidate):
    key = row["city_key"]
    for field in ("longitude", "latitude"):
        value = Decimal(d[field])
        require(value.is_finite() and value.as_tuple().exponent <= -3,
                f"{key}: inadequate precision")
        row[field] = float(value)
    require(d["admin_1900"] and d["locator_label"] and d["locator_source"], key)
    if d["locator_source"].startswith("geonames:"):
        require(d["locator_source"].split(":")[1].isdigit(), key)
    row.update(admin_1900=d["admin_1900"], coordinate_record=d["locator_source"],
               locator_label=d["locator_label"])
    if d["locator_source"] == "decisions.csv":
        require(candidate["point"] == [row["longitude"], row["latitude"]], key)
    if d["note"]:
        row["location_note"] = d["note"]
    if d["us_1900_table3"]:
        require(row["population_value"] is None and key.startswith("us_city_"), key)
        record = "us_bulletin_11_table_3:" + key
        row.update(population_value=int(d["us_1900_table3"]), source_date="1900-06-01",
                   source_id="us_bulletin_11_table_3", representative_record=record,
                   source_parent_id=candidate["comparison_observations"][0]["parent_id"],
                   evidence=row["evidence"] + [record], definition="Incorporated city, Table 3",
                   status="dated_reference_nonadditive")
    require(row["population_value"] and row["population_value"] > 0 and
            row["source_date"] and row["representative_record"], key)


def clean(raw, decisions, candidates):
    mask = gzip.decompress((OUT / "ne10m_land.bits.gz").read_bytes())
    require(len(mask) == 18000 * 9000 // 8, "bad land grid")
    cities, aliases, quarantine = [], [], []
    for key, source in raw.items():
        row = source.copy()
        candidate = candidates[key]
        if key not in decisions:
            row["continent"] = original_continent(row, candidate["region"])
        else:
            d = decisions[key]
            require(d["name"] == row["name"] and d["continent"] in CONTINENTS, key)
            row["continent"] = d["continent"]
            target = d["canonical_key"]
            require(sum(bool(d[f]) for f in ("canonical_key", "reason", "longitude")) == 1 and
                    bool(d["longitude"]) == bool(d["latitude"]), f"{key}: conflicting decision")
            if target:
                if target not in decisions:
                    require(key in candidates[target]["related_ids"] and
                            source["population_value"] == raw[target]["population_value"], key)
                aliases.append(dict(city_key=key, name=row["name"], continent=row["continent"],
                                    canonical_key=target, canonical_name=raw[target]["name"],
                                    evidence=row["evidence"], relation="same_census_unit"
                                    if target not in decisions else "same_town_later_return"))
                continue
            if d["reason"]:
                row["reason"] = d["reason"]
                quarantine.append(row)
                continue
            supplement(row, d, candidate)
        water_check(mask, row)
        cities.append(row)
    return cities, aliases, quarantine


def landmark_links(cities, aliases):
    protected = read(MAP / "protected-places.json")["cities"]
    models = {}
    for path in sorted((ROOT / "data/local").glob("*1900.json")):
        for model in read(path)["metadata"].get("landmark_visuals", []):
            require(model["id"] not in models, model["id"])
            models[model["id"]] = path.name
    links = []
    for key, group in protected.items():
        for model in group.get("models", []):
            require(models.pop(model["id"]) == model["shard"], model["id"])
            links.append((key, model["id"], "model"))
        for area in group.get("areas", []):
            kind = "osm" if area["id"].startswith("osm:") else "landmark_area"
            links.append((key, area["id"], kind))
    # Giza has a standalone model shard and no protected-places model entry.
    require(models == {"landmark:giza_pyramids_1900": "giza_pyramids_1900.json"}, models)
    links.append(("egy_madina_giza_giza", "landmark:giza_pyramids_1900", "model"))
    result = []
    for key, item, kind in links:
        target = aliases[key]["canonical_key"] if key in aliases else key
        require(target in cities or target.startswith("landscape:"), f"{item}: missing {target}")
        result.append(dict(id=item, kind=kind, source_key=key, resolved_key=target))
    index(result, "id")
    require(Counter(r["kind"] for r in result) == {"model": 17, "landmark_area": 32, "osm": 39},
            "unexpected model or protected area inventory")
    return result


def validate(raw, decisions, outputs):
    cities, aliases, quarantine, links = outputs
    live, redirects, held = map(index, (cities, aliases, quarantine))
    require(len(cities) + len(aliases) + len(quarantine) == len(raw) and
            live.keys() | redirects.keys() | held.keys() == raw.keys(), "partition mismatch")
    for key in raw.keys() - decisions.keys():
        require(all(live[key][k] == v for k, v in raw[key].items()), f"legacy change: {key}")
    for key, alias in redirects.items():
        require(alias["canonical_key"] in live, f"orphan alias: {key}")
    require(all(r["reason"] and r["longitude"] is None and r["latitude"] is None
                for r in quarantine), "invalid quarantine")
    require(len({(r["longitude"], r["latitude"]) for r in cities}) == len(cities),
            "duplicate locator")
    require(links == landmark_links(live, redirects), "landmark mapping changed")


def encoded(rows, lines=False):
    if lines:
        return "".join(json.dumps(r, ensure_ascii=False, allow_nan=False, separators=(",", ":"))
                       + "\n" for r in rows)
    return json.dumps(rows, ensure_ascii=False, allow_nan=False, indent=2) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="rebuild before checking")
    parser.add_argument("--land-zip", type=Path, help="regenerate grid from local ne_10m_land.zip")
    args = parser.parse_args()
    if args.land_zip:
        if not args.write:
            parser.error("--land-zip requires --write")
        build_land(args.land_zip, OUT / "ne10m_land.bits.gz")
    raw, decisions, candidates = inputs()
    cities, aliases, quarantine = clean(raw, decisions, candidates)
    links = landmark_links(index(cities), index(aliases))
    expected = (cities, aliases, quarantine, links)
    validate(raw, decisions, expected)
    files = ("cities.jsonl", "aliases.json", "unverified_quarantine.json", "landmark_links.json")
    loaded = []
    for name, rows in zip(files, expected):
        path = OUT / name
        lines = name.endswith(".jsonl")
        if args.write:
            path.write_text(encoded(rows, lines), encoding="utf8", newline="\n")
        actual = ([json.loads(line) for line in path.read_text(encoding="utf8").splitlines()]
                  if lines else read(path))
        require(actual == rows, f"{name}: saved data differ from reviewed input")
        loaded.append(actual)
    validate(raw, decisions, loaded)
    print("continent original added usable aliases quarantine")
    for code in (*CONTINENTS, "ALL"):
        def count(group):
            return sum(code == "ALL" or r["continent"] == code for r in group)
        before = count(r for r in cities if r["city_key"] not in decisions)
        print(code, before, count(cities) - before, count(cities), count(aliases), count(quarantine))
    print("near shore", sum("coastal_review" in r for r in cities), "shifted 0")
    print("links", dict(Counter(r["kind"] for r in links)))


if __name__ == "__main__":
    main()

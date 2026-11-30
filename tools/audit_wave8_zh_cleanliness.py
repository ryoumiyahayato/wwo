#!/usr/bin/env python3
"""Audit player-facing world names. Counts are field occurrences, not distinct IDs."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re

CATEGORIES = ("政区与城市", "港口与干线", "历史人物与职衔", "企业与非政府组织", "商品与配方", "科技树", "事件与枚举标签")
HAN = re.compile(r"[\u3400-\u9fff]")
ID = re.compile(r"[A-Za-z][A-Za-z0-9]*_[A-Za-z0-9_]+|[a-z][a-z0-9_]*:[A-Za-z0-9_]")
NAME_FIELDS = {"display_name", "label", "title", "organization_name", "site_name", "government_name"}
ZH_NAMES = {"name_zh", "display_name_zh", "formal_name_zh", "short_name_zh", "level_name_zh",
            "unit_type_name_zh", "authority_type_name_zh", "display_given_name_zh", "display_family_name_zh"}
# Source citations, native spellings, geometry and foreign-language UI alternatives have independent uses.
SKIP = {"source", "sources", "source_groups", "license", "metadata_source", "properties_schema",
        "coordinates", "geometry", "polygons", "rings", "arcs", "points", "source_citation", "source_reference"}
# Required fields come from the collection, so removing a key cannot make the row disappear.
REQUIRED = {
    ("countries", "countries"): ("display_name_zh", "formal_name_zh"),
    ("cities", "cities"): ("name",), ("ports", "ports"): ("name",),
    ("rail_segments", "segments"): ("name",), ("road_segments", "segments"): ("name",),
    ("shipping_routes", "routes"): ("name",),
    ("regions", "administrative_units"): ("display_name_zh",), ("regions", "regions"): ("display_name_zh",),
    ("political_units_1900", "units"): ("name_zh", "short_name_zh"),
    ("major_state_profiles_1900", "profiles"): ("brief_zh", "opening_brief_zh"),
    ("government_offices_1900", "governments"): ("organization_name",),
    ("government_offices_1900", "members"): ("name", "title"),
    ("industrial_enterprises_1900", "sites"): ("name", "site_name"),
    ("civic_organizations_1900", "organizations"): ("name_zh",),
    ("commodity_market_1900", "commodities"): ("name_zh", "unit_name_zh"),
    ("commodity_market_1900", "recipes"): ("name_zh",),
    ("tech_tree_1900", "technologies"): ("name",),
    ("events_1900", "events"): ("title", "background", "region"),
    ("events_1900", "options"): ("label",),
    ("ideologies_1900", "polity_defaults"): ("name_zh",),
    ("ideologies_1900", "district_overrides"): ("name_zh",),
    ("world_admin1", "regions"): ("name_zh",),
    ("global_admin2_1900", "regions"): ("name",),
}
GROUPS = (
    (1, ("ports", "rail_segments", "road_segments", "shipping", "transport")),
    (2, ("government_offices", "name_pool", "characters", "relationships")),
    (3, ("enterprises", "organizations", "institutions")),
    (4, ("commodity", "recipes")), (5, ("tech_tree",)),
    (6, ("events", "navies", "map_modes", "world_activity", "ideologies", "diplomacy")),
)
def category(stem):
    return next((group for group, tokens in GROUPS if any(t in stem for t in tokens)), 0)

def classify(value):
    if not isinstance(value, str) or not value.strip():
        return "missing"
    if ID.search(value) or "_" in value:
        return "raw_id"
    if not HAN.search(value):
        return "untranslated"
    return "ok"

def audit(root):
    counts = [Counter() for _ in CATEGORIES]
    issues = []
    scanned = Counter()
    def add(group, path, pointer, value, reason=None):
        kind = reason or classify(value)
        counts[group][kind] += 1
        if kind != "ok":
            issues.append({"category": CATEGORIES[group], "file": str(path), "field": pointer, "issue": kind, "value": value})
    def walk(row, path, trail, collection, group):
        stem = path.stem
        if isinstance(row, list):
            for i, child in enumerate(row):
                if isinstance(child, (dict, list)):
                    walk(child, path, (*trail, str(i)), collection, group)
                elif stem == "historical_admin1_1900" and collection == "units":
                    add(group, path, "/".join((*trail, str(i))), child)
            return
        if not isinstance(row, dict):
            return
        fields = set(REQUIRED.get((stem, collection), ()))
        if "city_detail" in path.parts and collection == "cities":
            fields.add("name_zh" if "name_zh" in row else "name")
        if stem.endswith("_identity") and collection == "units":
            fields.add("name_zh")
        fields.update(row.keys() & ZH_NAMES)
        fields.update(k for k in row.keys() & NAME_FIELDS if isinstance(row[k], str))
        if "name" in row and not (row.keys() & {"display_name_zh", "name_zh"}) and (
                "id" in row or collection in {"location", "capital", "cities"}):
            fields.add("name")
        if collection in {"capital", "location"} and "name_zh" in row:
            fields.discard("name")
        for field in sorted(fields):
            add(group, path, "/".join((*trail, field)), row.get(field))
        for key, value in row.items():
            if key in SKIP or key in fields or not isinstance(value, (dict, list)):
                continue
            if key == "technologies" and stem == "tech_tree_1900":
                for tech, item in value.items():
                    walk(item, path, (*trail, key, tech), key, group)
            elif key == "ideology_definitions" and isinstance(value, dict):
                for ideology, label in value.items():
                    add(6, path, "/".join((*trail, key, ideology)), label)
            else:
                walk(value, path, (*trail, key), key, group)

    world = root / "data/world_map"
    paths = sorted(world.rglob("*.json"))
    if not paths:
        raise ValueError("missing data/world_map")
    files = [*paths, root / "data/alpha/commodity_market_1900.json", root / "data/character/prologue/place-names-zh.json"]
    roster = world / "historical/city_landscape_1900/candidates.jsonl"
    selected_cities = {city["city_id"] for line in roster.read_text(encoding="utf-8").splitlines()
                       if (city := json.loads(line))["decision"] in ("D","P")}
    for file in files:
        path = file.relative_to(root)
        data = json.loads(file.read_text(encoding="utf-8-sig"))
        scanned["json"] += 1
        if path.name.endswith(".schema.json"):
            continue
        if path.name == "place-names-zh.json":
            for key in sorted(set(data) | selected_cities):
                add(0, path, key, data.get(key))
        else:
            walk(data, path, (), "", category(path.stem))
    for filename, collection in REQUIRED:
        if not any(p.stem == filename for p in files):
            raise ValueError(f"missing input {filename}.json")
    rust = root / "rust/strategic-host/src"
    # Inspect Rust display-producing patterns separately from persistence, tracing keys and serde names.
    for file in sorted(rust.rglob("*.rs")):
        path = file.relative_to(root)
        src = file.read_text(encoding="utf-8")
        scanned["rust"] += 1
        for match in re.finditer(r'(?:Self|\w+)::\w+\s*=>\s*"([^"\n]+)"', src):
            before = src[:match.start()]
            fun = list(re.finditer(r'\bfn\s+(\w+)\s*\(', before))
            if fun and fun[-1][1] in {"label", "display_name", "treaty_name", "label_zh"}:
                add(6, path, str(src.count("\n", 0, match.start()) + 1), match[1])
        if any(s in path.as_posix() for s in ("_ui", "/ui.rs", "/native_start", "/formal_travel_live.rs")):
            for match in re.finditer(r'\.map_or\(\s*(good|row\.id|organization|unit|to|from|into|id|v\.good)(?:\.as_str\(\))?\s*,\s*\|[^|]*\|\s*(?:&?[\w.]+|skin\.country_name\(p\))\s*\)|\.unwrap_or\(\(good,\s*"",\s*""\)\)', src):
                token = match.group(1) or "good"
                group = 4 if token in {"good", "v.good", "row.id"} else 3 if token in {"organization", "to", "from", "into"} else 0
                add(group, path, str(src.count("\n", 0, match.start()) + 1), match[0], "raw_id")
        if any(part in path.as_posix() for part in ("_ui", "/ui.rs", "/native_start", "/host/", "/formal_events")):
            for match in re.finditer(r'format!\s*\(\s*"([^"\n]*\{(commodity_id|organization_id|person_id|district_id|polity_id|city_id|gov_id|quote_ref|route_id|fleet_id|market_id)\}[^"\n]*)"', src):
                # Machine-key construction and technical errors are not display strings.
                if not (HAN.search(match[1]) or " · " in match[1] or "{label}" in match[1]):
                    continue
                name = match[2]
                group = 4 if name in ("commodity_id","quote_ref","market_id") else 2 if name=="person_id" else 3 if name in ("gov_id","organization_id") else 1 if name=="route_id" else 0
                add(group, path, str(src.count("\n", 0, match.start())+1), match[1], "raw_id")
    if not scanned["rust"] or any(not c for c in counts):
        raise ValueError("missing Rust or entity coverage")
    summary = {}
    for name, c in zip(CATEGORIES, counts):
        summary[name] = {k: c[k] for k in ("ok", "missing", "raw_id", "untranslated")}
        summary[name]["total"] = c.total()
    return {"scanned": dict(scanned), "summary": summary, "issues": issues}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--json", type=Path, help="write every finding with a file and field path")
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    report = audit(args.root)
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({k: report[k] for k in ("scanned", "summary")}, ensure_ascii=False, indent=2))
    files = Counter(i["file"] for i in report["issues"])
    print("Largest remaining inventories:", files.most_common(12))
    for issue in [i for i in report["issues"] if i["issue"] != "untranslated"][:75] + report["issues"][:4]:
        print(f'{issue["file"]} {issue["field"]} {issue["issue"]}: {issue["value"]}')
    return int(args.strict and bool(report["issues"]))

if __name__ == "__main__":
    raise SystemExit(main())

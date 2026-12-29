#!/usr/bin/env python3
"""Read-only Wave 1-A data acceptance audit. Does not claim actual Rust bootstrap.

Run before changing either opening data file. --require-targets also fails when
the numeric expansion targets are unmet. Prototype country IDs and profile
aliases are inventoried separately; they must never authorize runtime polities.
"""
from __future__ import annotations

import argparse
import json
import re
from collections import Counter
from decimal import Decimal
from pathlib import Path
import sys
sys.path.insert(0, str(Path(__file__).resolve().parent))
from wave1_a_contracts import (schema_errors, binding_errors, population_contract,
    CONTINENTS, SECTORS, META, ECONOMY)

ROOT = Path(__file__).resolve().parents[1]
HISTORICAL = "data/world_map/historical/"
OFFICES = "rust/strategic-host/src/formal_organization_registration/historical_offices.rs"
TERRITORY = "rust/strategic-host/src/formal_organization_registration/territory.rs"
GOVERNMENT = "rust/strategic-host/src/formal_organization_registration/government.rs"
# These six sites arrived independently on main in PR #363. They remain subject
# to ID, schema and population checks; the Wave 1-A charts cover their original 66.
UPSTREAM_SITES = frozenset({"zollverein_colliery", "bradford_oil_producers",
    "daye_iron_mine", "dalrymple_farm", "finch_pruyn_forest", "magnolia_plantation"})
# The historical roster is a prepaid opening balance, not a shopping list.
# P72 added these per-batch freight expenses, not prepaid lots. The host
# charges uncovered inputs against actual stock on a funded shift.
SPOT_INPUTS_MILLI = {"freight_network": {"steel": 24, "jute": 60}}
# adf064002 funded opening freight coal at the then-current 2 t/batch.
# 6016ae517 changed future consumption to 0.489 t/batch without changing
# those already seeded lots. Keep the inventory and recipe checks separate.
FREIGHT_OPENING_COAL_MILLI = 2000
FREIGHT_OPERATING_COAL_MILLI = 489
WORKFORCE = "rust/strategic-host/src/formal_population/workforce.rs"


def read_json(root, path):
    def unique_object(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise ValueError("Duplicate JSON key: " + key)
            result[key] = value
        return result
    return json.loads((root / path).read_text(encoding="utf-8"), object_pairs_hook=unique_object)


def registries(root=ROOT):
    units = read_json(root, HISTORICAL + "political_units_1900.json")
    profiles = read_json(root, HISTORICAL + "major_state_profiles_1900.json")
    countries = read_json(root, "data/world_map/countries.json")
    admin = read_json(root, HISTORICAL + "admin_id_registry.json")
    territory = (root / TERRITORY).read_text(encoding="utf-8")
    government = (root / GOVERNMENT).read_text(encoding="utf-8")
    workforce = (root / WORKFORCE).read_text(encoding="utf-8")
    offices = (root / OFFICES).read_text(encoding="utf-8")
    player = (root / "rust/character-core/src/player.rs").read_text(encoding="utf-8")
    language_enum = re.search(r"pub enum Language\s*\{([^}]+)\}", player)
    languages = set(re.findall(r"^\s*(\w+),", language_enum[1], re.M)) if language_enum else set()
    if not languages:
        raise ValueError("Cannot resolve the opening literacy languages")
    # Fail closed if the loader contracts change; never derive legality from
    # the very records being validated, arbitrary strings, or prototype aliases.
    contracts = [
        ('if !matches!(polity.relationship.as_str(), "independent_state" | "belligerent_state")', territory),
        ('let id = office.organization.clone();', territory),
        ('organization: format!("organization:gov_{}", unit.id)', government),
        ('gov.organization != format!("organization:gov_{}", gov.polity)', offices),
    ]
    for expected, source in contracts:
        if expected not in source:
            raise ValueError("Runtime registration contract changed: " + expected)
    include = re.search(r'include_bytes!\("([^"\n]*commodity_market_1900\.json)"\)', workforce)
    if not include:
        raise ValueError("Cannot resolve the runtime production catalogue")
    catalogue_path = ((root / WORKFORCE).parent / include[1]).resolve()
    catalogue = read_json(root, catalogue_path.relative_to(root.resolve()))
    polities = {row["id"]: row for row in units["units"]}
    if len(polities) != len(units["units"]):
        raise ValueError("Duplicate political unit ID")
    governments = {"organization:gov_" + row["id"] for row in polities.values()
                   if row["relationship"] in {"independent_state", "belligerent_state"}}
    # These three legacy people are embedded in Rust, not in the JSON roster.
    embedded = offices.split("pub(super) const OPENING_OFFICES", 1)[1].split("];", 1)[0]
    legacy = []
    for block in re.findall(r"OpeningOffice\s*\{(.*?)\n\s*\}", embedded, re.S):
        row = dict(re.findall(r'(person|polity|organization|district|title):\s*"([^"]+)"', block))
        if set(row) != {"person", "polity", "organization", "district", "title"}:
            raise ValueError("Cannot parse an embedded office")
        legacy.append(row)
    if not legacy:
        raise ValueError("Cannot extract embedded opening offices")
    recipes = {row["recipe_id"]: row for row in catalogue["recipes"]}
    goods = {row["commodity_id"] for row in catalogue["commodities"]}
    if len(recipes) != len(catalogue["recipes"]) or len(goods) != len(catalogue["commodities"]):
        raise ValueError("Duplicate production catalogue ID")
    return dict(polities=polities, governments=governments, districts=admin,
                legacy=legacy, recipes=recipes, goods=goods, languages=languages,
                profiles=profiles, countries=countries, snapshot_date=units["snapshot_date"],
                catalogue_path=str(catalogue_path.relative_to(root.resolve())))


def validate_ids(roster, enterprises, registry):
    errors, counts = schema_errors(roster, enterprises), Counter()
    if errors:
        return errors, dict(counts)

    def check(kind, value, allowed, location):
        counts[kind] += 1
        if value not in allowed:
            errors.append(f"{location}: unknown {kind} {value!r}")

    if roster["date"] != "1900-01-01" or enterprises["date"] != "1900-01-01":
        errors.append("Opening date must be 1900-01-01")
    people = {row["person"] for row in registry["legacy"]}
    titles = {(row["organization"], row["title"]) for row in registry["legacy"]}
    government_polities = set()
    for i, row in enumerate(roster["governments"]):
        where = f"governments[{i}]"
        if row["polity"] in government_polities:
            errors.append(where + ": duplicate government polity")
        government_polities.add(row["polity"])
        check("polity", row["polity"], registry["polities"], where)
        polity = registry["polities"].get(row["polity"])
        if polity and not polity["valid_from"] <= "1900-01-01" <= polity["valid_to"]:
            errors.append(where + ": inactive polity on opening date")
        check("organization", row["organization"], registry["governments"], where)
        check("district", row["district"], registry["districts"], where)
        if row["organization"] != "organization:gov_" + row["polity"]:
            errors.append(where + ": organization belongs to a different polity")
        if not row["members"]:
            errors.append(where + ": empty government")
        if not row["source"].startswith("https://"):
            errors.append(where + ": missing HTTPS source")
        for member in row["members"]:
            person = member["person"]
            if member.get("literacy") is not None:
                check("language", member["literacy"]["language"], registry["languages"], person)
            if not re.fullmatch(r"person:[a-z0-9_]+", person) or person in people:
                errors.append(where + ": invalid or duplicate person " + person)
            people.add(person)
            title = (row["organization"], member["title"])
            if title in titles:
                errors.append(where + ": duplicate government title " + member["title"])
            titles.add(title)
    sites = set()
    for i, row in enumerate(enterprises["sites"]):
        where = f"sites[{i}]"
        check("polity", row["polity"], registry["polities"], where)
        polity = registry["polities"].get(row["polity"])
        if polity and not polity["valid_from"] <= "1900-01-01" <= polity["valid_to"]:
            errors.append(where + ": inactive polity on opening date")
        check("district", row["district"], registry["districts"], where)
        check("recipe", row["recipe"], registry["recipes"], where)
        if row["key"] in sites:
            errors.append(where + ": duplicate enterprise key")
        sites.add(row["key"])
        recipe = registry["recipes"].get(row["recipe"])
        inputs = {x["commodity_id"] for x in recipe["inputs"]} if recipe else set()
        if recipe and not recipe["outputs"]:
            errors.append(where + ": industrial loader rejects empty output recipe")
        if recipe and not 1 <= recipe["workers_per_batch"] <= 1_000_000:
            errors.append(where + ": invalid recipe workforce")
        if recipe and inputs & {x["commodity_id"] for x in recipe["outputs"]}:
            errors.append(where + ": overlapping recipe inputs and outputs")
        per_batch = {x["commodity_id"]: Decimal(str(x["units"])) * 1000
                     for x in recipe["inputs"]} if recipe else {}
        spot = SPOT_INPUTS_MILLI.get(row["recipe"], {})
        if any(per_batch.get(good) != amount or good not in registry["goods"]
               for good, amount in spot.items()):
            errors.append(where + ": missing or incorrect operating purchase")
        # Keep exact prepaid opening quantities, independent of later
        # operating recalibration. Unfunded additions are still rejected.
        batches = 14 * row["daily_capacity"]
        prepaid = {good: amount * batches for good, amount in per_batch.items() if good not in spot}
        if row["recipe"] == "freight_network":
            if per_batch.get("coal") != FREIGHT_OPERATING_COAL_MILLI:
                errors.append(where + ": missing or incorrect operating coal coefficient")
            if "coal" in per_batch:
                prepaid["coal"] = FREIGHT_OPENING_COAL_MILLI * batches
        if row["opening_stock_milli"] != prepaid:
            errors.append(where + ": missing, incorrect or surplus opening input stock")
        for good, amount in row["opening_stock_milli"].items():
            check("commodity", good, registry["goods"], where)
            if recipe and good not in inputs:
                errors.append(where + ": stock is not an input of recipe: " + good)
            if type(amount) is not int or not 0 <= amount <= 1_000_000_000:
                errors.append(where + ": invalid milli stock amount")
        if not row["source"].startswith("https://"):
            errors.append(where + ": missing HTTPS source")
    return errors, dict(counts)


def validate_metadata(roster, enterprises, registry, metadata):
    if not metadata:
        return ["Missing acceptance metadata"]
    errors = []
    expected_people = {m["person"] for g in roster["governments"] for m in g["members"]} | {m["person"] for m in registry["legacy"]}
    if set(metadata["people_sources"]) != expected_people:
        errors.append("Person-level source coverage mismatch")
    if any(not u.startswith("https://") for u in metadata["people_sources"].values()):
        errors.append("Missing person-level HTTPS source")
    if set(metadata["polities"]) != {g["polity"] for g in roster["governments"]}:
        errors.append("Polity chart metadata coverage mismatch")
    if set(metadata["sites"]) != {s["key"] for s in enterprises["sites"]} - UPSTREAM_SITES:
        errors.append("Enterprise chart metadata coverage mismatch")
    recipes_by_sector = {
        "矿冶": {"blast_furnace", "steelworks", "copper_smelter", "oil_refinery", "coke_works"},
        "铁路": {"freight_network", "railway_works"}, "航运": {"freight_network"},
        "军工": {"arms_factory", "ammunition_factory"}, "纺织": {"cotton_mill", "wool_mill"},
        "农产加工": {"flour_mill", "meat_processing", "preserving", "oil_press"},
        "化工与机械": {"chemical_works", "soap_works", "glassworks", "machine_works"},
    }
    for site in enterprises["sites"]:
        m = metadata["sites"].get(site["key"])
        if not m: continue
        if m["continent"] not in CONTINENTS or m["sector"] not in SECTORS:
            errors.append(site["key"] + ": unknown chart classification")
        if site["recipe"] not in recipes_by_sector.get(m["sector"], set()):
            errors.append(site["key"] + ": misleading industry classification")
        if not -180 <= m["lon"] <= 180 or not -90 <= m["lat"] <= 90:
            errors.append(site["key"] + ": invalid coordinates")
        if m["operating_by_year"] > 1899 or m["source"] != site["source"]:
            errors.append(site["key"] + ": invalid historical cutoff or source mismatch")
    if {m["continent"] for m in metadata["sites"].values()} != set(CONTINENTS):
        errors.append("Enterprises do not cover all six continents")
    if {m["sector"] for m in metadata["sites"].values()} != set(SECTORS):
        errors.append("Enterprises do not cover all seven real-industry categories")
    return errors


def audit(root=ROOT):
    registry = registries(root)
    roster = read_json(root, HISTORICAL + "government_offices_1900.json")
    enterprises = read_json(root, HISTORICAL + "industrial_enterprises_1900.json")
    errors, checked = validate_ids(roster, enterprises, registry)
    schema = schema_errors(roster, enterprises)
    provenance = {
        "baseline_main_commit": "f9768c2d0d76ea7b382ad5e66c103079d6131475",
        "audit_input": "working-tree file bytes (not a claim of a committed tree)",
        "input_files": [HISTORICAL + "government_offices_1900.json",
                        HISTORICAL + "industrial_enterprises_1900.json", ECONOMY, META],
    }
    if schema:
        return {"status": "FAIL_DATA_AUDIT", "provenance": provenance,
                "id_validation": {"passed": False, "checked_references": checked,
                    "illegal_id_count": 0,
                    "missing_field_count": sum("missing field" in e for e in schema),
                    "schema_errors": schema, "errors": errors},
                "registry_counts": {}, "coverage": {}, "numeric_targets_met": False,
                "not_verified": ["ID lookup and binding checks skipped because schema is invalid"]}
    bindings = [] if schema else binding_errors(root, roster, enterprises)
    metadata = read_json(root, META) if (root / META).exists() else None
    metadata_errors = validate_metadata(roster, enterprises, registry, metadata) if metadata else ["Missing acceptance metadata"]
    errors.extend(bindings + metadata_errors)
    figures = Counter()
    for row in roster["governments"]:
        figures[row["polity"]] += len(row["members"])
    for row in registry["legacy"]:
        figures[row["polity"]] += 1
    sovereign = {key for key, row in registry["polities"].items() if row["status"] == "sovereign"}
    belligerents = {key for key, row in registry["polities"].items() if row["relationship"] == "belligerent_state"}
    missing = sorted(sovereign - figures.keys())
    total = sum(figures.values())
    return {
        "status": "PASS_DATA_AUDIT_CARGO_NOT_RUN" if not errors else "FAIL_DATA_AUDIT", "provenance": provenance,
        "opening_date": roster["date"], "political_snapshot_date": registry["snapshot_date"],
        "id_validation": {"passed": not errors, "checked_references": checked, "illegal_id_count": sum("unknown " in e for e in errors), "missing_field_count": sum("missing field" in e for e in schema), "schema_errors": schema, "binding_errors": bindings, "metadata_errors": metadata_errors, "errors": errors},
        "authorities": {
            "polity": HISTORICAL + "political_units_1900.json",
            "organization": TERRITORY,
            "district": HISTORICAL + "admin_id_registry.json",
            "recipe_and_commodity": registry["catalogue_path"],
            "runtime_catalogue_loader": WORKFORCE,
        },
        "registry_counts": {"polity": len(registry["polities"]),
            "government_organization": len(registry["governments"]),
            "district": len(registry["districts"]), "recipe": len(registry["recipes"]),
            "commodity": len(registry["goods"])},
        "reference_only": {
            "major_profiles": len(registry["profiles"]["profiles"]),
            "profile_polities_absent_from_runtime": sorted({x["entity_id"] for x in registry["profiles"]["profiles"]} - registry["polities"].keys()),
            "prototype_country_ids": sorted(x["id"] for x in registry["countries"]["countries"]),
            "countries_prototype_only": registry["countries"]["prototype_only"],
            "note": "Profiles and modern prototype countries do not authorize runtime polity IDs.",
        },
        "legal_ids": {"polity": sorted(registry["polities"]),
            "government_organization": sorted(registry["governments"]),
            "district": sorted(registry["districts"]),
            "recipe": sorted(registry["recipes"]), "commodity": sorted(registry["goods"])},
        "coverage": {"government_polities": len(figures), "json_figures": total - len(registry["legacy"]),
            "embedded_figures": len(registry["legacy"]), "total_figures": total,
            "sovereign_polities": len(sovereign), "covered_sovereign_polities": len(sovereign & figures.keys()),
            "non_sovereign_roster_polities": sorted(figures.keys() - sovereign),
            "missing_sovereign_polities": missing, "figures_by_polity": dict(sorted(figures.items())),
            "enterprises": len(enterprises["sites"]),
            "wave1_a_chart_enterprises": len(metadata["sites"]) if metadata else 0,
            "upstream_enterprises": sorted({s["key"] for s in enterprises["sites"]} & UPSTREAM_SITES),
            "enterprises_by_continent": dict(Counter(x["continent"] for x in metadata["sites"].values())) if metadata else {},
            "enterprises_by_sector": dict(Counter(x["sector"] for x in metadata["sites"].values())) if metadata else {}},
        "numeric_targets_met": (
            len(registry["polities"]) == 151 and len(sovereign) == 53 and not missing
            and len(figures) == 54 and (figures.keys() - sovereign) <= belligerents
            and 150 <= total <= 200 and len(enterprises["sites"]) == 66 + len(UPSTREAM_SITES)
        ),
        "accepted_scope": ["government-associated incumbents", "historical industrial sites in the opening JSON"],
        "not_verified": ["Runtime plant and bank counts require Rust bootstrap",
                         "Historical factory capacities are calibrated estimates"],
        "baseline": metadata["baseline"] if metadata else None,

    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--require-targets", action="store_true")
    args = parser.parse_args()
    report = audit(args.root.resolve())
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: report[key] for key in ["status", "provenance", "id_validation", "registry_counts", "coverage", "numeric_targets_met", "not_verified"]}, ensure_ascii=False, indent=2))
    return int(not report["id_validation"]["passed"] or (args.require_targets and not report["numeric_targets_met"]))


if __name__ == "__main__":
    raise SystemExit(main())

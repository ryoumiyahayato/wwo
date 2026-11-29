#!/usr/bin/env python3
"""Read-only Wave 1-A ID preflight. Does not approve historical accuracy or bootstrap.

Run before changing either opening data file. --require-targets also fails when
the numeric expansion targets are unmet. Prototype country IDs and profile
aliases are inventoried separately; they must never authorize runtime polities.
"""
from __future__ import annotations

import argparse
import json
import re
import subprocess
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HISTORICAL = "data/world_map/historical/"
OFFICES = "rust/strategic-host/src/formal_organization_registration/historical_offices.rs"
TERRITORY = "rust/strategic-host/src/formal_organization_registration/territory.rs"
WORKFORCE = "rust/strategic-host/src/formal_population/workforce.rs"


def read_json(root, path):
    return json.loads((root / path).read_text(encoding="utf-8"))


def registries(root=ROOT):
    units = read_json(root, HISTORICAL + "political_units_1900.json")
    profiles = read_json(root, HISTORICAL + "major_state_profiles_1900.json")
    countries = read_json(root, "data/world_map/countries.json")
    admin = read_json(root, HISTORICAL + "admin_id_registry.json")
    territory = (root / TERRITORY).read_text(encoding="utf-8")
    workforce = (root / WORKFORCE).read_text(encoding="utf-8")
    offices = (root / OFFICES).read_text(encoding="utf-8")
    # Fail closed if the loader contracts change; never derive legality from
    # the very records being validated, arbitrary strings, or prototype aliases.
    contracts = [
        ('matches!(row.relationship.as_str(), "independent_state" | "belligerent_state")', territory),
        ('format!("organization:gov_{}", polity.id)', territory),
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
                legacy=legacy, recipes=recipes, goods=goods,
                profiles=profiles, countries=countries, snapshot_date=units["snapshot_date"],
                catalogue_path=str(catalogue_path.relative_to(root.resolve())))


def validate_ids(roster, enterprises, registry):
    errors, counts = [], Counter()

    def check(kind, value, allowed, location):
        counts[kind] += 1
        if value not in allowed:
            errors.append(f"{location}: unknown {kind} {value!r}")

    if roster["date"] != "1900-01-01" or enterprises["date"] != "1900-01-01":
        errors.append("Opening date must be 1900-01-01")
    people = {row["person"] for row in registry["legacy"]}
    titles = {(row["organization"], row["title"]) for row in registry["legacy"]}
    for i, row in enumerate(roster["governments"]):
        where = f"governments[{i}]"
        check("polity", row["polity"], registry["polities"], where)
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
        check("district", row["district"], registry["districts"], where)
        check("recipe", row["recipe"], registry["recipes"], where)
        if row["key"] in sites:
            errors.append(where + ": duplicate enterprise key")
        sites.add(row["key"])
        recipe = registry["recipes"].get(row["recipe"])
        inputs = {x["commodity_id"] for x in recipe["inputs"]} if recipe else set()
        if recipe and (not recipe["inputs"] or not recipe["outputs"]):
            errors.append(where + ": industrial loader rejects empty input/output recipe")
        for good, amount in row["opening_stock_milli"].items():
            check("commodity", good, registry["goods"], where)
            if recipe and good not in inputs:
                errors.append(where + ": stock is not an input of recipe: " + good)
            if type(amount) is not int or not 0 <= amount <= 1_000_000_000:
                errors.append(where + ": invalid milli stock amount")
        if not row["source"].startswith("https://"):
            errors.append(where + ": missing HTTPS source")
    return errors, dict(counts)


def audit(root=ROOT):
    registry = registries(root)
    roster = read_json(root, HISTORICAL + "government_offices_1900.json")
    enterprises = read_json(root, HISTORICAL + "industrial_enterprises_1900.json")
    errors, checked = validate_ids(roster, enterprises, registry)
    figures = Counter()
    for row in roster["governments"]:
        figures[row["polity"]] += len(row["members"])
    for row in registry["legacy"]:
        figures[row["polity"]] += 1
    sovereign = {key for key, row in registry["polities"].items() if row["status"] == "sovereign"}
    missing = sorted(sovereign - figures.keys())
    total = sum(figures.values())
    try:
        base = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    except (FileNotFoundError, subprocess.CalledProcessError):
        base = None
    return {
        "status": "PREFLIGHT_ONLY_NOT_ACCEPTANCE", "source_commit": base,
        "opening_date": roster["date"], "political_snapshot_date": registry["snapshot_date"],
        "id_validation": {"passed": not errors, "checked_references": checked, "errors": errors},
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
            "enterprises": len(enterprises["sites"])},
        "numeric_targets_met": len(sovereign) == 53 and not missing and 150 <= total <= 200 and 50 <= len(enterprises["sites"]) <= 80,
        "unresolved": [
            "The roster loader only accepts government organizations and assigns Officeholder roles; opposition and industrialist memberships require a different runtime contract.",
            "The runtime catalogue has no banking recipe or financial-service commodity; using an unrelated manufacturing recipe would misrepresent a bank.",
            "Keep the existing South African Republic (belligerent_state) separate from the registry's 53 sovereign polities; retaining it means at least 54 covered polities.",
        ],
        "not_verified": ["historical source accuracy", "geographic jurisdiction and labor-pool bindings",
            "complete bootstrap", "cargo tests", "six-continent seven-industry acceptance", "acceptance PNGs"],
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
    print(json.dumps({key: report[key] for key in ["status", "source_commit", "id_validation", "registry_counts", "coverage", "numeric_targets_met", "unresolved"]}, ensure_ascii=False, indent=2))
    return int(not report["id_validation"]["passed"] or (args.require_targets and not report["numeric_targets_met"]))


if __name__ == "__main__":
    raise SystemExit(main())

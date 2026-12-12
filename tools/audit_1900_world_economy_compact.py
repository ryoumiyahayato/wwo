#!/usr/bin/env python3
from __future__ import annotations

import json
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ALPHA = ROOT / "data" / "alpha"
HISTORICAL = ROOT / "data" / "world_map" / "historical"
PROFILES = HISTORICAL / "major_state_profiles_1900.json"
POLITICAL_UNITS = HISTORICAL / "political_units_1900.json"
CROSSWALK = HISTORICAL / "major_economy_polity_crosswalk_1900.json"


def load(path: Path) -> dict:
    value = json.loads(path.read_text(encoding="utf-8"))
    assert isinstance(value, dict), path
    return value


def rows_to_dicts(document: dict, prefix: str) -> list[dict]:
    fields = document[f"{prefix}_field_order"]
    return [dict(zip(fields, row, strict=True)) for row in document[f"{prefix}_rows"]]


def audit_crosswalk(profiles: set[str], unit_ids: set[str], document: dict) -> set[str]:
    """Resolve the historical transport profiles without aliasing opening markets."""
    assert document["schema_id"] == "major_economy_polity_crosswalk_1900_v1"
    policy = document["policy"]
    assert policy["economy_count_is_not_world_polity_count"] is False
    assert policy["one_economy_may_cover_multiple_map_units"] is False
    assert document["records"] == []
    roots = document["census_roots"]
    assert roots.keys() == profiles - unit_ids
    covered_ids = profiles & unit_ids
    for root, targets in roots.items():
        assert targets and targets.keys() <= unit_ids and covered_ids.isdisjoint(targets), root
        covered_ids.update(targets)
    return covered_ids


def opening_population(table: dict, unit_ids: set[str]) -> Counter[str]:
    """Count each research unit once, using its explicit split or sole candidate."""
    accounts = load(ROOT / "data/historical_population_1900/world_accounts.json")
    allocations = table["population_allocations"]
    totals = Counter()
    seen = set()
    for row in accounts["research_units"]:
        key, value = row["unit_id"], row["population_value"]
        assert key not in seen and type(value) is int and value > 0, key
        seen.add(key)
        if key in allocations:
            split = allocations[key]
            assert split.keys() <= unit_ids, key
            assert all(type(n) is int and n > 0 for n in split.values()), key
            assert sum(split.values()) == value, key
            totals.update(split)
        else:
            candidates = row["candidate_polity_ids"]
            assert len(candidates) == 1 and candidates[0] in unit_ids, key
            totals[candidates[0]] += value
    assert allocations.keys() <= seen
    assert totals.keys() == unit_ids
    return totals


def main() -> None:
    world = load(ALPHA / "historical_world_economy_1900.json")
    countries_table = load(ALPHA / "historical_world_economy_1900" / "countries_compact.json")
    budgets = load(ALPHA / "historical_household_budgets_1900.json")
    transport = load(ALPHA / "historical_transport_network_1900.json")
    transport_table = load(ALPHA / "historical_transport_network_1900" / "transport_compact.json")
    profiles = load(PROFILES)
    political_units = load(POLITICAL_UNITS)
    crosswalk = load(CROSSWALK)

    assert world["schema_id"] == "historical_world_economy_1900_estimates_v1"
    assert countries_table["schema_id"] == "historical_world_economy_1900_compact_country_table_v1"
    assert budgets["schema_id"] == "historical_household_budgets_1900_v1"
    assert transport["schema_id"] == "historical_transport_network_1900_estimates_v1"
    assert transport_table["schema_id"] == "historical_transport_network_1900_compact_tables_v1"
    assert world["policy"]["all_estimates_require_bounds"] is True
    assert world["policy"]["silent_numeric_defaults_forbidden"] is True
    threshold = int(world["policy"]["minimum_formal_confidence_bp"])
    assert threshold == 4500

    fields = countries_table["field_order"]
    countries = [dict(zip(fields, row, strict=True)) for row in countries_table["rows"]]
    unit_ids = {row["id"] for row in political_units["units"]}
    assert political_units["unit_count"] == len(unit_ids) == len(political_units["units"]) == 151
    assert len(countries) == len(unit_ids) and {row["entity_id"] for row in countries} == unit_ids
    assert sorted(row["rank"] for row in countries) == list(range(1, len(countries) + 1))
    population = opening_population(countries_table, unit_ids)

    profile_ids = {row["entity_id"] for row in profiles["profiles"]}
    assert len(profile_ids) == len(profiles["profiles"]) == world["coverage_summary"]["formal_entity_count"]
    profile_polities = audit_crosswalk(profile_ids, unit_ids, crosswalk)
    # These anchors document the earlier economic priors. Opening populations
    # now come from the same research accounts for all polities.
    supplemental = load(HISTORICAL / "wave1_a_audit_metadata.json")["population_prerequisites"]
    assert len(supplemental) == 11 and profile_polities.isdisjoint(supplemental)
    assert set(supplemental) <= {u["id"] for u in political_units["units"] if u["status"] == "sovereign"}

    templates = {str(value["template_id"]): value for value in budgets["templates"]}
    assert templates
    for template in templates.values():
        assert sum(int(value) for value in template["shares_bp"].values()) == 10000
        assert 0 < int(template["confidence_bp"]) <= 10000

    for country in countries:
        assert country["population_value"] == population[country["entity_id"]], country["entity_id"]
        for prefix, confidence_field in (
            ("population", "population_confidence_bp"),
            ("gdp_pc", "gdp_confidence_bp"),
        ):
            assert float(country[f"{prefix}_lower"]) <= float(country[f"{prefix}_value"]) <= float(country[f"{prefix}_upper"])
            assert 0 < int(country[confidence_field]) <= 10000
        assert int(country["urban_lower_bp"]) <= int(country["urban_value_bp"]) <= int(country["urban_upper_bp"])
        assert int(country["rail_lower_km"]) <= int(country["rail_route_km"]) <= int(country["rail_upper_km"])
        assert str(country["household_budget_template_id"]) in templates
        confidence = int(country["overall_confidence_bp"])
        assert country["formal_simulation_allowed"] is (confidence >= threshold)
        if country["entity_id"] in supplemental:
            anchor = supplemental[country["entity_id"]]
            assert country["formal_simulation_allowed"] is False
            assert anchor["lower"] <= anchor["population_anchor"] <= anchor["upper"]
            assert anchor["source"].startswith("https://") and anchor["method"]
            assert anchor["nonpopulation_fields"]

    # The earlier 50-profile summary includes residual regions already covered
    # by the complete opening table. Keep its arithmetic separate.
    summary = world["coverage_summary"]
    residual_population = sum(int(value["population_estimate"]) for value in world["world_residual_aggregates"])
    assert residual_population == int(summary["residual_population"])
    assert int(summary["formal_entity_population"]) + residual_population == int(summary["estimated_world_population"])
    assert 1_550_000_000 <= int(summary["estimated_world_population"]) <= 1_750_000_000
    assert population.total() == 1_595_074_246

    domestic = rows_to_dicts(transport_table, "domestic")
    maritime = rows_to_dicts(transport_table, "maritime")
    rivers = rows_to_dicts(transport_table, "river")
    # Every opening polity has a market access row, including those without a
    # detailed macro profile. Domestic and port capacity are shared at runtime.
    gateways = {row["entity_id"]: row["gateway_ports"] for row in domestic}
    assert len(domestic) == len(gateways) and gateways.keys() == unit_ids
    for row, labels in zip(domestic, transport_table["domestic_gateway_names_zh"], strict=True):
        assert 0 <= row["rail_lower_km"] <= row["rail_route_km"] <= row["rail_upper_km"]
        assert 0 <= row["confidence_bp"] <= 10_000
        assert len(labels) == len(row["gateway_ports"]) == len(set(row["gateway_ports"]))
    assert len(transport_table["maritime_names_zh"]) == len(maritime)
    assert len(transport_table["river_names_zh"]) == len(rivers)
    assert maritime and rivers
    for route in maritime:
        for side in ("origin", "destination"):
            entity = route[f"{side}_entity_id"]
            assert entity in gateways and route[f"{side}_port"] in gateways[entity]
        assert route["mode"] == "steamship" and min(route["duration_days"], route["capacity_index"]) > 0
    for river, labels in zip(rivers, transport_table["river_hub_names_zh"], strict=True):
        assert river["entity_ids"] and set(river["entity_ids"]) <= unit_ids
        assert len(river["hubs"]) == len(labels) >= 2
        assert river["capacity_index"] > 0 and 0 <= river["seasonality_bp"] <= 10_000

    source_ids = {str(value["source_id"]) for value in world["source_manifest"]}
    assert {"maddison_2023", "cow_nmc_v7", "cepii_tradhist", "bls_1901_family_budget"} <= source_ids
    print({
        "major_profiles": len(profile_ids),
        "opening_economies": len(countries),
        "world_political_units": len(unit_ids),
        "domestic_transport_units": len(domestic),
        "estimated_world_population": population.total(),
        "sea_corridors": len(maritime),
        "river_corridors": len(rivers),
    })


if __name__ == "__main__":
    main()

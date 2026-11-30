#!/usr/bin/env python3
"""Read-only diagnostics for actual WWO headless CSV/summary/performance files.

Daily CSV dates are settlement endpoints: the simulated day belongs to date - 1.
Missing observations remain unavailable. No simulation data or demand is generated.
The local-market summary is a terminal snapshot, not a local nutrition time series.
"""
from __future__ import annotations

import argparse
import csv
import json
import math
import re
import statistics
from collections import Counter, defaultdict
from datetime import date, timedelta
from pathlib import Path

REGIONS = ("africa", "asia", "europe", "north_america", "south_america", "oceania")
POWERS = ("gbr", "fra", "deu", "rus", "qing", "jpn", "usa")
CLASSES = ("manual", "smallholder", "salaried", "proprietor", "unclassified")
PRICES = ("grain", "coal", "iron", "cloth")
# formal_macro/local.rs::energy, kcal/kg. Commodity unit masses come from the
# actual supplied catalogue; without it, calorie-weighted metrics stay unknown.
STAPLE_KCAL_KG = {
    "bread": 2570, "flour": 3640, "maize": 3640, "rice": 3560,
    "rye": 3380, "potatoes": 770, "vegetable_oil": 8840,
    "wheat": 3400, "pulses": 3400,
}
LOW_NUTRITION = 80.0  # Existing demographic mortality threshold, percent.
RECOVERY_NUTRITION = 95.0
FISCAL_CYCLE_DAYS = 28


def number(value):
    if value is None or isinstance(value, bool) or value == "":
        return None
    if isinstance(value, int):
        return value
    if isinstance(value, str):
        value = value.strip()
        if not value:
            return None
        if re.fullmatch(r"[+-]?\d+", value):
            return int(value)
    try:
        out = float(value)
    except (TypeError, ValueError):
        return None
    return out if math.isfinite(out) else None


def ratio(a, b, multiplier=100.0):
    return None if a is None or b is None or b == 0 else multiplier * a / b


def delta(a, b):
    return None if a is None or b is None else b - a


def change(opening, closing):
    return {"opening": opening, "closing": closing,
            "change": delta(opening, closing),
            "change_percent": ratio(delta(opening, closing), opening)}


def stats(values):
    observed = [v for v in values if v is not None]
    return {
        "observations": len(observed), "missing": len(values) - len(observed),
        "mean": statistics.fmean(observed) if observed else None,
        "min": min(observed) if observed else None,
        "max": max(observed) if observed else None,
        "last": values[-1] if values else None,
    }


def longest_run(values, predicate):
    if not any(value is not None for value in values):
        return None
    longest = run = 0
    for value in values:
        run = run + 1 if value is not None and predicate(value) else 0
        longest = max(longest, run)
    return longest


def load_daily(path):
    with path.open(newline="", encoding="utf-8") as handle:
        reader = csv.DictReader(handle)
        columns = reader.fieldnames or []
        required = {"date", "day", "population_world"}
        if not required.issubset(columns):
            raise ValueError(f"{path}: missing required columns {sorted(required - set(columns))}")
        rows, invalid = [], []
        for line, raw in enumerate(reader, 2):
            row = {k: number(v) for k, v in raw.items() if k != "date"}
            row["date"] = raw["date"]
            row["_date"] = date.fromisoformat(raw["date"])
            if row["day"] != len(rows):
                raise ValueError(f"{path}:{line}: expected contiguous day {len(rows)}, got {row['day']}")
            if rows and row["_date"] != rows[-1]["_date"] + timedelta(days=1):
                raise ValueError(f"{path}:{line}: non-daily or unordered date")
            for key, value in raw.items():
                if key != "date" and value not in ("", None) and row[key] is None:
                    invalid.append({"line": line, "field": key, "value": value})
            rows.append(row)
    if not rows or rows[0]["day"] != 0:
        raise ValueError(f"{path}: opening day 0 is required")
    if any(row["population_world"] is None for row in rows):
        raise ValueError(f"{path}: population_world has missing or invalid values")
    return rows, {"columns": columns, "invalid_numeric_cells": invalid}


def load_json(path):
    if path is None or not path.exists():
        return None
    with path.open(encoding="utf-8") as handle:
        return json.load(handle)


def series(rows, field):
    return [row.get(field) for row in rows]


def period_report(opening, days, label, expected_days=None):
    end = days[-1] if days else opening
    npl = [r.get("npl_ratio") for r in days
           if r.get("private_loans_total") is not None and r["private_loans_total"] > 0]
    loans = series(days, "private_loans_total")
    active = series(days, "enterprises_active")
    trade = series(days, "trade_batches_cross_continent_daily")
    nutrition = series(days, "nutrition_mean")
    low = [r for r in days if r.get("nutrition_mean") is not None and r["nutrition_mean"] < LOW_NUTRITION]
    first_low = low[0]["date"] if low else None
    price = {}
    for good in PRICES:
        field = f"price_index_{good}"
        values = [opening.get(field), *series(days, field)]
        price[good] = {"first": values[0], **stats(values)}
    populations = {
        name: change(opening.get(f"population_{name}"), end.get(f"population_{name}"))
        for name in ("world", *REGIONS, *POWERS)
    }
    return {
        "label": label, "start_date": opening["date"], "end_date": end["date"],
        "first_day": days[0]["day"] if days else None, "last_day": end["day"],
        "days": len(days), "calendar_period_days": expected_days,
        "partial_calendar_period": None if expected_days is None else len(days) != expected_days,
        "population": populations,
        "nutrition_percent": {**stats(nutrition),
            "days_below_80": len(low) if any(v is not None for v in nutrition) else None,
            "days_below_95": sum(v is not None and v < RECOVERY_NUTRITION for v in nutrition)
                if any(v is not None for v in nutrition) else None,
            "longest_run_below_95_days": longest_run(nutrition, lambda n: n < RECOVERY_NUTRITION),
            "longest_run_below_80_days": longest_run(nutrition, lambda n: n < LOW_NUTRITION),
            "first_low_settlement_date": first_low},
        "famine_deaths": change(opening.get("famine_deaths_total"), end.get("famine_deaths_total")),
        "enterprises": {
            "actually_producing": stats(active),
            "actual_producing_share_percent": stats([
                ratio(r.get("enterprises_active"), r.get("enterprises_total")) for r in days]),
            "days_with_production": None if not any(v is not None for v in active)
                else sum(v is not None and v > 0 for v in active),
            "longest_zero_production_run_days": longest_run(active, lambda n: n == 0),
            "utilization_percent": stats(series(days, "enterprise_utilization")),
            "registered_final": end.get("enterprises_total"),
            "operating_or_acquired_final": end.get("enterprises_alive"),
            "administration_final": end.get("enterprises_administration"),
            "liquidating_final": end.get("enterprises_liquidating"),
            "closed_final": end.get("enterprises_closed"),
        },
        "private_credit": {
            "loans_minor_units": stats(loans),
            "days_with_positive_loans": None if not any(v is not None for v in loans)
                else sum(v is not None and v > 0 for v in loans),
            "loan_observation_days": sum(v is not None for v in loans),
            "npl_percent_positive_loan_book_only": stats(npl),
            "npl_final_percent": end.get("npl_ratio")
                if end.get("private_loans_total") is not None and end["private_loans_total"] > 0 else None,
            "npl_note": "Undefined when loan principal is zero or missing; zero-loan days excluded.",
            "bank_cash_minor_units": stats(series(days, "private_bank_cash")),
            "reserved_bank_cash_minor_units": stats(series(days, "private_reserves_total")),
        },
        "cross_continental_dispatches": {
            **stats(trade),
            "total_batches": sum(trade) if trade and all(v is not None for v in trade) else None,
            "days_with_dispatch": None if not any(v is not None for v in trade)
                else sum(v is not None and v > 0 for v in trade),
            "longest_zero_dispatch_run_days": longest_run(trade, lambda n: n == 0),
        },
        "price_indices_opening_100": price,
        "market_worked_hours_daily": stats(series(days, "macro_worked_hours")),
        "fiscal": {
            "sovereign_zero_cash_share_after_day_28_percent": stats([
                r.get("sovereign_zero_cash_share") for r in days if r["day"] >= FISCAL_CYCLE_DAYS]),
            "sovereign_defaults_final": end.get("sovereign_default_count"),
            "cash_zero_note": "Opening cash may be zero before the first fiscal cycle; zero cash is not default.",
        },
    }


def calendar_periods(rows, period):
    groups = defaultdict(list)
    for row in rows[1:]:
        simulated = row["_date"] - timedelta(days=1)
        half = 1 if simulated.month <= 6 else 2
        key = (simulated.year, half if period == "half-year" else 0)
        groups[key].append(row)
    reports = []
    for (year, half), days in sorted(groups.items()):
        start = date(year, 1 if half in (0, 1) else 7, 1)
        end = date(year, 7, 1) if half == 1 else date(year + 1, 1, 1)
        label = str(year) if half == 0 else f"{year} H{half}"
        reports.append(period_report(rows[days[0]["day"] - 1], days, label, (end - start).days))
    return reports


def performance(path, rows):
    if path is None or not path.exists():
        return {"available": False, "reason": "performance file absent", "rows": []}
    with path.open(newline="", encoding="utf-8") as handle:
        entries = [{k: number(v) for k, v in row.items()} for row in csv.DictReader(handle)]
    counts = Counter((r["_date"] - timedelta(days=1)).year for r in rows[1:])
    issues = []
    seen = set()
    for item in entries:
        year = item.get("year")
        seen.add(year)
        if item.get("days") != counts.get(year):
            issues.append(f"{year}: performance days={item.get('days')}, CSV observed days={counts.get(year)}")
        item["csv_observed_days"] = counts.get(year)
        item["calendar_year_days"] = (date(int(year) + 1, 1, 1) - date(int(year), 1, 1)).days if year else None
        item["partial_year"] = item.get("days") != item["calendar_year_days"]
        item["rss_mib"] = item["rss_kib"] / 1024 if item.get("rss_kib") is not None else None
    for year in sorted(set(counts) - seen):
        issues.append(f"{year}: missing annual performance observation")
    return {"available": True, "source": str(path.resolve()), "issues": issues, "rows": entries,
            "note": "Only formal day advance is timed; bootstrap, CSV metrics and full-history final validation are excluded."}


def catalogue_energy(path):
    catalogue = load_json(path)
    if not catalogue:
        return {}, "No catalogue supplied: calorie-weighted metrics are unavailable."
    entries = {r["commodity_id"]: r for r in catalogue.get("commodities", [])}
    energy = {}
    for good, kcal in STAPLE_KCAL_KG.items():
        mass = number(entries.get(good, {}).get("unit_mass_kg"))
        if mass is not None and mass > 0:
            energy[good] = mass * kcal
    return energy, f"Unit masses: {path.resolve()}; kcal/kg: formal_macro/local.rs::energy."


def local_diagnostics(summary, energy, top):
    endpoints = (summary or {}).get("population_unit_endpoints")
    if not isinstance(endpoints, dict):
        return {"available": False, "reason": "No population_unit_endpoints in summary",
                "time_coverage": "terminal_snapshot_only"}
    locals_out, country_out, missing = [], [], []
    for unit, country in endpoints.items():
        country_out.append({
            "unit": unit,
            "population": change(number(country.get("opening_population")), number(country.get("final_population"))),
            "nutrition_percent": number(country.get("final_nutrition_percent")),
            "population_market_coverage_percent": number(country.get("final_population_market_coverage_percent")),
        })
        locals_raw = country.get("final_local_markets")
        if not isinstance(locals_raw, list):
            missing.append(f"{unit}: final_local_markets absent")
            continue
        for node in locals_raw:
            residents = number(node.get("residents"))
            if residents is None:
                missing.append(f"{unit}/{node.get('center')}: residents absent")
                continue
            if residents <= 0:
                continue
            goods = node.get("goods")
            if not isinstance(goods, dict):
                goods = {}
            required = ("inventory", "unmet", "demanded", "consumed")
            observed = {}
            absent = []
            for good in STAPLE_KCAL_KG:
                record = goods.get(good)
                if not isinstance(record, dict) or any(number(record.get(k)) is None for k in required):
                    absent.append(good)
                else:
                    observed[good] = {k: number(record[k]) for k in required}
            complete = not absent
            unfilled = sum(g["unmet"] for g in observed.values()) if complete else None
            physical_goods = [good for good, g in observed.items() if g["unmet"] > g["inventory"]]
            sufficient = not physical_goods if complete else None
            accounts = node.get("class_accounts")
            classes = {}
            if isinstance(accounts, list) and len(accounts) == len(CLASSES):
                for name, account in zip(CLASSES, accounts):
                    classes[name] = {k: number(account.get(k)) for k in ("cash", "income", "spending", "basic_cost_centimes")}
            poor = [name for name, account in classes.items()
                    if account["basic_cost_centimes"] is not None and account["basic_cost_centimes"] > 0
                    and account["cash"] is not None and account["cash"] < 1]
            cash_total = None
            if classes and all(c["cash"] is not None for c in classes.values()):
                cash_total = sum(c["cash"] for c in classes.values())
            demanded_kcal = consumed_kcal = inventory_kcal = gap_kcal = None
            if complete and all(g in energy for g in STAPLE_KCAL_KG):
                demanded_kcal = sum(g["demanded"] * energy[k] for k, g in observed.items())
                consumed_kcal = sum(g["consumed"] * energy[k] for k, g in observed.items())
                inventory_kcal = sum(g["inventory"] * energy[k] for k, g in observed.items())
                gap_kcal = sum(max(g["unmet"] - g["inventory"], 0) * energy[k] for k, g in observed.items())
            fulfilment = ratio(consumed_kcal, demanded_kcal)
            nutrition = number(node.get("nutrition_percent"))
            if nutrition is None:
                classification = "nutrition_observation_missing"
            elif nutrition >= LOW_NUTRITION:
                classification = "nutrition_at_least_80"
            elif not complete:
                classification = "low_nutrition_incomplete_staple_evidence"
            elif fulfilment is not None and fulfilment >= RECOVERY_NUTRITION:
                classification = "low_smoothed_nutrition_current_food_recovery"
            elif physical_goods:
                classification = "low_nutrition_physical_shortfall_observed"
            elif unfilled is not None and unfilled > 0 and poor:
                classification = "low_nutrition_sufficient_stock_cash_poor_classes"
            else:
                classification = "low_nutrition_sufficient_stock_other_purchase_constraint_or_lag"
            annual_hours = number(node.get("annual_civilian_labor_hours"))
            worked = number(node.get("worked_hours"))
            slots = number(node.get("resource_slot_count"))
            local = {
                "unit": unit, "center": node.get("center"), "residents": residents,
                "nutrition_percent": nutrition, "classification": classification,
                "all_nine_staples_observed": complete, "missing_staples": absent,
                "shelf_sufficient_for_each_staples_unmet": sufficient,
                "staples_with_physical_shortfall": physical_goods,
                "instant_food_fulfilment_percent": fulfilment,
                "food_energy_stock_days": ratio(inventory_kcal, demanded_kcal, 1),
                "unfilled_energy_not_covered_by_own_commodity_stock_percent": ratio(gap_kcal, demanded_kcal),
                "active_basic_demand_classes_cash_below_one": poor,
                "class_accounts": classes if classes else None,
                "class_cash_total": cash_total,
                "salaried_and_proprietor_cash_share_percent": ratio(
                    classes["salaried"]["cash"] + classes["proprietor"]["cash"], cash_total)
                    if cash_total is not None else None,
                "producer_cash": number(node.get("producer_cash")),
                "household_cash": number(node.get("household_cash")),
                "receipts_due": number(node.get("receipts_due")),
                "income": number(node.get("income")), "sales": number(node.get("sales")),
                "resource_slot_count": slots, "resource_land_weight": number(node.get("resource_land_weight")),
                "inhabited_without_resource_slots": None if slots is None else slots == 0,
                "worked_hours": worked, "annual_civilian_labor_hours": annual_hours,
                "worked_over_annual_civilian_hours_per_day_percent": ratio(
                    worked, annual_hours / 365 if annual_hours is not None else None),
                "staples": observed,
                "coal_and_clothing": {g: goods[g] for g in ("coal", "clothing", "cotton_cloth") if g in goods},
            }
            locals_out.append(local)
    low = [x for x in locals_out if x["nutrition_percent"] is not None and x["nutrition_percent"] < LOW_NUTRITION]
    categories = defaultdict(lambda: {"centers": 0, "residents": 0})
    for row in low:
        group = categories[row["classification"]]
        group["centers"] += 1
        group["residents"] += row["residents"]
    observed_classes = [r for r in locals_out if r["class_cash_total"] is not None]
    class_cash = {c: sum(r["class_accounts"][c]["cash"] for r in observed_classes) for c in CLASSES}
    total_cash = sum(class_cash.values())
    return {
        "available": True, "time_coverage": "terminal_snapshot_only",
        "inference_limits": [
            "CSV contains global daily nutrition, not local daily nutrition. Persistent local poverty cannot be proved from one terminal snapshot.",
            "Physical shortage compares each staple's own unmet quantity with its own remaining shelf. No cross-commodity substitution or cross-market pooling is assumed.",
            "Sufficient stock plus cash-poor classes supports an affordability explanation; it does not prove exclusive causality.",
            "nutrition_percent is smoothed. Current food fulfilment can recover before the smoothed nutrition measure.",
            "Resource land weight is an allocation weight, not measured hectares.",
        ],
        "inhabited_centers": len(locals_out), "observed_residents": sum(r["residents"] for r in locals_out),
        "low_nutrition_centers": len(low), "low_nutrition_residents": sum(r["residents"] for r in low),
        "low_nutrition_categories": dict(categories),
        "inhabited_without_resource_slots": [r["center"] for r in locals_out if r["inhabited_without_resource_slots"]],
        "inhabited_centers_resource_slots_unobserved": sum(r["resource_slot_count"] is None for r in locals_out),
        "class_cash": {"markets_with_complete_class_cash": len(observed_classes),
            "by_class_minor_units": class_cash if observed_classes else None,
            "salaried_and_proprietor_share_percent": ratio(
                class_cash["salaried"] + class_cash["proprietor"], total_cash)},
        "missing_evidence": missing,
        "largest_low_nutrition_centers": sorted(low, key=lambda r: r["residents"], reverse=True)[:top],
        "countries": country_out, "centers": locals_out,
    }


def describe_run(csv_path, summary_path, perf_path, period):
    rows, validity = load_daily(csv_path)
    summary = load_json(summary_path)
    issues = []
    if summary is not None:
        if summary.get("days_completed") != rows[-1]["day"]:
            issues.append("summary.days_completed does not match CSV")
        if summary.get("end_date") != rows[-1]["date"]:
            issues.append("summary.end_date does not match CSV")
    else:
        issues.append("Summary file absent: endpoint breakdown and validation are unavailable")
    report = {
        "csv": str(csv_path.resolve()),
        "summary": str(summary_path.resolve()) if summary is not None else None,
        "start_date": rows[0]["date"], "end_date": rows[-1]["date"],
        "days_completed": rows[-1]["day"],
        "completed_requested_1900_1910_span": rows[0]["date"] == "1900-01-01"
            and rows[-1]["date"] == "1910-01-01" and rows[-1]["day"] == 3652,
        "input_issues": issues, "csv_numeric_validity": validity,
        "coverage_from_runner": (summary or {}).get("coverage"),
        "validation_from_runner": (summary or {}).get("terminal_validation"),
        "redlines_from_runner": (summary or {}).get("redlines"),
        "seed": (summary or {}).get("seed"),
        "metric_notes_from_runner": (summary or {}).get("metric_notes"),
        "full_observed_period": period_report(rows[0], rows[1:], "full_observed_run"),
        "calendar_periods": calendar_periods(rows, period),
        "performance": performance(perf_path, rows),
    }
    return rows, summary, report


def fmt(value, digits=2):
    if value is None:
        return "N/A"
    return f"{value:,.{digits}f}"


def print_report(result, top):
    before, current = result["before"], result["current"]
    print(f"Current: {current['days_completed']} days, {current['start_date']} -> {current['end_date']}")
    print("Full requested decade completed:", current["completed_requested_1900_1910_span"])
    print("Coverage:", json.dumps(current["coverage_from_runner"], ensure_ascii=False))
    print("NPL uses positive-loan days only. Local analysis is terminal-only.")
    print("\nPeriod | days | world change % | nutrition mean/min/end % | new famine | active mean/min/end | util mean % | loan-positive days | trade/day")
    for p in current["calendar_periods"]:
        pop, nutrition = p["population"]["world"], p["nutrition_percent"]
        active = p["enterprises"]["actually_producing"]
        print(f"{p['label']} | {p['days']}/{p['calendar_period_days']} | {fmt(pop['change_percent'],4)} | "
              f"{fmt(nutrition['mean'])}/{fmt(nutrition['min'])}/{fmt(nutrition['last'])} | "
              f"{fmt(p['famine_deaths']['change'],0)} | {fmt(active['mean'])}/{fmt(active['min'],0)}/{fmt(active['last'],0)} | "
              f"{fmt(p['enterprises']['utilization_percent']['mean'])} | "
              f"{p['private_credit']['days_with_positive_loans']}/{p['private_credit']['loan_observation_days']} | "
              f"{fmt(p['cross_continental_dispatches']['mean'])}")
    matched = result["same_duration_comparison"]
    if matched.get("available"):
        print(f"\nMatched duration: {matched['days']} days")
        for label in ("before", "current"):
            p = matched[label]
            print(f"{label}: pop {fmt(p['population']['world']['change_percent'],4)}%; "
                  f"nutrition mean/end {fmt(p['nutrition_percent']['mean'])}/{fmt(p['nutrition_percent']['last'])}%; "
                  f"famine {fmt(p['famine_deaths']['change'],0)}; "
                  f"active mean {fmt(p['enterprises']['actually_producing']['mean'])}; "
                  f"cross-continental batches {fmt(p['cross_continental_dispatches']['total_batches'],0)}")
    p = current["full_observed_period"]
    print("\nPopulation | opening | current | change %")
    for name in (*REGIONS, *POWERS):
        v = p["population"][name]
        print(f"{name} | {fmt(v['opening'],0)} | {fmt(v['closing'],0)} | {fmt(v['change_percent'],4)}")
    print("\nPrice index | first | minimum | maximum | current")
    for name, values in p["price_indices_opening_100"].items():
        print(f"{name} | {fmt(values['first'])} | {fmt(values['min'])} | {fmt(values['max'])} | {fmt(values['last'])}")
    credit = p["private_credit"]
    print("\nCredit:", json.dumps(credit, ensure_ascii=False))
    print("\nPerformance year | days | mean ms/day | p95 ms/day | entities | ledger entries | RSS MiB")
    for v in current["performance"]["rows"]:
        print(f"{v.get('year')} | {v.get('days')} | {fmt(v.get('mean_ms_per_day'))} | "
              f"{fmt(v.get('p95_ms_per_day'))} | {fmt(v.get('entity_count'),0)} | "
              f"{fmt(v.get('ledger_transactions'),0)} | {fmt(v.get('rss_mib'))}")
    local = current["local_endpoint_diagnostics"]
    if local["available"]:
        print(f"\nTerminal low nutrition: {local['low_nutrition_centers']}/{local['inhabited_centers']} centers; "
              f"{fmt(local['low_nutrition_residents'],0)} residents")
        print("Categories:", json.dumps(local["low_nutrition_categories"], ensure_ascii=False))
        print("Class cash:", json.dumps(local["class_cash"], ensure_ascii=False))
        print("Largest low-nutrition centers (terminal snapshot):")
        for row in local["largest_low_nutrition_centers"][:top]:
            print(f"  {row['unit']} / {row['center']}: residents={fmt(row['residents'],0)}, "
                  f"nutrition={fmt(row['nutrition_percent'])}%, current food={fmt(row['instant_food_fulfilment_percent'])}%, "
                  f"stock days={fmt(row['food_energy_stock_days'])}, "
                  f"physical unmet gap={fmt(row['unfilled_energy_not_covered_by_own_commodity_stock_percent'],4)}%, "
                  f"cash-poor basic classes={','.join(row['active_basic_demand_classes_cash_below_one']) or 'none observed'}, "
                  f"category={row['classification']}")
    else:
        print("\nLocal endpoints:", local["reason"])
    for run_name, run in (("before", before), ("current", current)):
        for issue in [*run["input_issues"], *run["performance"].get("issues", [])]:
            print(f"INPUT NOTE {run_name}: {issue}")
        missing = run["full_observed_period"]["nutrition_percent"]["missing"]
        if missing:
            print(f"INPUT NOTE {run_name}: {missing} missing daily nutrition observations")
        if run["csv_numeric_validity"]["invalid_numeric_cells"]:
            print(f"INPUT NOTE {run_name}: invalid numeric CSV cells present, inspect JSON")
    print("\nThis diagnostic does not declare a partial run to have passed the 10-year acceptance.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True)
    parser.add_argument("--current", type=Path, required=True)
    parser.add_argument("--before-summary", type=Path)
    parser.add_argument("--summary", type=Path)
    parser.add_argument("--before-performance", type=Path)
    parser.add_argument("--performance", type=Path)
    parser.add_argument("--commodity-catalog", type=Path)
    parser.add_argument("--period", choices=("half-year", "year"), default="half-year")
    parser.add_argument("--top-centers", type=int, default=12)
    parser.add_argument("--json-out", type=Path)
    args = parser.parse_args()
    if args.top_centers < 0:
        parser.error("--top-centers must be nonnegative")
    b_summary = args.before_summary or args.before.with_suffix(".summary.json")
    c_summary = args.summary or args.current.with_suffix(".summary.json")
    b_perf = args.before_performance or args.before.with_suffix(".performance.csv")
    c_perf = args.performance or args.current.with_suffix(".performance.csv")
    b_rows, b_summary_data, before = describe_run(args.before, b_summary, b_perf, args.period)
    c_rows, c_summary_data, current = describe_run(args.current, c_summary, c_perf, args.period)
    energy, energy_note = catalogue_energy(args.commodity_catalog)
    current["local_endpoint_diagnostics"] = local_diagnostics(c_summary_data, energy, args.top_centers)
    current["local_endpoint_diagnostics"]["energy_conversion_source"] = energy_note
    if b_rows[0]["date"] == c_rows[0]["date"]:
        days = min(len(b_rows), len(c_rows)) - 1
        matched = {
            "available": True, "days": days,
            "before": period_report(b_rows[0], b_rows[1:days + 1], "before_same_duration"),
            "current": period_report(c_rows[0], c_rows[1:days + 1], "current_same_duration"),
            "seed_equal": None if before["seed"] is None or current["seed"] is None else before["seed"] == current["seed"],
        }
    else:
        matched = {"available": False, "reason": "Opening dates differ; no aligned comparison inferred"}
    result = {
        "schema": "wwo-wave7-b-readonly-diagnostic-v1",
        "period_assignment": "Each row describes the completed interval [date-1 day, date); day 0 is excluded from daily means and flows.",
        "missing_data_policy": "Missing/invalid values remain null with observation counts. Missing files are reported; NPL is undefined for an empty loan book.",
        "before": before, "current": current, "same_duration_comparison": matched,
    }
    print_report(result, args.top_centers)
    if args.json_out:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False) + "\n", encoding="utf-8")
        print(f"\nJSON written: {args.json_out.resolve()}")


if __name__ == "__main__":
    main()

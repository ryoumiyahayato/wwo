#!/usr/bin/env python3
"""Compare two native Wave 7-B1 baseline exports without running the simulation.

Usage (requires matplotlib; this command writes PNG files):
    python tools/world_data/plot_wave7_b_before_after.py \
        --before before.json --after after.json --output local-artifacts/wave7-compare
    python tools/world_data/plot_wave7_b_before_after.py \
        --before before.json --after after.json --scope united_states_1900

Default scope ``all`` writes one dashboard for the world and each of the eight
observed countries. Curves use daily observations, not interpolated 30-day
samples. The axis includes the requested 3,650-day horizon even for partial or
failed runs. Missing values remain gaps; shaded days lack paired observations.
These are comparison figures, not an automatic macro-stability acceptance gate.
The v1 export has treasury/debt but no tax-rate series; none is reconstructed.
"""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
import textwrap

from plot_wave7_b1_baseline import COUNTRIES, OUTPUT, PRICES, finite, load


HORIZON_DAYS = 3650
RUN_STYLES = ("--", "-")
COLORS = ("#277f99", "#ca7542", "#6c56a1", "#39926f")


def field(row: dict, key: str):
    """A missing or null observation stays missing, including optional metrics."""
    value = row
    for part in key.split("."):
        if not isinstance(value, dict):
            return None
        value = value.get(part)
    return value


def percentage(numerator, denominator):
    if not finite(numerator) or not finite(denominator) or denominator <= 0:
        return None
    return 100 * numerator / denominator


def rows_for(data: dict, scope: str) -> list[dict]:
    rows = []
    for sample in data["daily_metrics"]:
        source = sample.get("global", {}) if scope == "global" else sample.get("countries", {}).get(scope, {})
        row = dict(source)
        row["day"] = sample["day"]
        row["integrity"] = sample.get("integrity", {})
        firms = row.get("enterprises", {})
        row["enterprise_unobserved_percent"] = percentage(firms.get("unobserved"), firms.get("total"))
        row["nutrition_coverage_percent"] = percentage(row.get("nutrition_covered_population"), row.get("population"))
        rows.append(row)
    return rows


def ledger_summary(data: dict) -> str:
    # Keep i128 ledger values as Python integers for the integrity annotation.
    # Conversion to floating point is only used when drawing the curves.
    values = [field(row, "integrity.ledger_difference_centimes") for row in data["daily_metrics"]]
    exact = [value for value in values if isinstance(value, int) and not isinstance(value, bool)]
    if not exact:
        return "ledger: unobserved"
    peak = max(abs(value) for value in exact)
    suffix = " (incomplete observations)" if len(exact) != len(values) else ""
    return f"max |ledger difference| = {peak:,} centimes{suffix}"


def context_notes(before: dict, after: dict) -> list[str]:
    notes = []
    if before.get("start_date") != after.get("start_date"):
        notes.append("Different opening dates: elapsed-day curves are not a matched historical comparison.")
    if before.get("metric_definitions") != after.get("metric_definitions"):
        notes.append("Metric definitions differ or are unreported; check comparability before acceptance.")
    coverage_keys = ("active_administrative_rows", "resource_districts", "formal_place_bindings")
    before_coverage = before.get("runtime_coverage") or {}
    after_coverage = after.get("runtime_coverage") or {}
    if any(before_coverage.get(key) != after_coverage.get(key) for key in coverage_keys):
        notes.append("Administrative/resource coverage differs between runs.")
    for label, data in (("Before", before), ("After", after)):
        coverage = data.get("runtime_coverage") or {}
        assets = coverage.get("runtime_assets") or {}
        if assets.get("city_model_asset_bytes") == 0:
            notes.append(f"{label}: city-plan assets absent; construction/expansion coverage is limited.")
        elif "city_model_asset_bytes" not in assets:
            notes.append(f"{label}: city-plan asset coverage is unreported.")
        error = data.get("error")
        if error:
            notes.append(f"{label}: {error.get('phase', 'unknown phase')} at day {error.get('day', '?')}: "
                         f"{error.get('message', 'no failure detail')}")
    return notes


def draw(before: dict, after: dict, scope: str, output: Path, notes: list[str]) -> Path:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.lines import Line2D
    from matplotlib.ticker import MaxNLocator

    runs = (before, after)
    rows = [rows_for(data, scope) for data in runs]
    horizon = max(HORIZON_DAYS, *(data["completed_days"] for data in runs))
    paired = min(data["completed_days"] for data in runs) if all(rows) else 0
    name = "World" if scope == "global" else COUNTRIES[scope][0]
    plt.rcParams.update({"font.family": "DejaVu Sans", "font.size": 9,
                         "axes.spines.top": False, "axes.spines.right": False})
    fig, axes = plt.subplots(5, 2, figsize=(18, 23), facecolor="#f6f8fa")
    fig.subplots_adjust(left=.075, right=.955, top=.835, bottom=.135, hspace=.58, wspace=.29)
    fig.text(.075, .975, "WWO / WAVE 7-B", fontsize=12, color="#506c80", weight="bold")
    fig.text(.075, .948, f"Macro stabilization: before / after | {name}", fontsize=23, weight="bold", color="#193d50")
    fig.text(.075, .927, f"3,650-day comparison horizon | Paired observations: day 0 to {paired:,}"
             if all(rows) else "3,650-day comparison horizon | No paired native observations", color="#506c80")
    for i, (label, data) in enumerate(zip(("Before", "After"), runs)):
        y = .905 - i * .032
        fig.text(.075, y, f"{label}: {data['completed_days']:,} / {data['requested_days']:,} days | "
                 f"{data.get('start_date', '?')} to {data.get('end_date', '?')} | {data['status']} | "
                 f"commit {str(data.get('source_commit', 'unreported'))[:12]}", fontsize=9)
        fig.text(.075, y - .013, f"{label}: {ledger_summary(data)}", fontsize=8.5, color="#506c80")
    fig.legend([Line2D([], [], color="#344f5d", ls=style, lw=2) for style in RUN_STYLES],
               ["Before", "After"], loc="upper right", bbox_to_anchor=(.955, .929), frameon=False, ncol=2)

    def panel(ax, title, ylabel, metrics, *, symlog=False, percent=False, reference=None):
        ax.set_title(title, loc="left", fontsize=11, weight="bold", color="#193d50", pad=10)
        ax.set(xlabel="Simulation day", ylabel=ylabel, xlim=(0, horizon))
        ax.xaxis.set_major_locator(MaxNLocator(6, integer=True))
        ax.grid(alpha=.16)
        if paired < horizon:
            ax.axvspan(paired, horizon, color="#8797a2", alpha=.09, zorder=0)
        any_observed = False
        for source, style in zip(rows, RUN_STYLES):
            days = [row["day"] for row in source]
            for (key, _, scale), color in zip(metrics, COLORS):
                values = [field(row, key) for row in source]
                observed = [value / scale if finite(value) else math.nan for value in values]
                any_observed |= any(math.isfinite(value) for value in observed)
                ax.plot(days, observed, ls=style, color=color, lw=1.25,
                        marker="." if len(source) == 1 else None)
        if symlog:
            ax.set_yscale("symlog", linthresh=1)
        if percent:
            # Keep the standard 0..100 range visible without hiding outliers.
            low, high = ax.get_ylim()
            ax.set_ylim(min(-2, low), max(102, high))
        if reference is not None:
            ax.axhline(reference, color="#82919a", lw=.8, ls=":")
        if any_observed:
            ax.legend([Line2D([], [], color=color, lw=1.8) for color in COLORS[:len(metrics)]],
                      [label for _, label, _ in metrics], frameon=False, fontsize=8, ncol=2)
        else:
            ax.text(.5, .5, "No observed values", transform=ax.transAxes, ha="center", color="#506c80")

    panel(axes[0, 0], "A | Gross daily output", "Million centimes / day (symlog)", [
        ("total_output_constant_centimes", "Fixed opening prices", 1e6),
        ("total_output_current_centimes", "Current prices", 1e6)], symlog=True)
    panel(axes[0, 1], "B | Commodity prices", "Fixed basket: opening = 100 (symlog)", [
        (f"price_indices.{key}", label, 1) for key, label in PRICES.items()], symlog=True, reference=100)
    panel(axes[1, 0], "C | Treasury and government debt", "Million centimes (symlog)", [
        ("treasury_cash_centimes", "Treasury cash", 1e6),
        ("government_debt_centimes", "Government debt", 1e6)], symlog=True)
    panel(axes[1, 1], "D | Enterprise operation and observation", "Percent", [
        ("enterprises.operating_rate", "Operating / observed firms", .01),
        ("enterprise_unobserved_percent", "Unobserved / all firms", 1)], percent=True)
    panel(axes[2, 0], "E | Enterprise stoppages", "Enterprise count (symlog)", [
        ("enterprises.stopped", "Stopped", 1), ("enterprises.bankrupt", "Bankrupt", 1),
        ("enterprises.unobserved", "Unobserved", 1)], symlog=True)
    panel(axes[2, 1], "F | Nutrition and population coverage", "Percent", [
        ("nutrition_mean_bp", "Covered residents: mean nutrition", 100),
        ("nutrition_coverage_percent", "Residents covered / population", 1)], percent=True, reference=80)
    panel(axes[3, 0], "G | Population and famine deaths", "Million people (symlog)", [
        ("population", "Living population", 1e6),
        ("famine_deaths_cumulative", "Cumulative famine deaths", 1e6),
        ("undernourished_population", "Nutrition below 0.8", 1e6)], symlog=True)
    panel(axes[3, 1], "H | Administrative unrest", "Basis points", [
        ("unrest_mean_bp", "District mean", 1), ("unrest_peak_bp", "District peak", 1)])
    axes[3, 1].set_ylim(-100, 10100)
    panel(axes[4, 0], "I | War and crisis context", "Active count", [
        ("active_wars", "Wars", 1), ("active_dynamic_crises", "Dynamic crises", 1),
        ("active_famine_crises", "Famine crises (subset)", 1)])
    axes[4, 0].yaxis.set_major_locator(MaxNLocator(integer=True))
    panel(axes[4, 1], "J | Global ledger conservation", "Cash minus budget: centimes (symlog)", [
        ("integrity.ledger_difference_centimes", "Global signed difference", 1)], symlog=True, reference=0)

    footer = ["Daily measurements only. Shading marks days without paired observations; curves stop at each run's last completed day.",
              "Gaps mean unobserved, not zero. Gross output includes intermediate goods and is not GDP. Treasury/debt do not imply an observed tax rate.",
              "Nutrition covers modeled catchments; operation rates exclude unobserved firms. National war counts overlap. The ledger panel is global.",
              "Full-horizon curves and a zero ledger difference alone do not establish macro stability; these figures do not issue a pass/fail verdict."]
    detail_lines = [line for note in notes for line in textwrap.wrap(note, width=155)]
    # Long native error messages remain in the source JSON and console output.
    if len(detail_lines) > 5:
        detail_lines = detail_lines[:4] + ["Additional input/failure notes are printed by the command; consult both source JSON files."]
    fig.text(.075, .104, "\n".join(footer + detail_lines), va="top", fontsize=8,
             color="#506c80", linespacing=1.4)
    path = output / f"wave7_b_before_after_{scope}.png"
    fig.savefig(path, dpi=160)
    plt.close(fig)
    return path


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--before", type=Path, required=True, help="Pre-tuning baseline_v1 JSON")
    parser.add_argument("--after", type=Path, required=True, help="Post-tuning baseline_v1 JSON")
    parser.add_argument("--output", type=Path, default=OUTPUT / "before-after", help="Directory for comparison PNGs")
    parser.add_argument("--scope", choices=("all", "global", *COUNTRIES), default="all",
                        help="Default all: global plus eight individual country dashboards")
    args = parser.parse_args()
    try:
        before, after = load(args.before), load(args.after)
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.error(f"Invalid baseline input: {error}")
    notes = context_notes(before, after)
    scopes = ("global", *COUNTRIES) if args.scope == "all" else (args.scope,)
    args.output.mkdir(parents=True, exist_ok=True)
    charts = [str(draw(before, after, scope, args.output, notes)) for scope in scopes]
    print(json.dumps({
        "before": {"input": str(args.before), "status": before["status"], "completed_days": before["completed_days"]},
        "after": {"input": str(args.after), "status": after["status"], "completed_days": after["completed_days"]},
        "comparison_horizon_days": HORIZON_DAYS,
        "paired_observed_days": min(before["completed_days"], after["completed_days"]),
        "notes": notes, "charts": charts, "acceptance": "not automatically assessed",
    }, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()

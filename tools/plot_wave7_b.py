#!/usr/bin/env python3
"""Plot the real formal-world CSVs produced by wwo-headless-sim.

Example (from the repository root):

    python tools/plot_wave7_b.py \
        --before local-artifacts/world-data-audit/wave7/before.csv \
        --after local-artifacts/world-data-audit/wave7/after.csv

The companion YEARLY files are discovered as before.performance.csv and
after.performance.csv. No simulation, smoothing of balances, fabricated
series, or replacement values for missing metrics is performed here. A labelled
30-day mean is drawn over the actual daily cargo observations for readability;
the enterprise inactivity comparison is also an explicitly labelled 30-day mean.
All rates exported by the runner, including debt_ratio and NPL, are percentages.
Debt ratio means debt / (cash + debt), NOT debt / GDP.
"""
from __future__ import annotations

import argparse
import csv
import json
import textwrap
from dataclasses import dataclass
from datetime import datetime, timedelta
from pathlib import Path
from typing import Sequence

import matplotlib
matplotlib.use("Agg")
import matplotlib.dates as mdates
import matplotlib.pyplot as plt
from matplotlib.ticker import MaxNLocator
import numpy as np


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUT = ROOT / "local-artifacts/world-data-audit/wave7"
COUNTRIES = (
    ("gbr", "Britain", "#2563a6"),
    ("fra", "France", "#009c86"),
    ("deu", "Germany", "#9d619f"),
    ("rus", "Russia", "#bd6234"),
    ("qing", "Qing", "#c39008"),
    ("jpn", "Japan", "#c94d68"),
    ("usa", "USA", "#547d3f"),
)
COMMODITIES = (
    ("grain", "Wheat", "#b17b12"),
    ("coal", "Coal", "#374151"),
    ("iron", "Iron ore", "#b35d46"),
    ("cloth", "Cotton cloth", "#6374b3"),
)
BEFORE = "#c15a50"
AFTER = "#147f82"
INK = "#182d42"
MUTED = "#5d6c7b"
GRID = "#dce3e9"
# Mirrors formal_ai::REVIEW_DAYS (rust/strategic-host/src/formal_ai.rs).
# Each jurisdiction receives its first domestic-tax assessment in this cycle.
FISCAL_CYCLE_DAYS = 28


@dataclass
class Run:
    path: Path
    rows: list[dict[str, str]]
    dates: list[datetime]
    perf: list[dict[str, str]]
    summary: dict | None = None

    def values(self, field: str) -> np.ndarray:
        try:
            values = np.asarray([float(r[field]) for r in self.rows], dtype=float)
        except (KeyError, ValueError) as exc:
            raise ValueError(f"{self.path}: missing or nonnumeric field {field!r}") from exc
        if not np.isfinite(values).all():
            raise ValueError(f"{self.path}: nonfinite values in {field!r}")
        return values

    @property
    def days(self) -> int:
        return int(self.rows[-1]["day"])

    @property
    def coverage_gaps(self) -> list[str]:
        # Read the runner's coverage verdict when available, and retain the
        # same concrete omissions in CSV-only previews of interrupted runs.
        gaps = []
        row = self.rows[-1]
        if "admin_count" not in row:
            gaps.append("administrative coverage unreported")
        elif int(row["admin_count"]) == 0:
            gaps.append("no administrative map")
        if "construction_city_plans" in row and int(row["construction_city_plans"]) == 0:
            gaps.append("no construction city plans")
        if "population_market_coverage" in row and float(row["population_market_coverage"]) < 99.999:
            gaps.append("unmapped population")
        if "population_unassigned" in row and int(row["population_unassigned"]) > 0:
            gaps.append("unassigned continent attribution")
        coverage = (self.summary or {}).get("coverage", {})
        if coverage.get("status") == "partial" and not gaps:
            gaps.append("partial coverage reported by runner; see summary")
        return gaps

    @property
    def validation_failed(self) -> bool:
        return (self.summary or {}).get("terminal_validation", {}).get("status") == "failed"

    @property
    def coverage_status(self) -> str:
        gaps = self.coverage_gaps
        return "INCOMPLETE GLOBAL COVERAGE (" + "; ".join(gaps) + ")" if gaps else "no reported coverage omissions"

    @property
    def target_scope(self) -> str:
        """Distinguish the source catalogue's target states from extra population roots."""
        endpoints = (self.summary or {}).get("population_unit_endpoints", {})
        if not endpoints:
            return ""
        try:
            catalogue = json.loads((ROOT / "data/world_map/historical/political_units_1900.json").read_text())
            crosswalk = json.loads((ROOT / "data/world_map/historical/major_economy_polity_crosswalk_1900.json").read_text())
        except FileNotFoundError:
            return ""
        aliases = {polity: row["economy_entity_id"] for row in crosswalk["records"]
                   for polity in row["polity_ids"]}
        targets = {aliases.get(row["id"], row["id"]) for row in catalogue["units"]
                   if row.get("status") == "sovereign"}
        if not targets:
            return ""
        mapped = sum(endpoints.get(unit, {}).get("final_population_market_coverage_percent") == 100
                     for unit in targets)
        extra = [row for unit, row in endpoints.items()
                 if unit not in targets and row.get("final_population", 0) > 0
                 and row.get("final_population_market_coverage_percent") == 0]
        residents = sum(row["final_population"] for row in extra)
        return (f"Target sovereign states fully mapped: {mapped}/{len(targets)}. "
                f"Additional statistical roots without modeled markets: {len(extra)} "
                f"({residents / 1e6:,.2f}m residents).")

    @property
    def coverage(self) -> str:
        names = (("market_count", "markets"), ("admin_count", "administrative units"),
                 ("local_market_count", "catchments"), ("enterprises_total", "enterprises"),
                 ("private_bank_count", "private banks"))
        items = [f"{int(self.rows[0][key]):,} {label}" for key, label in names if key in self.rows[0]]
        if "population_market_coverage" in self.rows[-1]:
            items.append(f"{float(self.rows[-1]['population_market_coverage']):.3f}% population mapped at end")
        return "Opening coverage: " + " · ".join(items)

    @property
    def label(self) -> str:
        return f"{self.dates[0]:%Y-%m-%d} → {self.dates[-1]:%Y-%m-%d} · {self.days:,} days"


def read_csv(path: Path) -> list[dict[str, str]]:
    with path.open(encoding="utf-8-sig", newline="") as handle:
        rows = list(csv.DictReader(handle))
    if not rows:
        raise ValueError(f"{path}: CSV has no data rows")
    return rows


def read_run(path: Path, performance: Path | None, allow_partial: bool) -> Run:
    rows = read_csv(path)
    days = [int(row["day"]) for row in rows]
    if days != list(range(days[-1] + 1)):
        raise ValueError(f"{path}: expected consecutive daily samples beginning at day 0")
    if days[-1] < 1:
        raise ValueError(f"{path}: at least one completed day is required")
    dates = [datetime.fromisoformat(row["date"]) for row in rows]
    start = datetime(1900, 1, 1)
    if any(d != start + timedelta(days=n) for d, n in zip(dates, days)):
        raise ValueError(f"{path}: date/day pairs do not match the formal Gregorian clock")
    if not allow_partial and (days[-1] != 3652 or dates[-1] != datetime(1910, 1, 1)):
        raise ValueError(f"{path}: a final acceptance plot requires all 3,652 days; use --allow-partial only for preview")
    perf_path = performance or path.with_suffix(".performance.csv")
    summary_path = path.with_suffix(".summary.json")
    summary = json.loads(summary_path.read_text(encoding="utf-8-sig")) if summary_path.exists() else None
    perf = read_csv(perf_path)
    expected_year_days: dict[int, int] = {}
    for endpoint in dates[1:]:
        year = (endpoint - timedelta(days=1)).year
        expected_year_days[year] = expected_year_days.get(year, 0) + 1
    actual_year_days = {int(row["year"]): int(row["days"]) for row in perf}
    if len(actual_year_days) != len(perf) or actual_year_days != expected_year_days:
        raise ValueError(f"{perf_path}: yearly day counts do not match the actual daily CSV interval")
    return Run(path, rows, dates, perf, summary)


def style() -> None:
    plt.rcParams.update({
        "font.family": "DejaVu Sans",
        "font.size": 10,
        "axes.titlesize": 12,
        "axes.titleweight": "bold",
        "axes.titlecolor": INK,
        "axes.labelcolor": MUTED,
        "axes.edgecolor": GRID,
        "axes.spines.top": False,
        "axes.spines.right": False,
        "xtick.color": MUTED,
        "ytick.color": MUTED,
        "axes.grid": True,
        "grid.color": GRID,
        "grid.linewidth": 0.65,
        "grid.alpha": 0.8,
        "axes.axisbelow": True,
        "legend.frameon": False,
        "figure.facecolor": "#f5f7fa",
        "axes.facecolor": "white",
        "savefig.facecolor": "#f5f7fa",
        "lines.linewidth": 1.65,
    })


def time_axis(ax: plt.Axes, run: Run) -> None:
    if run.days >= 730:
        ax.xaxis.set_major_locator(mdates.YearLocator(2))
        ax.xaxis.set_major_formatter(mdates.DateFormatter("%Y"))
    else:
        ax.xaxis.set_major_locator(mdates.AutoDateLocator(minticks=3, maxticks=6))
        ax.xaxis.set_major_formatter(mdates.DateFormatter("%b %Y"))
    ax.set_xlim(run.dates[0], run.dates[-1])
    ax.tick_params(axis="x", labelsize=9)
    ax.yaxis.set_major_locator(MaxNLocator(5))
    ax.margins(y=0.09)


def right_axis(ax: plt.Axes, label: str, color: str = MUTED) -> plt.Axes:
    right = ax.twinx()
    right.grid(False)
    right.spines["right"].set_visible(True)
    right.spines["right"].set_color(GRID)
    right.set_ylabel(label, color=color, labelpad=10)
    right.tick_params(axis="y", colors=color)
    right.yaxis.set_major_locator(MaxNLocator(5))
    return right


def merged_legend(ax: plt.Axes, other: plt.Axes | None = None, **kwargs) -> None:
    lines, labels = ax.get_legend_handles_labels()
    if other is not None:
        more, names = other.get_legend_handles_labels()
        lines += more
        labels += names
    ax.legend(lines, labels, fontsize=8, **kwargs)


def trailing_mean(series: np.ndarray, window: int = 30) -> np.ndarray:
    # Full windows only: no padding and no invented observations at either end.
    result = np.full(series.shape, np.nan)
    if len(series) >= window:
        result[window - 1:] = np.convolve(series, np.ones(window) / window, mode="valid")
    return result


def panel_heading(ax: plt.Axes, letter: str, title: str, detail: str) -> None:
    ax.set_title(f"({letter})  {title}", loc="left", pad=28)
    ax.text(0, 1.025, detail, transform=ax.transAxes, color=MUTED, fontsize=8.4, va="bottom")


def macro_dashboard(run: Run, output: Path, dpi: int, partial: bool) -> None:
    fig, axs = plt.subplots(3, 2, figsize=(22, 17))
    warning = bool(run.coverage_gaps) or run.validation_failed
    fig.subplots_adjust(left=0.065, right=0.93, bottom=0.105, top=0.81 if warning else 0.875,
                        wspace=0.35, hspace=0.58)
    title = "WWO  |  Ten-year formal-world macro dashboard"
    if partial:
        title = "WWO  |  PARTIAL-RUN PREVIEW · formal-world macro dashboard"
    elif run.validation_failed:
        title = "WWO  |  TERMINAL VALIDATION FAILED · macro dashboard"
    elif run.coverage_gaps:
        title = "WWO  |  INCOMPLETE WORLD COVERAGE · macro dashboard"
    fig.text(0.065, 0.964, title, fontsize=23, weight="bold", color=INK)
    fig.text(0.065, 0.934, run.label + "  |  Pure backend · daily observations", fontsize=12, color=MUTED)
    fig.text(0.065, 0.908, run.coverage, fontsize=9, color=BEFORE if warning else MUTED)
    if warning:
        notice = run.coverage_status
        if run.target_scope:
            notice += " | " + run.target_scope
        if run.validation_failed:
            notice += " | Terminal history validation failed; see companion summary."
        fig.text(0.065, 0.888, textwrap.fill(notice, 155), fontsize=9, color=BEFORE, va="top")
    x = run.dates

    ax = axs[0, 0]
    panel_heading(ax, "a", "World and seven major powers: population",
                  "Absolute populations; the world and country curves use separate labelled axes")
    ax.plot(x, run.values("population_world") / 1e9, color=INK, lw=2.7, label="World")
    ax.set_ylabel("World population · billions")
    right = right_axis(ax, "Country population · millions")
    for key, label, color in COUNTRIES:
        right.plot(x, run.values(f"population_{key}") / 1e6, color=color, label=label)
    time_axis(ax, run)
    merged_legend(ax, right, ncol=4, loc="upper left", bbox_to_anchor=(0, -0.14), borderaxespad=0)

    ax = axs[0, 1]
    panel_heading(ax, "b", "Core commodity prices",
                  "1900-01-01 = 100; fixed opening-population weights across markets")
    price_series = []
    for key, label, color in COMMODITIES:
        series = run.values(f"price_index_{key}")
        price_series.append(series)
        ax.plot(x, series, color=color, label=label, lw=2)
    ax.axhline(100, color=MUTED, ls=":", lw=1)
    ax.set_ylabel("Price index")
    if max(float(np.max(s)) for s in price_series) > 1500:
        ax.set_yscale("symlog", linthresh=100)
        ax.set_ylabel("Price index · symmetric log above 100")
    time_axis(ax, run)
    ax.legend(ncol=4, loc="upper left", fontsize=8.5, bbox_to_anchor=(0, -0.14), borderaxespad=0)

    ax = axs[1, 0]
    panel_heading(ax, "c", "Treasury cash and sovereign debt ratio",
                  "Solid = cash; dashed = debt / (cash + debt). This is not debt / GDP.")
    right = right_axis(ax, "Debt / (cash + debt) · %")
    for key, label, color in COUNTRIES:
        ax.plot(x, run.values(f"treasury_cash_{key}") / 1e6, color=color, label=label)
        right.plot(x, run.values(f"debt_ratio_{key}"), color=color, ls="--", alpha=0.75, lw=1.15)
    ax.set_ylabel("Treasury cash · million ledger minor units")
    ax.ticklabel_format(style="plain", axis="y", useOffset=False)
    right.set_ylim(-2, 105)
    time_axis(ax, run)
    ax.legend(ncol=4, loc="upper left", fontsize=8, bbox_to_anchor=(0, -0.14), borderaxespad=0)

    ax = axs[1, 1]
    panel_heading(ax, "d", "Intercontinental trade and enterprise survival",
                  "Cargo: daily dispatches + 30-day mean. Producing enterprises completed real batches.")
    trade = run.values("trade_batches_cross_continent_daily")
    ax.plot(x, trade, color="#a5c9e5", lw=0.55, alpha=0.8, label="Daily cargo batches")
    ax.plot(x, trailing_mean(trade), color="#346995", lw=2, label="Cargo · 30-day mean")
    ax.set_ylabel("Intercontinental cargo batches / day")
    right = right_axis(ax, "Enterprises · count")
    right.plot(x, run.values("enterprises_alive"), color=AFTER, label="Operating / acquired", lw=2)
    right.plot(x, run.values("enterprises_bankrupt"), color=BEFORE, label="Bankruptcy / closed states", lw=1.5)
    right.plot(x, run.values("enterprises_active"), color="#7255a5", label="Actually producing", ls=":", lw=2)
    time_axis(ax, run)
    ax.set_ylim(bottom=0)
    right.set_ylim(bottom=0)
    merged_legend(ax, right, ncol=2, loc="upper left", bbox_to_anchor=(0, -0.14), borderaxespad=0)

    ax = axs[2, 0]
    panel_heading(ax, "e", "Private banking: loans, reserves and NPL",
                  "Reserved cash includes policy reserves and pending withdrawals; it is part of total bank cash")
    loans = run.values("private_loans_total")
    ax.plot(x, loans / 1e6, color="#416b9e", label="Outstanding loans", lw=2)
    ax.plot(x, run.values("private_reserves_total") / 1e6, color=AFTER, label="Reserved bank cash", lw=2)
    ax.set_ylabel("Balance · million ledger minor units")
    right = right_axis(ax, "Non-performing loan share · %", BEFORE)
    # The exporter uses zero for an empty book, but its NPL ratio has no
    # economic denominator. Leave gaps rather than implying healthy credit.
    npl = np.where(loans > 0, run.values("npl_ratio"), np.nan)
    right.plot(x, npl, color=BEFORE, label="NPL · loan-bearing days only", ls="--", lw=1.8)
    empty_days = int(np.count_nonzero(loans[1:] <= 0))
    if empty_days:
        annotation = (f"NPL undefined on all {run.days:,} simulated days\n"
                      "(no outstanding private loans)") if empty_days == run.days else (
                      f"NPL omitted on {empty_days:,}/{run.days:,} days\n"
                      "with no outstanding private loans")
        ax.text(0.035, 0.72, annotation, transform=ax.transAxes, color=BEFORE,
                fontsize=9.5, va="top",
                bbox={"facecolor": "white", "edgecolor": "none", "alpha": 0.88, "pad": 5})
    right.set_ylim(-2, 105)
    time_axis(ax, run)
    merged_legend(ax, right, ncol=3, loc="upper left", bbox_to_anchor=(0, -0.14), borderaxespad=0)

    ax = axs[2, 1]
    panel_heading(ax, "f", "Social and military pressure",
                  "Mean across the recorded formal-world administrative / military state")
    ax.plot(x, run.values("turmoil_mean"), color="#a16097", label="Mean turmoil", lw=2)
    ax.plot(x, run.values("war_exhaustion_mean"), color="#b8683f", label="Mean war exhaustion", lw=2)
    ax.set_ylabel("Pressure · %")
    time_axis(ax, run)
    ax.set_ylim(bottom=0)
    ax.legend(ncol=2, loc="upper left", fontsize=8.5, bbox_to_anchor=(0, -0.14), borderaxespad=0)

    fig.text(0.065, 0.035,
             f"Source: {run.path.name}  ·  1900 is not a leap year; the interval to 1910-01-01 contains 3,652 days. "
             "Population includes aggregate residents.\n"
             "Enterprise states: operating/acquired, actually producing, and Administration/Liquidating/Closed. "
             "Bankruptcy states include recoverable cases; they are not all permanent closures.",
             fontsize=9, color=MUTED)
    fig.savefig(output, dpi=dpi)
    plt.close(fig)


def anomalies(run: Run) -> list[tuple[str, float]]:
    """Descriptive percentages, not extra acceptance thresholds or a composite score."""
    prices = np.concatenate([run.values(f"price_index_{key}")[1:] for key, _, _ in COMMODITIES])
    deviation = float(np.max(np.abs(prices - 100)))
    cash = np.column_stack([run.values(f"treasury_cash_{key}") for key, _, _ in COUNTRIES])
    # Day-zero treasuries are empty by definition, and first assessments are
    # staggered through REVIEW_DAYS. Compare only completed days >= that cycle;
    # do not interpret the unfunded opening as a fiscal collapse.
    assessed = run.values("day") >= FISCAL_CYCLE_DAYS
    if "sovereign_zero_cash_share" in run.rows[0]:
        zero_cash = run.values("sovereign_zero_cash_share")
        scope = "fiscal-government"
    elif "government_zero_cash_share" in run.rows[0]:
        zero_cash = run.values("government_zero_cash_share")
        scope = "government"
    else:
        zero_cash = np.mean(cash <= 0, axis=1) * 100
        scope = "major-power"
    empty_share = float(np.max(zero_cash[assessed])) if np.any(assessed) else float("nan")
    empty_label = (f"Peak {scope} zero-cash share\n"
                   f"after first {FISCAL_CYCLE_DAYS}-day fiscal cycle")
    population = run.values("population_world")
    drawdown = float(np.max((np.maximum.accumulate(population) - population)
                            / np.maximum.accumulate(population)) * 100)
    total = run.values("enterprises_total")[1:]
    producing = run.values("enterprises_active")[1:]
    if np.any(total <= 0) or np.any((producing < 0) | (producing > total)):
        raise ValueError(f"{run.path}: invalid actually-producing enterprise count/denominator")
    # Legal Operating/Acquired status can persist through years of zero output.
    # Measure real completed batches, excluding the pre-simulation opening row,
    # and average over a month so a scheduled idle day is not called a collapse.
    inactive_share = (1. - producing / total) * 100.
    enterprise_window = min(30, len(inactive_share))
    nonproducing = float(np.max(np.convolve(
        inactive_share, np.ones(enterprise_window) / enterprise_window, mode="valid")))
    loans = run.values("private_loans_total")[1:]
    loan_days = loans > 0
    npl = float(np.max(run.values("npl_ratio")[1:][loan_days])) if np.any(loan_days) else float("nan")
    empty_credit_days = float(np.mean(~loan_days) * 100)
    trade = run.values("trade_batches_cross_continent_daily")[1:]
    # Sustained inactivity: entire rolling month has zero dispatches. This does
    # not mislabel scheduled batches every few days as an economic standstill.
    trade_window = min(30, len(trade))
    monthly = np.convolve(trade, np.ones(trade_window), mode="valid")
    idle_months = float(np.mean(monthly == 0) * 100)
    return [
        ("Largest core-price deviation from opening", deviation),
        (empty_label, empty_share),
        ("Largest world-population drawdown", drawdown),
        ("Peak 30-day mean enterprise nonproduction share", nonproducing),
        ("Peak private-credit NPL share (when loans > 0)", npl),
        ("Days without outstanding private loans", empty_credit_days),
        ("Rolling months with no cross-continent cargo", idle_months),
    ]


def perf_column(run: Run, name: str) -> np.ndarray:
    try:
        values = np.array([float(row[name]) for row in run.perf])
    except (KeyError, ValueError) as exc:
        raise ValueError(f"{run.path}: yearly performance field {name!r} unavailable") from exc
    if not np.isfinite(values).all():
        raise ValueError(f"{run.path}: nonfinite yearly performance field {name!r}")
    return values


def tuning_and_performance(before: Run, after: Run, output: Path, dpi: int, partial: bool) -> None:
    fig = plt.figure(figsize=(22, 14))
    grid = fig.add_gridspec(2, 1, top=0.86, bottom=0.1, left=0.09, right=0.91,
                           height_ratios=(1.08, 1), hspace=0.45)
    ax = fig.add_subplot(grid[0])
    # The long diagnostic labels belong inside the canvas, not off its left edge.
    warning = bool(before.coverage_gaps or after.coverage_gaps) or before.validation_failed or after.validation_failed
    ax.set_position((0.31, 0.53, 0.60, 0.28 if warning else 0.33))
    fig.text(0.065, 0.96, "WWO  |  Numerical tuning and long-run performance", fontsize=23, color=INK, weight="bold")
    qualifier = "PARTIAL-RUN PREVIEW · " if partial else ""
    fig.text(0.065, 0.927, qualifier + f"Before: {before.label}   |   After: {after.label}", fontsize=11, color=MUTED)
    notice = "Measured formal-state metrics. No acceptance thresholds are inferred from this comparison."
    if warning:
        notice = f"Before: {before.coverage_status}. After: {after.coverage_status}."
        if before.validation_failed or after.validation_failed:
            notice += " Terminal history validation failed in at least one run; see summaries."
        if before.target_scope and before.target_scope == after.target_scope:
            notice += " " + after.target_scope
        elif before.target_scope or after.target_scope:
            notice += " Before: " + before.target_scope + " After: " + after.target_scope
        if before.target_scope or after.target_scope:
            notice += " Global population includes all statistical roots."
    if before.days != after.days:
        notice += " Unequal recorded intervals: this preview does not establish ten-year improvement."
    fig.text(0.065, 0.901, textwrap.fill(notice, 160),
             fontsize=10, color=BEFORE if warning else MUTED, va="top")
    left = anomalies(before)
    right = anomalies(after)
    labels = [item[0] for item in left]
    if labels != [item[0] for item in right]:
        raise ValueError("Before/after anomaly scope differs; supply matching CSV schemas")
    previous = np.array([item[1] for item in left])
    current = np.array([item[1] for item in right])
    y = np.arange(len(labels))[::-1]
    ax.barh(y + 0.15, previous, height=0.25, color=BEFORE, alpha=0.9, label="Untuned economics baseline")
    after_label = "Tuning candidate · partial run" if partial else "Final tuned baseline"
    ax.barh(y - 0.15, current, height=0.25, color=AFTER, alpha=0.95, label=after_label)
    ax.set_yticks(y, labels, fontsize=10)
    ax.set_title("(a)  Observed anomalies over the recorded interval", loc="left", pad=40)
    ax.set_xlabel("Percent (%) · price deviation and population drawdown are relative to their respective reference")
    finite = np.concatenate((previous, current))
    finite = finite[np.isfinite(finite)]
    upper = max(1.0, float(finite.max()))
    if upper > 300:
        ax.set_xscale("symlog", linthresh=1)
        ax.set_xlabel("Percent (%) · symmetric log scale above 1% to keep both large and small failures visible")
        ax.set_xlim(0, upper * 6)
    else:
        ax.set_xlim(0, upper * 1.25)
    for positions, values in ((y + 0.15, previous), (y - 0.15, current)):
        for position, value, name in zip(positions, values, labels):
            if np.isfinite(value):
                label = f"{value:,.2f}%"
            elif "fiscal cycle" in name:
                label = f"N/A · first {FISCAL_CYCLE_DAYS}-day cycle incomplete"
            else:
                label = "N/A · no outstanding loans"
            ax.annotate(label, (value if np.isfinite(value) else 0., position), xytext=(5, 0),
                        textcoords="offset points", va="center", color=INK, fontsize=9)
    ax.grid(axis="y", visible=False)
    ax.legend(loc="lower left", bbox_to_anchor=(0, 1.005), ncol=2, fontsize=10, borderaxespad=0)

    ax = fig.add_subplot(grid[1])
    right_ax = right_axis(ax, "Runtime entities · end of recorded year")
    partial_years = []
    for run, color, label, marker in ((before, BEFORE, "Before", "o"), (after, AFTER, "After", "s")):
        for row in run.perf:
            year, days = int(row["year"]), int(row["days"])
            full_year_days = (datetime(year + 1, 1, 1) - datetime(year, 1, 1)).days
            if days != full_year_days:
                partial_years.append(f"{label} {year}: {days}/{full_year_days} days")
        years = perf_column(run, "year")
        ax.plot(years, perf_column(run, "mean_ms_per_day"), color=color, label=f"{label} · ms/day",
                marker=marker, lw=2, ms=6)
        right_ax.plot(years, perf_column(run, "entity_count"), color=color,
                      label=f"{label} · runtime entities", ls="--", marker=marker, ms=4, alpha=0.65)
    ax.set_title("(b)  Yearly mean daily simulation time and runtime-world size", loc="left", pad=52)
    if partial_years:
        ax.text(0, 1.055, "Partial-year observations only · " + "; ".join(partial_years),
                transform=ax.transAxes, color=BEFORE, fontsize=9, va="bottom")
    ax.set_ylabel("Mean daily simulation time · ms/day")
    ax.set_xlabel("Simulation year · measured daily advances; export and startup excluded")
    ax.xaxis.set_major_locator(MaxNLocator(integer=True, nbins=10))
    ax.set_ylim(bottom=0)
    right_ax.set_ylim(bottom=0)
    merged_legend(ax, right_ax, loc="lower left", ncol=4, bbox_to_anchor=(0, 1.005), borderaxespad=0)
    ax.margins(x=0.035)
    fig.text(0.065, 0.025,
             "Runtime entities include retained identities and industrial sites; cumulative journals are counted separately. "
             "Per-year day counts, RSS and ledger-history counts remain in the companion performance CSVs.\n"
             f"Government cash starts at zero on day 0; the cash comparison uses day >= {FISCAL_CYCLE_DAYS} after the first fiscal cycle. "
             "Zero cash does not establish default.\n"
             "Fiscal cash-share scope is independent + belligerent governments: opening 53 + 2 = 55; daily counts remain in CSV.\n"
             "Inactive trade means a complete trailing 30-day window without an intercontinental dispatch. "
             "Empty loan books have an undefined NPL ratio.",
             fontsize=9, color=MUTED, linespacing=1.6)
    fig.savefig(output, dpi=dpi)
    plt.close(fig)


def main(argv: Sequence[str] | None = None) -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--before", type=Path, required=True, help="Untuned-economics daily CSV (first completed baseline)")
    parser.add_argument("--after", type=Path, required=True, help="Final tuned daily CSV")
    parser.add_argument("--before-performance", type=Path)
    parser.add_argument("--after-performance", type=Path)
    parser.add_argument("--output-dir", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--dpi", type=int, default=240)
    parser.add_argument("--allow-partial", action="store_true", help="Allow clearly labelled actual short-run previews")
    args = parser.parse_args(argv)
    if args.dpi < 100 or args.dpi > 600:
        parser.error("--dpi must be between 100 and 600")
    before = read_run(args.before, args.before_performance, args.allow_partial)
    after = read_run(args.after, args.after_performance, args.allow_partial)
    args.output_dir.mkdir(parents=True, exist_ok=True)
    style()
    partial = before.days != 3652 or after.days != 3652
    dashboard = args.output_dir / "wave7_b_10year_macro_dashboard.png"
    comparison = args.output_dir / "wave7_b_tuning_before_after_and_perf.png"
    macro_dashboard(after, dashboard, args.dpi, partial)
    tuning_and_performance(before, after, comparison, args.dpi, partial)
    print(dashboard)
    print(comparison)


if __name__ == "__main__":
    main()

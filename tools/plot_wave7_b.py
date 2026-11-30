#!/usr/bin/env python3
"""Plot the real formal-world CSVs produced by wwo-headless-sim.

Example (from the repository root):

    python tools/plot_wave7_b.py \
        --before local-artifacts/world-data-audit/wave7/before.csv \
        --after local-artifacts/world-data-audit/wave7/after.csv

The companion YEARLY files are discovered as before.performance.csv and
after.performance.csv. No simulation, smoothing of balances, fabricated
series, or replacement values for missing metrics is performed here. A labelled
30-day mean is drawn over the actual daily cargo observations for readability.
All rates exported by the runner, including debt_ratio and NPL, are percentages.
Debt ratio means debt / (cash + debt), NOT debt / GDP.
"""
from __future__ import annotations

import argparse
import csv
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


@dataclass
class Run:
    path: Path
    rows: list[dict[str, str]]
    dates: list[datetime]
    perf: list[dict[str, str]]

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
    def missing_administration(self) -> bool:
        return "admin_count" in self.rows[0] and int(self.rows[0]["admin_count"]) == 0

    @property
    def coverage(self) -> str:
        names = (("market_count", "markets"), ("admin_count", "administrative units"),
                 ("local_market_count", "catchments"), ("enterprises_total", "enterprises"),
                 ("private_bank_count", "private banks"))
        items = [f"{int(self.rows[0][key]):,} {label}" for key, label in names if key in self.rows[0]]
        suffix = "  |  WARNING: ADMINISTRATIVE COVERAGE MISSING" if self.missing_administration else ""
        return "Opening coverage: " + " · ".join(items) + suffix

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
    return Run(path, rows, dates, read_csv(perf_path))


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
    fig.subplots_adjust(left=0.065, right=0.93, bottom=0.075, top=0.875,
                        wspace=0.35, hspace=0.58)
    title = "WWO  |  Ten-year formal-world macro dashboard"
    if partial:
        title = "WWO  |  PARTIAL-RUN PREVIEW · formal-world macro dashboard"
    elif run.missing_administration:
        title = "WWO  |  INCOMPLETE WORLD COVERAGE · macro dashboard"
    fig.text(0.065, 0.964, title, fontsize=23, weight="bold", color=INK)
    fig.text(0.065, 0.934, run.label + "  |  Pure backend · daily observations", fontsize=12, color=MUTED)
    fig.text(0.065, 0.908, run.coverage, fontsize=9, color=BEFORE if run.missing_administration else MUTED)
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
    merged_legend(ax, right, ncol=4, loc="upper left")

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
    ax.legend(ncol=4, loc="upper left", fontsize=8.5)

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
    ax.legend(ncol=4, loc="upper left", fontsize=8)

    ax = axs[1, 1]
    panel_heading(ax, "d", "Intercontinental trade and enterprise survival",
                  "Cargo = actual dispatches per day; dark line = trailing 30-day mean")
    trade = run.values("trade_batches_cross_continent_daily")
    ax.plot(x, trade, color="#a5c9e5", lw=0.55, alpha=0.8, label="Daily cargo batches")
    ax.plot(x, trailing_mean(trade), color="#346995", lw=2, label="Cargo · 30-day mean")
    ax.set_ylabel("Intercontinental cargo batches / day")
    right = right_axis(ax, "Enterprises · count")
    right.plot(x, run.values("enterprises_alive"), color=AFTER, label="Operating / acquired", lw=2)
    right.plot(x, run.values("enterprises_bankrupt"), color=BEFORE, label="Non-operating", lw=1.5)
    time_axis(ax, run)
    ax.set_ylim(bottom=0)
    right.set_ylim(bottom=0)
    merged_legend(ax, right, ncol=2, loc="upper left")

    ax = axs[2, 0]
    panel_heading(ax, "e", "Private banking: loans, reserves and NPL",
                  "Reserved cash includes policy reserves and pending withdrawals; it is part of total bank cash")
    ax.plot(x, run.values("private_loans_total") / 1e6, color="#416b9e", label="Outstanding loans", lw=2)
    ax.plot(x, run.values("private_reserves_total") / 1e6, color=AFTER, label="Reserved bank cash", lw=2)
    ax.set_ylabel("Balance · million ledger minor units")
    right = right_axis(ax, "Non-performing loan share · %", BEFORE)
    right.plot(x, run.values("npl_ratio"), color=BEFORE, label="NPL", ls="--", lw=1.8)
    right.set_ylim(-2, 105)
    time_axis(ax, run)
    merged_legend(ax, right, ncol=3, loc="upper left")

    ax = axs[2, 1]
    panel_heading(ax, "f", "Social and military pressure",
                  "Mean across the recorded formal-world administrative / military state")
    ax.plot(x, run.values("turmoil_mean"), color="#a16097", label="Mean turmoil", lw=2)
    ax.plot(x, run.values("war_exhaustion_mean"), color="#b8683f", label="Mean war exhaustion", lw=2)
    ax.set_ylabel("Pressure · %")
    time_axis(ax, run)
    ax.set_ylim(bottom=0)
    ax.legend(ncol=2, loc="upper left", fontsize=8.5)

    fig.text(0.065, 0.035,
             f"Source: {run.path.name}  ·  1900 is not a leap year; the interval to 1910-01-01 contains 3,652 days. "
             "Population includes aggregate residents; enterprise counts describe formal registered enterprises.",
             fontsize=9, color=MUTED)
    fig.savefig(output, dpi=dpi)
    plt.close(fig)


def anomalies(run: Run) -> list[tuple[str, float]]:
    """Descriptive percentages, not extra acceptance thresholds or a composite score."""
    prices = np.concatenate([run.values(f"price_index_{key}")[1:] for key, _, _ in COMMODITIES])
    deviation = float(np.max(np.abs(prices - 100)))
    cash = np.column_stack([run.values(f"treasury_cash_{key}") for key, _, _ in COUNTRIES])
    # Prefer the independent/belligerent sovereign subset when available.
    if "sovereign_zero_cash_share" in run.rows[0]:
        empty_share = float(np.max(run.values("sovereign_zero_cash_share")[1:]))
        empty_label = "Peak sovereigns with zero cash"
    elif "government_zero_cash_share" in run.rows[0]:
        empty_share = float(np.max(run.values("government_zero_cash_share")[1:]))
        empty_label = "Peak governments with zero cash"
    else:
        empty_share = float(np.max(np.mean(cash[1:] <= 0, axis=1)) * 100)
        empty_label = "Peak major powers with zero cash"
    population = run.values("population_world")
    drawdown = float(np.max((np.maximum.accumulate(population) - population)
                            / np.maximum.accumulate(population)) * 100)
    alive = run.values("enterprises_alive")
    bankrupt = run.values("enterprises_bankrupt")
    total = alive + bankrupt
    nonoperating = float(np.max(np.divide(bankrupt[1:], total[1:],
                                          out=np.zeros_like(total[1:]), where=total[1:] > 0)) * 100)
    npl = float(np.max(run.values("npl_ratio")[1:]))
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
        ("Peak non-operating enterprise share", nonoperating),
        ("Peak private-credit NPL share", npl),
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
    ax.set_position((0.31, 0.54, 0.60, 0.32))
    fig.text(0.065, 0.96, "WWO  |  Numerical tuning and long-run performance", fontsize=23, color=INK, weight="bold")
    qualifier = "PARTIAL-RUN PREVIEW · " if partial else ""
    fig.text(0.065, 0.927, qualifier + f"Before: {before.label}   |   After: {after.label}", fontsize=11, color=MUTED)
    coverage_warning = before.missing_administration or after.missing_administration
    fig.text(0.065, 0.901,
             "WARNING: A run has no administrative coverage; this is not full-system acceptance." if coverage_warning else
             "Measured formal-state metrics. Lower anomaly percentages describe fewer failures; no target values are imposed on the simulation.",
             fontsize=10, color=BEFORE if coverage_warning else MUTED)
    left = anomalies(before)
    right = anomalies(after)
    labels = [item[0] for item in left]
    if labels != [item[0] for item in right]:
        raise ValueError("Before/after anomaly scope differs; supply matching CSV schemas")
    previous = np.array([item[1] for item in left])
    current = np.array([item[1] for item in right])
    y = np.arange(len(labels))[::-1]
    ax.barh(y + 0.15, previous, height=0.25, color=BEFORE, alpha=0.9, label="First unmodified baseline")
    ax.barh(y - 0.15, current, height=0.25, color=AFTER, alpha=0.95, label="Final tuned baseline")
    ax.set_yticks(y, labels, fontsize=10)
    ax.set_title("(a)  Observed anomalies over the recorded interval", loc="left", pad=20)
    ax.set_xlabel("Percent (%) · price deviation and population drawdown are relative to their respective reference")
    upper = max(1.0, float(max(previous.max(), current.max())))
    if upper > 300:
        ax.set_xscale("symlog", linthresh=1)
        ax.set_xlabel("Percent (%) · symmetric log scale above 1% to keep both large and small failures visible")
        ax.set_xlim(0, upper * 6)
    else:
        ax.set_xlim(0, upper * 1.25)
    for positions, values in ((y + 0.15, previous), (y - 0.15, current)):
        for position, value in zip(positions, values):
            ax.annotate(f"{value:,.2f}%", (value, position), xytext=(5, 0),
                        textcoords="offset points", va="center", color=INK, fontsize=9)
    ax.grid(axis="y", visible=False)
    ax.legend(loc="upper right", ncol=2, fontsize=10)

    ax = fig.add_subplot(grid[1])
    right_ax = right_axis(ax, "Active runtime entities · year end")
    for run, color, label, marker in ((before, BEFORE, "Before", "o"), (after, AFTER, "After", "s")):
        years = perf_column(run, "year")
        ax.plot(years, perf_column(run, "mean_ms_per_day"), color=color, label=f"{label} · ms/day",
                marker=marker, lw=2, ms=6)
        right_ax.plot(years, perf_column(run, "entity_count"), color=color,
                      label=f"{label} · active entities", ls="--", marker=marker, ms=4, alpha=0.65)
    ax.set_title("(b)  Yearly mean daily simulation time and active-world size", loc="left", pad=24)
    ax.set_ylabel("Mean daily simulation time · ms/day")
    ax.set_xlabel("Simulation year · measured daily advances; export and startup excluded")
    ax.xaxis.set_major_locator(MaxNLocator(integer=True, nbins=10))
    ax.set_ylim(bottom=0)
    right_ax.set_ylim(bottom=0)
    merged_legend(ax, right_ax, loc="upper left", ncol=4)
    ax.margins(x=0.035)
    fig.text(0.065, 0.042,
             "Entity counts cover active formal-world objects, not cumulative transaction history. "
             "Per-year day counts, RSS and ledger-history counts remain available in the companion performance CSVs.\n"
             "A zero-cash balance is a diagnostic symptom; it is not automatically a recorded sovereign default. "
             "Inactive trade means an entire trailing 30-day window without an intercontinental dispatch.",
             fontsize=9, color=MUTED, linespacing=1.8)
    fig.savefig(output, dpi=dpi)
    plt.close(fig)


def main(argv: Sequence[str] | None = None) -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--before", type=Path, required=True, help="Unmodified-main daily CSV")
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

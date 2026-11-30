"""Render the two acceptance figures from paired native, complete monthly CSVs."""
import argparse
import csv
import math
from datetime import date
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.dates as mdates
import matplotlib.pyplot as plt
import numpy as np

POWERS = dict(british_isles_1900="Britain", country_fra="France", german_empire="Germany",
              russian_empire="Russia", qing_empire="Qing", empire_of_japan="Japan",
              united_states_1900="USA")
GOODS = dict(wheat="Wheat", coal="Coal", pig_iron="Pig iron", cotton_cloth="Cotton cloth")


def read(path):
    with path.open(newline="", encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    start, end = date(1900, 1, 1), date(1910, 1, 1)
    dates = [date.fromisoformat(r["date"]) for r in rows]
    if (len(rows) != 121 or dates[0] != start or dates[-1] != end or
            any(d.day != 1 or int(r["day"]) != (d - start).days for d, r in zip(dates, rows)) or
            any(int(r["interval_days"]) != (right - left).days or not 28 <= (right - left).days <= 31
                for r, left, right in zip(rows[1:], dates, dates[1:]))):
        raise ValueError(f"{path} does not cover all 120 months and 3,652 native days")
    return dates, rows


def series(rows, key):
    return np.array([float(r[key]) if r[key] else np.nan for r in rows])


def ratio(a, b):
    return np.divide(a, b, out=np.full_like(a, np.nan), where=b != 0)


def years(ax):
    ax.xaxis.set_major_locator(mdates.YearLocator(2))
    ax.xaxis.set_major_formatter(mdates.DateFormatter("%Y"))


def legend(ax, twin=None, columns=3):
    h, labels = ax.get_legend_handles_labels()
    if twin:
        j, k = twin.get_legend_handles_labels()
        h, labels = h + j, labels + k
    ax.legend(h, labels, fontsize=8, ncol=columns, loc="best", framealpha=.87)


def dashboard(out, dates, rows):
    fig, axes = plt.subplots(3, 2, figsize=(16, 12), layout="constrained")
    a, b, c, d, e, f = axes.flat
    right = a.twinx()
    a.plot(dates, series(rows, "population_world") / 1e6, color="black", label="World")
    a.set_ylabel("World, million people")
    for i, (k, label) in enumerate(POWERS.items()):
        right.plot(dates, series(rows, "population_" + k) / 1e6, color=f"C{i}", label=label)
    right.set_ylabel("National accounts, millions")
    legend(a, right, 4)
    for k, label in GOODS.items():
        p = series(rows, "price_" + k)
        b.plot(dates, 100 * p / p[0], label=label)
    b.set_ylabel("Mean national quote, opening = 100")
    legend(b)
    right = c.twinx()
    for i, (k, label) in enumerate(POWERS.items()):
        cash = series(rows, "cash_" + k)
        debt = series(rows, "bond_debt_" + k)
        c.plot(dates, cash / 1e6, label=label, color=f"C{i}")
        right.plot(dates, 100 * ratio(debt, cash), ls=":", color=f"C{i}")
    c.set_ylabel("Treasury, million minor units")
    right.set_ylabel("Dotted: bond principal / cash (%)")
    legend(c, columns=4)
    right = d.twinx()
    d.plot(dates, ratio(series(rows, "intercontinental_dispatches"), series(rows, "interval_days")),
           label="Intercontinental dispatches", color="C0")
    right.plot(dates, series(rows, "firms_live"), label="Surviving plants", color="C1")
    right.plot(dates, series(rows, "bankruptcies"), label="Bankruptcy cases to date", color="C3")
    d.set_ylabel("Dispatches per day, monthly mean")
    right.set_ylabel("Count")
    legend(d, right, 2)
    right = e.twinx()
    loans = series(rows, "loan_principal")
    e.plot(dates, loans, label="Loan principal", color="C0")
    right.plot(dates, 100 * ratio(series(rows, "overdue_principal"), loans), label="Overdue share", color="C3")
    e.set_ylabel("Outstanding minor units")
    right.set_ylabel("NPL (% of outstanding principal)")
    if not loans.any():
        e.text(.03, .72, "No outstanding loans; NPL undefined", transform=e.transAxes)
    legend(e, right)
    f.plot(dates, series(rows, "unrest_bp") / 100, label="District unrest")
    f.plot(dates, series(rows, "war_exhaustion_bp") / 100, label="Sovereign war exhaustion")
    f.set_ylabel("Mean (%)")
    legend(f)
    for ax, title in zip(axes.flat, ["A   Population", "B   Commodity prices", "C   Public finances",
                                     "D   Trade and firms", "E   Private credit", "F   Political conditions"]):
        ax.set_title(title, loc="left")
        years(ax)
    fig.suptitle("WWO    |    A decade of formal world settlements, 1900–1910", fontsize=19)
    fig.savefig(out / "wave7_b_10year_macro_dashboard.png", dpi=185)
    plt.close(fig)


def comparison(out, dates, before, after):
    metrics = ["World population\n(change, %)", "Funded treasuries\n(share, %)",
               "Operating plants\n(share, %)", "Trade dispatches\n(per day)", "NPL\n(%)"]

    def score(r):
        days = sum(int(x["interval_days"]) for x in r)
        return [100 * (float(r[-1]["population_world"]) / float(r[0]["population_world"]) - 1),
                100 * float(r[-1]["funded_governments"]) / float(r[-1]["sovereigns"]),
                100 * ratio(series(r, "plants_operating"), series(r, "firms_live"))[-1],
                sum(int(x["intercontinental_dispatches"]) for x in r) / days,
                100 * ratio(series(r, "overdue_principal"), series(r, "loan_principal"))[-1]]

    fig, (ax, perf) = plt.subplots(2, 1, figsize=(13.8, 9), layout="constrained")
    x = np.arange(len(metrics))
    for dx, run, color, name in [(-.2, before, "#727f8f", "First baseline"), (.2, after, "#087e83", "Final run")]:
        values = score(run)
        bars = ax.bar(x + dx, np.nan_to_num(values), .38, color=color, label=name)
        ax.bar_label(bars, labels=[f"{v:.2f}" if math.isfinite(v) else "N/A" for v in values], padding=4)
    ax.set_xticks(x, metrics)
    ax.margins(y=.18)
    ax.set_title("Terminal health measures and decade-average freight", loc="left")
    legend(ax)
    twin = perf.twinx()
    years_ = np.arange(1900, 1910)
    for rows, color, name in [(before, "#727f8f", "First baseline"), (after, "#087e83", "Final run")]:
        costs, entities = [], []
        for year in years_:
            group = [r for prev, r in zip(dates, rows[1:]) if prev.year == year]
            costs.append(sum(float(r["step_ms"]) for r in group) / sum(int(r["interval_days"]) for r in group))
            entities.append(int(group[-1]["entities"]))
        perf.plot(years_, costs, marker="o", color=color, label=name + " ms/day")
        twin.plot(years_, entities, ls="--", color=color, label=name + " entities")
    perf.set_xticks(years_)
    perf.set_ylabel("Elapsed settlement + daily checks (ms/day)")
    twin.set_ylabel("Tracked entities at year-end")
    perf.set_title("Annual cost per simulated day and tracked entity count", loc="left")
    legend(perf, twin, 2)
    fig.suptitle("WWO    |    Balance changes and runtime cost", fontsize=19)
    fig.savefig(out / "wave7_b_tuning_before_after_and_perf.png", dpi=185)
    plt.close(fig)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, default=Path("local-artifacts/world-data-audit/wave7"))
    args = parser.parse_args()
    out = args.directory
    dates, before = read(out / "wave7_b_before.csv")
    after_dates, after = read(out / "wave7_b_after.csv")
    if dates != after_dates or {r["seed"] for r in before + after} != {before[0]["seed"]}:
        raise ValueError("run dates or seeds differ")
    plt.rcParams.update({"axes.spines.top": False, "axes.grid": True, "grid.alpha": .18,
                         "axes.axisbelow": True, "axes.titleweight": "bold"})
    dashboard(out, dates, after)
    comparison(out, dates, before, after)


if __name__ == "__main__":
    main()

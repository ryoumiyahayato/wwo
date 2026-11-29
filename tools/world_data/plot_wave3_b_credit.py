#!/usr/bin/env python3
"""Plot the real Rust stress-test export, never a synthetic financial time series.

Run the Rust test with WWO_CREDIT_AUDIT_DIR=local-artifacts/world-data-audit/wave3
(using an absolute path when cargo's working directory differs), then run this file.
Requires matplotlib and numpy; no network or additional data source is used.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUTPUT = ROOT / "local-artifacts/world-data-audit/wave3"


def load(path: Path) -> dict:
    data = json.loads(path.read_text(encoding="utf-8"))
    if data["schema"] != "wwo_wave3_b_credit_stress_v1" or not 180 <= data["days"] <= 365:
        raise ValueError("Expected a 180–365 day native Rust stress export")
    for scenario in ("steady", "shocked"):
        rows = data[scenario]
        if len(rows) != data["days"] or [r["day"] for r in rows] != list(range(1, data["days"] + 1)):
            raise ValueError("Missing, repeated or out-of-order daily observations")
        for row in rows:
            if any(not isinstance(value, int) for value in row.values()):
                raise ValueError("Financial metrics must be exported as integers")
            if row["ledger_gap"] != 0 or row["ledger_total"] != row["ledger_budget"]:
                raise ValueError("Ledger conservation failed; refusing to draw a passing chart")
        if rows[-1]["cross_continent_arrivals"] <= 0:
            raise ValueError("No delivered intercontinental trade in the native run")
    return data


def draw(data: dict, output: Path) -> list[Path]:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    import numpy as np

    plt.rcParams.update({"font.family": "DejaVu Sans", "font.size": 11,
                         "axes.spines.top": False, "axes.spines.right": False,
                         "figure.facecolor": "#f7f9fb", "axes.facecolor": "white"})
    colors = {"steady": "#227e91", "shocked": "#c95c42", "capital": "#344f72", "purple": "#8464a6"}
    x = np.arange(1, data["days"] + 1)
    series = {s: {k: np.array([r[k] for r in data[s]]) for k in data[s][0]}
              for s in ("steady", "shocked")}
    steady, shock = series["steady"], series["shocked"]
    output.mkdir(parents=True, exist_ok=True)

    def axis_style(ax, title):
        ax.set_title(title, loc="left", weight="bold", color="#17384b", pad=14)
        ax.grid(axis="y", alpha=.16)
        ax.set_xlim(1, data["days"])
        ax.axvspan(1, 90, color="#eebc9e", alpha=.16, zorder=0)
        ax.axvline(90, color="#a58a79", lw=1, ls=":")
        ax.ticklabel_format(axis="y", style="plain", useOffset=False)

    fig, axes = plt.subplots(3, 1, figsize=(15, 12.5), sharex=True)
    fig.subplots_adjust(left=.09, right=.90, top=.85, bottom=.11, hspace=.39)
    fig.text(.09, .956, "WWO / WAVE 3-B", weight="bold", color="#647884", fontsize=12)
    fig.text(.09, .918, "Funded credit, arrears and resolution", weight="bold", color="#17384b", fontsize=25)
    fig.text(.09, .883, f"{data['days']} native days · {len(data['banks'])} banks · {len(data['firms'])} enrolled firms · Americas / Europe / Asia", color="#536978")
    ax = axes[0]
    axis_style(ax, "A  |  Loan principal and deposit reserve coverage")
    ax.plot(x, shock["loans_outstanding"], color=colors["capital"], lw=2.3, label="Outstanding principal")
    ax.plot(x, shock["cumulative_lending"], color=colors["capital"], lw=1.3, ls="--", alpha=.55, label="Cumulative disbursements")
    ax.set_ylabel("Minor currency units")
    right = ax.twinx()
    right.spines["right"].set_visible(True)
    right.plot(x, shock["reserve_ratio_bp"] / 100, color=colors["steady"], lw=1.8, label="Bank cash / deposits")
    right.axhline(20, color=colors["steady"], ls=":", lw=1.3, label="Minimum reserve: 20%")
    right.set_ylabel("Cash / deposits (%)", color=colors["steady"])
    right.set_ylim(bottom=0)
    handles, labels = ax.get_legend_handles_labels()
    h, lab = right.get_legend_handles_labels()
    ax.legend(handles + h, labels + lab, loc="upper right", frameon=False, ncol=2, fontsize=9)
    ax = axes[1]
    axis_style(ax, "B  |  Enrolled enterprise states")
    for key, label, color in [("normal", "Performing", colors["steady"]), ("overdue", "In arrears", "#d58b38"),
                              ("liquidating", "Administration / liquidation", colors["shocked"]),
                              ("acquired", "Acquired sites", colors["purple"]), ("bankrupt", "Closed sites", "#525e68")]:
        ax.step(x, shock[key], where="post", color=color, lw=2, label=label)
    ax.set_ylim(-.15, len(data["firms"]) + .8)
    ax.set_yticks(range(len(data["firms"]) + 1))
    ax.set_ylabel("Enterprises")
    ax.legend(frameon=False, ncol=3, loc="upper right", fontsize=9)
    ax = axes[2]
    axis_style(ax, "C  |  Bank equity and non-performing loans")
    ax.plot(x, steady["bank_capital"], color=colors["steady"], lw=1.6, ls="--", label="Equity: steady scenario")
    ax.plot(x, shock["bank_capital"], color=colors["capital"], lw=2.3, label="Equity: shock scenario")
    ax.set_ylabel("Minor currency units")
    right = ax.twinx()
    right.spines["right"].set_visible(True)
    right.plot(x, shock["npl_bp"] / 100, color=colors["shocked"], lw=1.8, label="NPL / outstanding principal")
    right.set_ylim(0, 105)
    right.set_ylabel("NPL ratio (%)", color=colors["shocked"])
    handles, labels = ax.get_legend_handles_labels()
    h, lab = right.get_legend_handles_labels()
    ax.legend(handles + h, labels + lab, frameon=False, loc="upper right", fontsize=9)
    ax.set_xlabel("Days after bank capitalization and loan issue")
    fig.text(.09, .055, "Shading: local commodity quote shock, days 1–90. Funding comes from existing accounts; no opening bank grant.", fontsize=10, color="#536978")
    fig.text(.09, .030, "Cash/deposit coverage can exceed 100% because banks also have paid-in equity. All daily ledger reconciliation gaps = 0.", fontsize=10, color="#536978")
    first = output / "wave3_b_credit_and_bankruptcy_sim.png"
    fig.savefig(first, dpi=240)
    plt.close(fig)

    def rolling(values, window=7):
        # Trailing average only: no look-ahead or invented recovery observations.
        return np.array([np.mean(values[max(0, i-window+1):i+1]) for i in range(len(values))])

    fig, axes = plt.subplots(3, 1, figsize=(15, 12.5), sharex=True)
    fig.subplots_adjust(left=.09, right=.87, top=.85, bottom=.13, hspace=.38)
    fig.text(.09, .956, "WWO / WAVE 3-B", weight="bold", color="#647884", fontsize=12)
    fig.text(.09, .918, "A shock propagates; the world keeps producing", weight="bold", color="#17384b", fontsize=25)
    fig.text(.09, .883, "Paired native runs from the same saved world · observed cash, debt and physical production", color="#536978")
    market_axis = axes[1].twinx()
    market_axis.spines["right"].set_visible(True)
    site_axis = axes[2].twinx()
    site_axis.spines["right"].set_visible(True)
    for scenario, rows in series.items():
        color = colors[scenario]
        label = "Steady" if scenario == "steady" else "Commodity shock"
        defaulted = (rows["overdue"] + rows["liquidating"] + rows["acquired"] + rows["bankrupt"]) * 100 / len(data["firms"])
        axes[0].plot(x, defaulted, color=color, lw=2.3, label=label)
        axes[1].plot(x, rows["credit_liquidity"], color=color, lw=2.3, label=f"{label}: lendable cash")
        market_axis.plot(x, rows["market_liquidity"], color=color, lw=1.4, ls="--", alpha=.7, label=f"{label}: market cash")
        axes[2].plot(x, rolling(rows["world_output"]), color=color, lw=2.3, label=f"{label}: all producers")
        site_axis.plot(x, rolling(rows["historical_output"]), color=color, lw=1.4, ls="--", alpha=.7, label=f"{label}: named factories")
    axis_style(axes[0], "A  |  Share of firms in arrears or having entered resolution")
    axes[0].set_ylabel("Enrolled firms (%)")
    axes[0].set_ylim(-2, 102)
    axes[0].legend(frameon=False, loc="upper right")
    axis_style(axes[1], "B  |  Lendable bank cash and funded market liquidity")
    axes[1].set_ylabel("Lendable bank cash")
    axes[1].set_ylim(bottom=0)
    market_axis.set_ylabel("Market settlement cash", color="#536978")
    market_axis.set_ylim(bottom=0)
    market_axis.ticklabel_format(axis="y", style="plain", useOffset=False)
    handles, labels = axes[1].get_legend_handles_labels()
    other_handles, other_labels = market_axis.get_legend_handles_labels()
    axes[1].legend(handles + other_handles, labels + other_labels, frameon=False, ncol=2, fontsize=8, loc="upper left")
    axis_style(axes[2], "C  |  Gross output, at fixed pre-shock prices (7-day trailing mean)")
    axes[2].set_ylabel("All producers: value / day")
    axes[2].set_ylim(bottom=0)
    site_axis.set_ylabel("Named factories: value / day", color="#536978")
    site_axis.set_ylim(bottom=0)
    site_axis.ticklabel_format(axis="y", style="plain", useOffset=False)
    handles, labels = axes[2].get_legend_handles_labels()
    other_handles, other_labels = site_axis.get_legend_handles_labels()
    axes[2].legend(handles + other_handles, labels + other_labels, frameon=False, ncol=2, fontsize=8, loc="upper right")
    axes[2].set_xlabel("Days after bank capitalization and loan issue")
    end = data["shocked"][-1]
    fig.text(.09, .073, f"End state: {end['normal']} performing · {end['acquired']} acquired · {end['bankrupt']} closed · {end['cross_continent_arrivals']} delivered intercontinental shipments", fontsize=10, color="#536978")
    fig.text(.09, .048, "Output includes farms and workshops; named factories use the right axis. Supply constraints can stop solvent sites.", fontsize=10, color="#536978")
    fig.text(.09, .023, "Native reserve conversions remain in the existing ledger budget. Private financial transfers never increase that budget.", fontsize=10, color="#536978")
    second = output / "wave3_b_financial_crisis_shock_test.png"
    fig.savefig(second, dpi=240)
    plt.close(fig)
    return [first, second]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=OUTPUT / "wave3_b_credit_stress.json")
    parser.add_argument("--output", type=Path, default=OUTPUT)
    args = parser.parse_args()
    for path in draw(load(args.input), args.output):
        print(path)


if __name__ == "__main__":
    main()

"""Render the native Rust crisis audit; no fabricated economic trajectories."""
import argparse
import json
from pathlib import Path
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

KINDS = ["Famine", "GeneralStrike", "BankingPanic", "IndustrialMonopoly",
         "TechFirstBreakthrough", "RevolutionaryUpheaval"]
LABELS = ["Famine", "General strike", "Banking panic", "Industrial monopoly",
          "Technology first", "Revolution"]
BLUE, RED, GREEN = "#245e88", "#c34f50", "#27846b"


def render(source, output):
    data = json.loads(source.read_text())
    rows, events, warm = data["rows"], data["occurrences"], data["warmup_days"]
    assert len(rows) == 180 and all(r["ledger_gap"] == 0 for r in rows)
    days = np.array([r["day"] for r in rows])
    timing = {t["kind"]: t for t in data["timing"]}
    output.mkdir(parents=True, exist_ok=True)
    plt.rcParams.update({"font.family": "DejaVu Sans", "font.size": 10,
        "axes.spines.top": False, "axes.spines.right": False,
        "figure.facecolor": "#fafbfc", "savefig.facecolor": "#fafbfc",
        "text.color": "#263849", "axes.titleweight": "bold"})
    selected = {}
    for kind in [KINDS[0], KINDS[1], KINDS[2], KINDS[4]]:
        candidates = [e for e in events if e["signal"]["kind"] == kind
                      and e["opened_day"] > warm and e["resolved_day"] is not None]
        for event in candidates:
            if kind == KINDS[4] or all(any(s["kind"] == kind and
                    s["scope"] == event["signal"]["scope"] for s in r["signals"])
                    for r in rows if r["day"] >= 10):
                selected[kind] = event
                break
        if kind not in selected:
            raise ValueError(f"Missing completed native scenario: {kind}")

    def series(kind, field):
        scope = selected[kind]["signal"]["scope"]
        return np.array([next((s["indicators"][field] for s in r["signals"]
             if s["kind"] == kind and s["scope"] == scope), np.nan) for r in rows])

    def shade(ax, kind):
        for e in events:
            if e["signal"]["kind"] != kind or e["signal"]["scope"] != selected[kind]["signal"]["scope"]:
                continue
            start, end = e["opened_day"] - warm, (e["resolved_day"] or 210) - warm
            ax.axvspan(start, end, color=RED, alpha=.12, lw=0)
            ax.axvline(start, color=RED, alpha=.6, lw=.7)
            if e.get("choice"):
                ax.axvline(e["choice"]["day"] - warm, color=GREEN, ls=":", lw=1.2)
        ax.grid(axis="y", alpha=.18)
        ax.set_xlim(1, 180)

    specs = [
        ("Famine", "stock_days", 1, "Food inventory / daily ration", "days", 2, 4),
        ("Famine", "price_bp", .01, "Staple price / opening baseline", "%", 135, 120),
        ("Famine", "nutrition_bp", .01, "Actual nutrition / full ration (alternative to 4-day stock recovery)", "%", None, 95),
        ("GeneralStrike", "unrest_bp", .01, "Industrial district unrest", "%", 60, 35),
        ("GeneralStrike", "real_wage_bp", .01, "Worker income / survival basket", "%", 90, 105),
        ("BankingPanic", "reserve_cover_bp", .01, "Bank cash / reserves and withdrawal commitments", "%", 100, 125),
        ("BankingPanic", "npl_bp", .01, "Non-performing / outstanding principal", "%", 20, 10)]
    fig, axes = plt.subplots(8, 1, figsize=(14, 18), sharex=True)
    for ax, (kind, field, scale, title, unit, entry, recovery) in zip(axes, specs):
        values = series(kind, field) * scale
        ax.plot(days, values, color=BLUE, lw=1.7, label="Native reading")
        if entry is not None:
            ax.axhline(entry, color=RED, ls="--", lw=1, label=f"Entry: {entry:g}")
        ax.axhline(recovery, color=GREEN, ls="--", lw=1, label=f"Recovery: {recovery:g}")
        ax.set_title(title, loc="left", fontsize=11)
        ax.set_ylabel(unit)
        if field in ["reserve_cover_bp", "real_wage_bp"] and np.nanmax(values) > 1000:
            ax.set_yscale("symlog", linthresh=150)
            ax.set_ylim(bottom=0)
        ax.legend(frameon=False, fontsize=8, ncol=3, loc="upper right")
        shade(ax, kind)
    ax, event = axes[-1], selected["TechFirstBreakthrough"]
    active = [event["opened_day"] <= r["world_day"] < event["resolved_day"] for r in rows]
    # The government may start another topic after this milestone. Keep the
    # completed discovery at 100%, using its recorded native completion date.
    completion = [100 if r["world_day"] >= event["opened_day"]
                  else r["research_elapsed"] / 180 * 100 for r in rows]
    ax.plot(days, completion, color=BLUE,
            label="Research completion (%)")
    ax.step(days, np.array(active) * 100, color="#d08a2e", where="post",
            label="30-day +5% industry bonus (on = 100)")
    ax.axhline(100, color=RED, ls="--", lw=1, label="First completion")
    shade(ax, "TechFirstBreakthrough")
    ax.set_ylim(-5, 115)
    ax.set_title("Global first: Mendelian breeding | one bulletin, two co-discoverers", loc="left", fontsize=11)
    ax.set_xlabel("Observed day (after 30 native warm-up days)")
    ax.legend(frameon=False, fontsize=8, loc="lower right", ncol=2)
    fig.suptitle("WWO 6-A  |  Native dynamic-crisis timeline", x=.075, ha="left", fontsize=20, weight="bold")
    fig.text(.075, .957, "180 days · Berlin / Tokyo / New York · native save + reload every 30 days", fontsize=11)
    fig.text(.075, .018, "Red shading: active crisis. Green dotted line: policy. Dashed lines: entry / recovery thresholds.\n"
        "External supply interruption: days 15–54. Bank run uses funded deposits; rescue transfers existing treasury cash.\n"
        "Tracks select one resolved jurisdiction per crisis; companion audit covers all observed jurisdictions.", fontsize=9)
    fig.subplots_adjust(left=.075, right=.97, top=.925, bottom=.085, hspace=.45)
    timeline = output / "wave6_a_dynamic_crises_timeline.png"
    fig.savefig(timeline, dpi=300)
    plt.close(fig)

    raw = np.array([[next(c["raw"] for c in r["counts"] if c["kind"] == k) for r in rows] for k in KINDS])
    actual = np.array([[next(c["triggered"] for c in r["counts"] if c["kind"] == k) for r in rows] for k in KINDS])
    previous, violations = {}, []
    for e in events:
        kind = e["signal"]["kind"]
        key = (kind, json.dumps(e["signal"]["scope"], sort_keys=True))
        if key in previous:
            old = previous[key]
            minimum = (old["resolved_day"] or 10**12) + timing[kind]["cooldown_days"] + timing[kind]["entry_days"] - 1
            if e["opened_day"] < minimum or kind == "TechFirstBreakthrough":
                violations.append(e["id"])
        previous[key] = e
    assert not violations, violations
    fig = plt.figure(figsize=(15, 15))
    grid = fig.add_gridspec(5, 2, height_ratios=[1.2, 1, 1, 1, .9], hspace=.5, wspace=.22)
    ax, x = fig.add_subplot(grid[0, :]), np.arange(6)
    ax.bar(x-.19, raw.sum(axis=1), .38, color="#d5a580", label="Threshold-only (same native trajectory)")
    ax.bar(x+.19, actual.sum(axis=1), .38, color=BLUE, label="Persistence + hysteresis + cooldown")
    for i in range(6):
        for dx, value in [(-.19, int(raw[i].sum())), (.19, int(actual[i].sum()))]:
            ax.text(i+dx, value+.1, str(value), ha="center", va="bottom", fontsize=9)
    ax.set_yscale("symlog", linthresh=2)
    ax.set_xticks(x, LABELS)
    ax.set_ylabel("Notifications / 180 days")
    ax.set_title("Trigger-condition distribution across six crisis types", loc="left", fontsize=12)
    ax.legend(frameon=False, fontsize=9, loc="upper right")
    ax.grid(axis="y", alpha=.15)
    for i, label in enumerate(LABELS):
        ax = fig.add_subplot(grid[1+i//2, i%2])
        ax.fill_between(days, raw[i], color="#e8c6a9", step="mid", label="Threshold-only")
        ax.vlines(days, 0, actual[i], color=BLUE, lw=1.4, label="Actual new crises")
        ax.set_title(f"{label}  |  qualifying days: {np.count_nonzero(raw[i])}/180", loc="left", fontsize=11)
        ax.set_xlim(1, 180)
        ax.set_ylim(0, max(1, raw[i].max(), actual[i].max()) * 1.12)
        ax.set_ylabel("Daily notifications")
        ax.grid(axis="y", alpha=.15)
        ax.legend(frameon=False, fontsize=8, loc="upper right")
    ax = fig.add_subplot(grid[4, :])
    ax.axis("off")
    cells = [[LABELS[i], timing[k]["entry_days"],
              "30 (bonus ends)" if k == "TechFirstBreakthrough" else timing[k]["recovery_days"],
              "Once globally" if k == "TechFirstBreakthrough" else timing[k]["cooldown_days"],
              int(actual[i].sum())] for i, k in enumerate(KINDS)]
    table = ax.table(cellText=cells, colLabels=["Type", "Entry days", "Recovery days", "Cooldown after recovery", "Native events"],
        cellLoc="center", loc="center", colWidths=[.25,.15,.15,.28,.17])
    table.auto_set_font_size(False)
    table.set_fontsize(9)
    table.scale(1, 1.5)
    for (r, c), cell in table.get_celld().items():
        cell.set_edgecolor("#e0e6eb")
        cell.set_facecolor("#eaf0f5" if r == 0 else "white")
    fig.suptitle("WWO 6-A  |  Trigger and cooldown audit", x=.07, ha="left", fontsize=20, weight="bold")
    fig.text(.07, .952, f"{int(raw.sum()):,} threshold-only notices → {int(actual.sum()):,} actual new crises  |  "
        "0 duplicate / cooldown violations  |  180/180 cash balances conserved", fontsize=11)
    fig.text(.07, .015, "Counterfactual = re-sampling the SAME native trajectory without notification state; not a second economic simulation.\n"
        "Technology raw count = post-opening completed technologies. Zero means this native scenario did not activate that type.\n"
        "The technology bonus lasts 30 days; its bulletin never repeats. Threshold and timing parameters are simulation assumptions.", fontsize=9)
    fig.subplots_adjust(left=.07, right=.97, top=.915, bottom=.085)
    audit = output / "wave6_a_crisis_trigger_and_cooldown_audit.png"
    fig.savefig(audit, dpi=300)
    plt.close(fig)
    print(json.dumps({"images":[str(timeline),str(audit)], "threshold_only":int(raw.sum()),
        "actual_new_crises":int(actual.sum()), "cooldown_violations":violations}))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--input", type=Path, required=True)
    p.add_argument("--output", type=Path, default=Path("local-artifacts/world-data-audit/wave6"))
    a = p.parse_args()
    render(a.input, a.output)

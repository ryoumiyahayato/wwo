"""Plot the metrics exported by character_actions_180_day_lifecycle_exports_real_metrics.

Run with WWO_WAVE4_EXPORT=<absolute output dir> cargo test ... character_actions_180_day...
Then python tools/world_data/plot_wave4_a.py [output dir]. Requires matplotlib and numpy.
The figures contain game simulation results and declared balance assumptions, not historical estimates.
"""
import json
import sys
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
from matplotlib.patches import Patch

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "local-artifacts/world-data-audit/wave4"
data = json.loads((OUT / "wave4_a_metrics.json").read_text(encoding="utf-8"))
plt.rcParams.update({"font.family": "DejaVu Sans", "font.size": 11, "axes.spines.top": False,
                     "axes.spines.right": False, "axes.titleweight": "bold", "figure.facecolor": "#f7f9fc",
                     "axes.facecolor": "white", "savefig.facecolor": "#f7f9fc"})
colors = ["#566174", "#427ac3", "#d6a328", "#d44a58", "#8265b0"]
rows = data["series"]
days = np.array([r["day"] for r in rows])
fig, axes = plt.subplots(4, 1, figsize=(15, 13), gridspec_kw={"height_ratios": [1.2, 1.2, 0.9, 0.85]})
fig.suptitle("WWO Wave 4-A | From local member to organization leader", x=.075, y=.978, ha="left", fontsize=23, weight="bold")
fig.text(.075, .947, "Paris worker, age 20, poor family · 180 simulated days · Two named actors · Native-save continuation on days 45 and 90", color="#536072")
axes[0].plot(days, [r["influence"] / 100 for r in rows], label="Personal influence / 100", color="#d44a58", lw=2.4)
axes[0].plot(days, [r["control"] / 100 for r in rows], label="Organization control (%)", color="#367da6", lw=2.4)
axes[0].plot(days, [r["reputation"] / 100 for r in rows], label="Reputation / 100", color="#c89b30", lw=1.8)
leader_days = [r["day"] for r in rows if r["leader"]]
if leader_days:
    axes[0].axvline(leader_days[0], color="#26394f", ls="--", lw=1)
    axes[0].annotate(f"Leadership secured: day {leader_days[0]}", (leader_days[0], 96), xytext=(6, 0), textcoords="offset points", va="top", fontsize=10)
axes[0].set(title="Influence, control and reputation", ylim=(0, 104), ylabel="Index / percent")
axes[0].legend(loc="lower right", ncols=3, fontsize=9)
ideologies = np.array([r["ideologies"] for r in rows]) / 100
for i, label in enumerate(["Conservative", "Liberal", "Nationalist", "Socialist", "Militarist"]):
    axes[1].plot(days, ideologies[:, i], label=label, color=colors[i], lw=2)
axes[1].set(title="District ideology changes through paid newspaper issues (10 kg paper / issue)", ylabel="Share (%)")
axes[1].legend(ncols=5, fontsize=9, loc="upper right")
axes[1].text(.01, .13, "Every daily sample sums to exactly 10,000 bps", transform=axes[1].transAxes, color="#536072", fontsize=10)
action_colors = {"join": "#4d8fbe", "train": "#9b91b8", "found_press": "#dca649", "organize": "#4a9c8b", "campaign": "#c95162", "lobby": "#7b91a1"}
actors = [data["actor"], data["npc"]]
for action in data["actions"]:
    if action["actor"] not in actors:
        continue
    y = actors.index(action["actor"])
    kind = action["order"]["action"]
    start = action["start_minute"] / 1440
    end = action["completed_minute"] or action["end_minute"]
    width = end / 1440 - start
    axes[2].broken_barh([(start, width)], (y - .28, .56), facecolor=action_colors.get(kind, "#aaa"),
                        edgecolor="#fff", linewidth=.5, hatch="///" if action["outcome"] == "failed" else None)
axes[2].set(yticks=[0, 1], yticklabels=["Paris worker\nCGT", "London NPC\nTUC"], ylim=(-.65, 1.65), title="Action commitments and outcomes")
axes[2].legend(handles=[Patch(facecolor=c, label=k.replace("_", " ").title()) for k, c in action_colors.items()] + [Patch(facecolor="white", hatch="///", label="Failed attempt")],
               loc="lower center", bbox_to_anchor=(.5, -.42), ncols=7, fontsize=9)
axes[3].plot(days, [r["cash"] for r in rows], color="#367da6", lw=2, label="Personal cash")
axes[3].set(title="Resource consequences", ylabel="Minor currency units", xlabel="Days since 1900-01-01")
risk = axes[3].twinx()
risk.plot(days, [r["exposure"] / 100 for r in rows], color="#c95162", lw=1.5)
risk.set(ylabel="Exposure (%)", ylim=(0, 100))
axes[3].text(.40, .84, "Blue: available personal cash balance · Red: exposure", transform=axes[3].transAxes, fontsize=9, color="#536072")
for ax in axes:
    ax.set_xlim(0, 180)
    ax.set_xticks(np.arange(0, 181, 30))
    ax.grid(axis="y", alpha=.17)
    for t in (45, 90): ax.axvline(t, color="#9daabb", ls=":", lw=.8, alpha=.6)
fig.text(.075, .015, "Source: end-to-end backend simulation. No injected money, paper, traits or successful outcomes. Parameters are gameplay assumptions.", fontsize=9, color="#536072")
fig.subplots_adjust(top=.915, bottom=.065, left=.075, right=.92, hspace=.55)
fig.savefig(OUT / "wave4_a_character_action_lifecycle.png", dpi=280)
plt.close(fig)

matrix = data["trait_matrix"]
labels = [m["trait"].replace("_", " ").title() for m in matrix]
fig, axes = plt.subplots(2, 2, figsize=(15, 10))
fig.suptitle("WWO Wave 4-A | Character traits × active actions", x=.08, y=.98, ha="left", fontsize=23, weight="bold")
fig.text(.08, .94, "Single-trait modifiers · Percentage points for success; percent reductions for costs, time and exposure", fontsize=11, color="#536072")
for ax, field, title, cmap in zip(axes.flat,
    ["success_bonus_bps", "exposure_reduction_bps", "time_reduction_bps", "cost_reduction_bps"],
    ["Success chance bonus (pp)", "Exposure cost reduction (%)", "Action time reduction (%)", "Action fee reduction (%)"],
    ["Blues", "YlGn", "Purples", "Oranges"]):
    values = np.array([[e[field] / 100 for e in m["effects"]] for m in matrix])
    im = ax.imshow(values, cmap=cmap, vmin=0, vmax=max(values.max(), 1), aspect="auto")
    ax.set(xticks=range(4), xticklabels=["Business", "Infiltration", "Campaign", "Press"], yticks=range(6), yticklabels=labels, title=title)
    for (i, j), v in np.ndenumerate(values):
        ax.text(j, i, f"{v:g}", ha="center", va="center", color="white" if v > values.max() * .65 else "#27394d", weight="bold")
    fig.colorbar(im, ax=ax, shrink=.8, pad=.025)
fig.text(.08, .02, "Capital contributions and paper quantities are never discounted. Combined reductions cap at 75%; final success chance ranges from 5% to 98%.", fontsize=10, color="#536072")
fig.subplots_adjust(top=.88, bottom=.09, left=.14, right=.96, hspace=.35, wspace=.55)
fig.savefig(OUT / "wave4_a_traits_and_action_matrix.png", dpi=280)
plt.close(fig)
print(OUT / "wave4_a_character_action_lifecycle.png")
print(OUT / "wave4_a_traits_and_action_matrix.png")

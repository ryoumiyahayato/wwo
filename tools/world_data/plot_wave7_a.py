"""Render the two Wave 7 acceptance figures from the native Rust decision journal."""
import argparse
from collections import Counter
import json
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.ticker import MaxNLocator, FuncFormatter

parser = argparse.ArgumentParser()
parser.add_argument("--directory", type=Path, default=Path("local-artifacts/world-data-audit/wave7"))
root = parser.parse_args().directory
data = json.loads((root / "wave7_a_ai_decisions.json").read_text(encoding="utf-8"))
days, events = data["days"], data["events"]
names = {"german_empire": "Germany", "empire_of_japan": "Japan", "united_states_1900": "United States",
         "swiss_confederation": "Switzerland", "british_isles_1900": "Britain"}
colors = ["#19725c", "#c4692c", "#33628a", "#85518b"]
countries = list(dict.fromkeys(d["unit"] for d in days))
series = {c: [r for r in days if r["unit"] == c] for c in countries}
assert all([r["day"] for r in s] == list(range(1, 366)) for s in series.values())
plt.rcParams.update({"font.size": 10, "axes.spines.top": False, "axes.spines.right": False,
                     "axes.grid": True, "grid.alpha": .15, "figure.facecolor": "#faf9f5", "axes.facecolor": "#faf9f5"})

def lines(ax, field, title, scale=1):
    for c, color in zip(countries, colors):
        ax.plot([r["day"] for r in series[c]], [r[field] / scale for r in series[c]],
                label=names[c], color=color, lw=1.5)
    ax.set(title=title, xlabel="Simulation day", xlim=(1,365))
    ax.legend(frameon=False, fontsize=8, ncol=2)

def save(fig, name, foot):
    fig.text(.065, .024, foot, fontsize=9, color="#41514c")
    fig.subplots_adjust(left=.08, right=.97, bottom=.12, top=.85, wspace=.27, hspace=.53)
    fig.savefig(root / name, dpi=220)
    plt.close(fig)

fig, axes = plt.subplots(2, 2, figsize=(13, 8))
fig.suptitle("Enterprise investment and public finance", x=.06, y=.965, ha="left", fontsize=22)
parcels = [e for e in events if e["kind"] == "parcel"]
ax=axes[0,0]
ax.set(title="Price-gap hit rate by construction order", ylim=(0,110), ylabel="Share of funded starts (%)")
for kind, label, color, style in [("new_factory", "New factory", colors[1], "--"),
                                  ("expansion", "Home-site expansion", colors[0], "-")]:
    orders = [e for e in parcels if e["construction_kind"] == kind]
    if not orders:
        ax.plot([], [], color=color, ls=style, label=f"{label} · no starts")
        continue
    daily = sorted({e["day"] for e in orders})
    rates = [100 * sum(e["hit"] for e in orders if e["day"] <= d) /
             sum(e["day"] <= d for e in orders) for d in daily]
    hits = sum(e["hit"] for e in orders)
    ax.step(daily + [365], rates + [rates[-1]], where="post", color=color, ls=style,
            lw=2, label=f"{label} · {hits}/{len(orders)}")
    ax.scatter(daily, rates, color=color, s=22, zorder=3)
ax.legend(frameon=False, fontsize=8, loc="lower right")
ax.set(xlim=(1,365),xlabel="Simulation day")
cap=[e for e in events if e["kind"]=="capacity"]
counts=Counter((e["unit"], bool(e["bank"])) for e in cap)
units=sorted({e["unit"] for e in cap})
ax=axes[0,1]; ax.set_title("Installed machinery · source of funds")
if units:
    ax.barh(range(len(units)),[counts[c,False] for c in units],label="Retained cash",color=colors[2])
    ax.barh(range(len(units)),[counts[c,True] for c in units],left=[counts[c,False] for c in units],label="Bank loan",color=colors[1])
    ax.set_yticks(range(len(units)),[names.get(c,c.replace("_"," ")) for c in units],fontsize=8)
    ax.legend(frameon=False,fontsize=8)
else: ax.text(.5,.48,"No machinery purchases",ha="center",transform=ax.transAxes)
ax.set_xlabel("Settled installations");ax.xaxis.set_major_locator(MaxNLocator(integer=True))
lines(axes[1,0],"treasury","Available treasury · centimes")
axes[1,0].set_yscale("symlog", linthresh=1000)
axes[1,0].set_ylim(bottom=0)
axes[1,0].set_yticks([0, 1000, 10000, 100000])
axes[1,0].yaxis.set_major_formatter(FuncFormatter(lambda x, _: f"{x:,.0f}"))
lines(axes[1,1],"tax","Domestic assessment rate · basis points")
save(fig,"wave7_a_ai_economic_rationality.png",
     "Hit = at least one listed good had a shortage and a local quote at or above its domestic benchmark.   |   Loan counts use settled equipment invoices.")

fig,axes=plt.subplots(2,2,figsize=(13,8))
fig.suptitle("Government decisions under unrest and war fatigue", x=.06,y=.965,ha="left",fontsize=22)
ax=axes[0,0]
actions=["reform","relief","police","peace"]
labels=["Ratified reform","Grain relief / tax cut","Public order","Truce / peace"]
for j,(c,color) in enumerate(zip(countries,colors)):
    shares = series[c][0]["ideology_bp"]
    ideologies = ["conservative", "liberal", "nationalist", "socialist", "militarist"]
    dominant = ideologies[max(range(len(shares)), key=shares.__getitem__)] if shares else "unobserved"
    values=[sum(e["unit"]==c and (e["kind"]==a or a=="relief" and e["kind"]=="tax" and
           e["to"]["domestic_bp"]<e["from"]["domestic_bp"]) for e in events) for a in actions]
    ax.bar([i+(j-1.5)*.18 for i in range(4)],values,width=.18,color=color,label=f"{names[c]} · {dominant}")
ax.set_xticks(range(4),labels,fontsize=8);ax.set(title="Executed decisions by government", ylabel="Orders")
ax.yaxis.set_major_locator(MaxNLocator(integer=True))
ax.margins(y=.32)
ax.legend(frameon=False,fontsize=8,ncol=2)
lines(axes[0,1],"fatigue","National war fatigue · basis points")
lines(axes[1,0],"unrest","Observed district unrest · basis points")
ax=axes[1,1]
for j,c in enumerate(countries):
    subset=series[c]
    evt=[e for e in events if e.get("unit")==c and e["kind"] in actions and e["day"]<=358]
    pairs=[(subset[max(0,e["day"]-2)]["unrest"],subset[e["day"]+6]["unrest"]) for e in evt]
    if pairs:
        diffs=[b-a for a,b in pairs]; ax.scatter([j]*len(diffs),diffs,color=colors[j],s=24,alpha=.6)
    ax.annotate(f"n={len(pairs)}",(j,.02),xycoords=("data","axes fraction"),ha="center",fontsize=8)
ax.axhline(0,color="#555",lw=.8);ax.set_xticks(range(4),[names[c] for c in countries],fontsize=8)
ax.set_xlim(-.5,3.5);ax.set_title("Observed 7-day change after an intervention");ax.set_ylabel("Unrest change (bp)")
save(fig,"wave7_a_ai_unrest_and_war_decisions.png",
     "Unrest is the observed district value. Multiple policies and market changes can overlap. Proposed amendments are excluded from ratified reforms.")

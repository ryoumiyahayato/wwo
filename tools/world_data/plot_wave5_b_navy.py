#!/usr/bin/env python3
"""Render the native Rust naval campaign export; never synthesize its series."""
import argparse
import json
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.collections import LineCollection
from matplotlib.patches import Patch
import numpy as np


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path,
                        default=Path("local-artifacts/world-data-audit/wave5"))
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    out = args.directory
    campaign = json.loads((out / "wave5_b_naval_campaign.json").read_text(encoding="utf-8"))
    rows = campaign["rows"]
    assert campaign["schema"] == "wwo-wave5-b-native-120-days-v1"
    assert [r["day"] for r in rows] == list(range(1, 121))
    opening = json.loads((root / "data/world_map/historical/navies_1900.json").read_text(encoding="utf-8"))
    geometry = json.loads((root / "data/world_map/shipping_geometry.json").read_text(encoding="utf-8"))
    coasts = json.loads((root / "data/world_map/world_coastlines.json").read_text(encoding="utf-8"))
    plt.rcParams.update({"font.family": "DejaVu Sans", "font.size": 11,
                         "axes.spines.top": False, "axes.spines.right": False,
                         "axes.axisbelow": True, "savefig.dpi": 280,
                         "axes.titleweight": "bold"})
    navy, teal, red, gold = "#234a7c", "#007f82", "#bd3c4b", "#c78b25"
    bg, ink, muted = "#f5f7fa", "#183047", "#62748a"
    names = {"british_isles_1900": "Britain", "country_fra": "France",
             "german_empire": "Germany", "united_states_1900": "United States",
             "russian_empire": "Russia", "empire_of_japan": "Japan",
             "kingdom_of_italy": "Italy", "austria_hungary": "Austria-Hungary",
             "kingdom_of_spain": "Spain", "ottoman_empire": "Ottoman Empire"}
    totals = {}
    for f in campaign["opening_fleets"]:
        owner = f["government"].removeprefix("organization:gov_")
        t = totals.setdefault(owner, np.zeros(2))
        ships = f["ships"]
        t[0] += sum(ships[k] * q for k, q in
                    [("battleships", 12000), ("cruisers", 4000), ("escorts", 500), ("transports", 3000)]) / 1000
        t[1] += sum(ships[k] * q for k, q in [("battleships", 100), ("cruisers", 35), ("escorts", 8)])
    owners = sorted(totals, key=lambda x: totals[x][0])
    fig, (bars, world) = plt.subplots(1, 2, figsize=(21, 10),
                                    gridspec_kw={"width_ratios": [1, 1.8]}, facecolor=bg)
    fig.subplots_adjust(left=.075, right=.98, top=.83, bottom=.20, wspace=.21)
    fig.suptitle("WWO / WAVE 5-B     Naval power & strategic passages", x=.055, y=.96,
                 ha="left", fontsize=26, weight="bold", color=ink)
    fig.text(.055, .903, "1900 opening: 18 independent fleets across 10 powers • registered ports and route IDs", color=muted, fontsize=13)
    y = np.arange(len(owners))
    bars.barh(y, [totals[x][0] for x in owners], color=[navy if x == "british_isles_1900" else "#97b2cc" for x in owners], height=.62)
    bars.set_yticks(y, [names.get(x, x) for x in owners])
    bars.set_xlabel("Model displacement (thousand tonnes)")
    bars.grid(axis="x", alpha=.14)
    power = bars.twiny()
    power.scatter([totals[x][1] for x in owners], y, color=gold, s=42, zorder=4)
    power.set_xlim(0, max(v[1] for v in totals.values()) * 1.15)
    power.set_xlabel("Combat weight (points)   ●", color=gold, labelpad=10)
    power.tick_params(axis="x", colors=gold)
    bars.set_xlim(0, max(v[0] for v in totals.values()) * 1.15)
    world.set_facecolor("#e9f0f6")
    for feature in coasts["features"]:
        for polygon in feature.get("polygons", []):
            pts = np.array(polygon["outer"])
            if len(pts) > 2:
                world.fill(pts[:, 0], pts[:, 1], facecolor="#d5dce3", edgecolor="#aebbc7", linewidth=.25, zorder=1)
    segments = []
    for route in geometry:
        pts = np.array(route["points"])
        for a, b in zip(pts[:-1], pts[1:]):
            # Do not draw trans-Pacific services across the entire Eurasian map.
            if abs(a[0] - b[0]) < 180:
                segments.append([a, b])
            else:
                adjusted = b.copy(); adjusted[0] += 360 if b[0] < a[0] else -360
                edge = 180 if adjusted[0] > a[0] else -180
                lat = a[1] + (adjusted[1] - a[1]) * (edge - a[0]) / (adjusted[0] - a[0])
                segments.extend([[a, [edge, lat]], [[-edge, lat], b]])
    world.add_collection(LineCollection(segments, colors="#718fa7", linewidths=.75, alpha=.42, zorder=2))
    cape = next(x for x in geometry if x["service"] == "shipping_cape_bombay")
    pts = np.array(cape["points"])
    world.plot(pts[:, 0], pts[:, 1], color=teal, linewidth=2.5, zorder=3)
    labels = {"channel": ("Channel", -37, 70), "north_atlantic": ("Atlantic approaches", -92, 52), "north_sea": ("North Sea", 7, 73), "gibraltar": ("Gibraltar", -45, 29),
              "suez": ("Suez", 37, 16), "bosporus": ("Turkish straits", 39, 57),
              "malacca": ("Malacca", 94, -13), "tsushima": ("Tsushima", 131, 49),
              "cape_horn": ("Cape Horn", -103, -58), "cape_good_hope": ("Cape of Good Hope", 28, -47),
              "panama": ("Panama: NOT OPEN", -133, -4)}
    for zone in opening["zones"]:
        if zone["id"] not in labels:
            continue
        label, x, y = labels[zone["id"]]
        point = zone["lon_lat"]
        color = red if zone["id"] in ("channel", "north_atlantic", "north_sea", "suez") else muted
        world.scatter(*point, s=38, marker="x" if zone["id"] == "panama" else "D", color=color, zorder=5)
        world.annotate(label, point, xytext=(x, y), fontsize=9, color=color,
                       arrowprops={"arrowstyle": "-", "color": color, "lw": .7}, zorder=6)
    world.set(xlim=(-180, 180), ylim=(-65, 80), xlabel="Longitude", ylabel="Latitude")
    world.set_title("Sea-service graph and chokepoints", loc="left", pad=24)
    world.legend(handles=[Patch(color=red, label="Blockade test zones"), Patch(color=teal, label="Suez bypass via Cape")], loc="lower right", fontsize=9, framealpha=.95)
    fig.text(.055, .105, "Historical hierarchy, explicit game calibration: displacement and ship-class counts are modeled opening stock, not an archival fleet census.", color=muted, fontsize=11)
    fig.text(.055, .070, "Sea-service lines are schematic. Cape bypass is exercised by the routing test; the 120-day campaign contests the Channel. Panama opens in 1914.", color=muted, fontsize=11)
    fig.savefig(out / "wave5_b_1900_naval_power_and_chokepoints.png", facecolor=bg)
    plt.close(fig)

    days = np.array([r["day"] for r in rows])
    series = lambda k: np.array([r[k] for r in rows])
    fig, axes = plt.subplots(4, 1, figsize=(19, 14), sharex=True, facecolor=bg,
                             gridspec_kw={"height_ratios": [1, 1, 1, 1.1]})
    fig.subplots_adjust(left=.09, right=.90, top=.86, bottom=.13, hspace=.24)
    fig.suptitle("WWO / WAVE 5-B     Blockade → sea control → landing", x=.06, y=.965,
                 ha="left", fontsize=26, weight="bold", color=ink)
    fig.text(.06, .919, "120 native simulation days • actual freight, prices, supply, naval damage and land-battle outcomes", color=muted, fontsize=13)
    blocked = series("blockade").astype(bool)
    for ax in axes:
        ax.set_facecolor("white"); ax.grid(alpha=.16)
        ax.fill_between(days, 0, 1, where=blocked, transform=ax.get_xaxis_transform(), color=red, alpha=.10, step="mid")
    axes[0].bar(days, series("arriving_cargo_lots"), color=navy, width=.85)
    axes[0].set_ylabel("Sea cargo arrivals\n(lots / day)")
    axes[0].set_title("London-bound consignments delivered by the formal transport system", loc="left", fontsize=12)
    price = series("raw_cotton_price")
    axes[1].plot(days, price, color=red, lw=2.2)
    axes[1].set_ylabel("Raw cotton quote\n(centimes / unit)")
    axes[1].set_title("Scarcity price: local stock, consumption and live access costs", loc="left", fontsize=12)
    axes[2].plot(days, series("morale"), color=teal, lw=2.2, label="Overseas army morale")
    axes[2].set_ylabel("Army morale\n(0–100)"); axes[2].set_ylim(-3, 103)
    cut = np.array([r["supply"] in ("CutOff", "cut_off") for r in rows])
    axes[2].scatter(days[cut], series("morale")[cut], color=red, s=9, label="Supply cut off", zorder=3)
    axes[2].legend(loc="upper right", fontsize=9)
    axes[3].plot(days, series("british_hull") / 100, color=navy, lw=2, label="Royal Home Fleet integrity")
    axes[3].plot(days, series("french_hull") / 100, color=gold, lw=2, label="French Mediterranean Fleet integrity")
    axes[3].set_ylabel("Fleet integrity (%)"); axes[3].set_xlabel("Campaign day"); axes[3].set_ylim(-4, 108)
    axes[3].legend(loc="lower left", fontsize=9)
    for event in campaign["events"]:
        if "First" in event["event"]:
            continue
        day = event["day"]
        for ax in axes: ax.axvline(day, color=muted, alpha=.4, lw=.8, ls="--")
    landing = next(e for e in campaign["events"] if e["event"] == "Marseille beachhead captured")
    axes[3].annotate("Beachhead captured\n(formal land battle)", xy=(landing["day"], 20),
                     xytext=(min(landing["day"] + 10, 100), 31), color=teal, fontsize=11,
                     arrowprops={"arrowstyle": "->", "color": teal}, weight="bold")
    axes[-1].set_xlim(.5, 120.5)
    text = "  |  ".join(f"D{e['day']} {e['event'].split(';')[0]}" for e in campaign["events"] if "First" not in e["event"])
    # Keep the event key readable instead of squeezing labels onto adjacent days.
    labels = text.split("  |  ")
    fig.text(.09, .077, "  •  ".join(labels[:3]), color=muted, fontsize=10)
    fig.text(.09, .051, "  •  ".join(labels[3:]), color=muted, fontsize=10)
    fig.text(.09, .025, "Red shading = effective belligerent blockade. Scenario stocks and decisions are fixtures; all plotted outcomes come from the Rust simulation export.", color=muted, fontsize=10)
    fig.savefig(out / "wave5_b_blockade_and_amphibious_sim.png", facecolor=bg)
    plt.close(fig)


if __name__ == "__main__":
    main()

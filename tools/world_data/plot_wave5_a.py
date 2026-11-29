#!/usr/bin/env python3
"""Plot the Rust wave5 end-to-end exports; never synthesize simulation curves."""
from pathlib import Path
import argparse
import json
import numpy as np
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib import font_manager

parser = argparse.ArgumentParser()
parser.add_argument("--directory", type=Path, default=Path("local-artifacts/world-data-audit/wave5"))
args = parser.parse_args()
root = args.directory
composition = json.loads((root / "composition.json").read_text())
campaign = json.loads((root / "campaign.json").read_text())
rows = campaign["rows"]
assert len(rows) == 180 and [r["day"] for r in rows] == list(range(1, 181))
assert campaign["basis"] == "GENERATED_SIMULATION_ASSUMPTION"
fonts = sorted([f for f in font_manager.findSystemFonts() if "CJK" in f or "cjk" in f],
               key=lambda f: ("SansCJK-Regular" not in f, f))
if fonts:
    font_manager.fontManager.addfont(fonts[0])
    plt.rcParams["font.family"] = font_manager.FontProperties(fname=fonts[0]).get_name()
else:
    plt.rcParams["font.family"] = "DejaVu Sans"
plt.rcParams.update({"font.size": 12, "axes.titleweight": "bold", "axes.spines.top": False,
                     "axes.spines.right": False, "axes.grid": True, "grid.alpha": .17,
                     "axes.axisbelow": True, "savefig.dpi": 260, "axes.unicode_minus": False})
COLORS = ["#275DAD", "#8564B0", "#D88324", "#20978F", "#BC394A"]
day = np.array([r["day"] for r in rows])

def series(key):
    return np.array([r[key] for r in rows])

def decorate(fig, title, subtitle, footer):
    fig.suptitle(title, x=.065, y=.98, ha="left", fontsize=23, weight="bold", color="#18314B")
    fig.text(.065, .938, subtitle, fontsize=12, color="#536678")
    fig.text(.065, .02, footer, fontsize=10, color="#536678")

fig = plt.figure(figsize=(18, 10), facecolor="#F9FAFC")
outer = fig.add_gridspec(1, 2, left=.065, right=.94, top=.855, bottom=.17, wspace=.28, width_ratios=[1, 1.15])
ax = fig.add_subplot(outer[0])
ax.set_facecolor("white")
ax.set_title("A  同等 1,000 人：编制与地形", loc="left", pad=18)
labels = ["纯步兵", "步炮协同", "装甲突击"]
keys = ["Infantry", "Infantry + artillery", "Armor assault"]
terrains = ["Open", "Rough", "Urban"]
x = np.arange(3)
ax2 = ax.twinx()
for i, (name, key) in enumerate(zip(labels, keys)):
    records = [next(r for r in composition if r["composition"] == key and r["terrain"] == t) for t in terrains]
    xx = x + (i - 1) * .24
    ax.bar(xx, [r["firepower_bp"] / 10000 for r in records], .21, color=COLORS[i], label=name)
    ax2.plot(x, [r["mobility_bp"] / 100 for r in records], color=COLORS[i], ls="--", marker="o", lw=1.8)
ax.set_xticks(x, ["平地", "崎岖地形", "城镇 / 攻坚"])
ax.set_ylabel("火力系数（纯步兵平地 = 1）")
ax2.set_ylabel("行军效率（纯步兵平地 = 100）", color="#536678")
ax2.set_ylim(0, 150)
ax2.grid(False)
ax.set_ylim(0, max(r["firepower_bp"] for r in composition) / 10000 * 1.3)
ax.legend(loc="upper left", frameon=False)
ax.text(.01, -.14, "柱：火力；虚线：机动。重装备具备铁路支持。\n装甲为 1916 年后满足工业科技条件的对照编制。", transform=ax.transAxes, fontsize=10, color="#536678")
right = outer[1].subgridspec(3, 1, hspace=.35, height_ratios=[1, 1, .85])
b0, b1, b2 = [fig.add_subplot(right[i]) for i in range(3)]
b0.set_title("B  90 天战事：实物库存、采购与缺弹", loc="left", pad=18)
d = day[:90]
b0.plot(d, [r["stocks"]["ammunition"] for r in rows[:90]], color=COLORS[0], lw=2, label="弹药库存")
purchase_axis = b0.twinx()
purchase_axis.fill_between(d, [r["purchases"].get("ammunition", 0) / 1000 for r in rows[:90]], color=COLORS[3], alpha=.25)
purchase_axis.plot([], [], color=COLORS[3], label="弹药采购")
b0.set_ylabel("库存（百万发）")
purchase_axis.set_ylabel("采购（百万发 / 日）", color=COLORS[3]); purchase_axis.grid(False)
b0.legend(loc="upper left", frameon=False); purchase_axis.legend(loc="upper right", frameon=False)
for good, label, color in [("coal", "煤", COLORS[1]), ("coke", "焦炭", COLORS[2]), ("pig_iron", "生铁", COLORS[3])]:
    b1.plot(d, [r["stocks"][good] for r in rows[:90]], label=label, color=color, lw=1.9)
b1.set_yscale("symlog", linthresh=1)
b1.set_ylabel("库存（吨，对称对数）"); b1.legend(ncol=3, frameon=False, loc="upper left")
b2.plot(d, series("readiness_bp")[:90] / 100, color=COLORS[4], lw=2.2, label="实际战备系数")
b2.plot(d, series("ammo_bp")[:90] / 100, color=COLORS[0], ls="--", label="弹药满足率")
b2.plot(d, series("equipment_bp")[:90] / 100, color=COLORS[2], ls=":", label="装备满足率")
b2.set_ylim(-3, 105); b2.set_ylabel("百分比"); b2.set_xlabel("正式世界日")
b2.legend(ncol=3, frameon=False, fontsize=10, loc="upper right")
for axis in [b0,b1,b2]:
    axis.set_xlim(1,90); axis.set_facecolor("white")
decorate(fig, "WWO · 第 5 波 / 5-A   编制与军需", "同一战斗修正模型与正式市场日结算；有限初始库存和财政，无中途免费补给。",
         "来源：composition.json / campaign.json。编制参数和战事情景为明确的游戏假设，并非历史战损预测；地形火力系数与战术命中测试使用同一实现。")
fig.savefig(root / "wave5_a_composition_and_ordnance.png", facecolor=fig.get_facecolor()); plt.close(fig)

fig, axes = plt.subplots(3, 1, figsize=(18, 11.5), sharex=True, gridspec_kw={"height_ratios":[1,1.2,1]}, facecolor="#F9FAFC")
fig.subplots_adjust(left=.065, right=.94, top=.86, bottom=.1, hspace=.27)
a,b,c = axes
for axis in axes:
    axis.set_facecolor("white")
    axis.axvspan(1,90,color="#F2DDD9",alpha=.32)
    axis.axvspan(90,180,color="#DCEEE7",alpha=.30)
    axis.axvline(90,color="#526B78",ls="--",lw=1.4)
    axis.set_xlim(1,180)
a.plot(day,series("strength"),label="现役有效兵力",color=COLORS[0],lw=2)
a.plot(day,series("deaths"),label="累计阵亡",color=COLORS[4],lw=2)
a.plot(day,series("wounded"),label="在册伤员",color=COLORS[2],lw=1.6)
a.set_ylabel("人"); a.set_title("战争损失与和约复员",loc="left",fontsize=14)
a.legend(ncol=3,frameon=False,loc="upper right")
for field,label,color,ls in [("war_exhaustion","国家战争疲惫",COLORS[4],"-"),
                            ("district_exhaustion","征募政区疲惫",COLORS[1],"--"),
                            ("war_unrest","战争引起的动荡增量",COLORS[2],"-"),
                            ("antiwar","厌战倾向",COLORS[3],":")]:
    b.plot(day,series(field)/100,label=label,color=color,ls=ls,lw=2)
b.axhline(30,color="#83919A",ls=":",lw=1)
b.text(3,31,"疲惫超过 30% 开始推高动荡",fontsize=10,color="#6D7478")
b.set_ylabel("百分比 / 百分点"); b.set_ylim(0,105); b.legend(ncol=2,frameon=False,loc="upper right")
c.step(day,series("returned"),where="post",label="累计回流原人口池的退伍人数",color=COLORS[0],lw=2.5)
labor = c.twinx()
labor.plot(day,series("civilian_adults")-series("civilian_adults")[0],label="适龄平民净变化（右轴）",color=COLORS[3],lw=1.8)
labor.set_ylabel("适龄平民净变化（人）",color=COLORS[3]); labor.grid(False)
c.set_ylabel("复员释放的劳动力（人）"); c.set_xlabel("正式世界日（第 90 天和约生效）")
c.set_ylim(0,max(series("returned"))*1.5)
c.legend(frameon=False,loc="upper left"); labor.legend(frameon=False,loc="upper right")
c.annotate(f"和约释放 +{series('returned')[89]:,} 人",xy=(90,series("returned")[89]),
           xytext=(103,max(series("returned"))*1.2),arrowprops={"arrowstyle":"->","color":COLORS[0]},color=COLORS[0])
c.text(.98,.08,"回流只释放服役预留；阵亡者不回流。\n平民净变化另含同期人口与迁移变化。",ha="right",transform=c.transAxes,fontsize=10,color="#536678")
decorate(fig,"WWO · 第 5 波 / 5-A   战争疲惫与复员", "180 天正式时钟推演 · 战时累积 → 动荡与征募抑制 → 和约释放原队列 → 战后疲惫下降",
         "来源：campaign.json。伤亡由正式战术接触结算；采购经 Ledger 付款。第 45 / 95 天原生存档恢复，继续同一推演。")
fig.savefig(root / "wave5_a_exhaustion_and_demobilization.png", facecolor=fig.get_facecolor()); plt.close(fig)
print(root / "wave5_a_composition_and_ordnance.png")
print(root / "wave5_a_exhaustion_and_demobilization.png")

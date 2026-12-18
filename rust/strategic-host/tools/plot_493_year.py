"""Plot p493_formal_year data. Run uv run --with matplotlib plot_493_year.py <WWO_YEAR_DIR>."""
import csv
import sys
from pathlib import Path

import matplotlib as mpl

mpl.use("Agg")
import matplotlib.pyplot as plt
from matplotlib import font_manager, ticker
import numpy as np

INK, DIM, GRID = "#192f46", "#4c6377", "#dae3ea"
TEAL, BLUE, RED, GOLD = "#00786e", "#2854ac", "#b84129", "#b26b03"
PAPER = "#f6f8fa"
COUNTRIES = {
    "british_isles_1900": "英国", "united_states_1900": "美国", "german_empire": "德国",
    "country_fra": "法国", "russian_empire": "俄国", "empire_of_japan": "日本",
    "austria_hungary": "奥匈", "kingdom_of_italy": "意大利", "qing_empire": "清朝",
}


def setup():
    fonts = {f.name for f in font_manager.fontManager.ttflist}
    font = next((f for f in ("Microsoft YaHei", "Noto Sans CJK SC", "SimHei", "PingFang SC")
                 if f in fonts), None)
    if not font:
        raise SystemExit("Install a Simplified Chinese font (Microsoft YaHei or Noto Sans CJK SC).")
    mpl.rcParams.update({
        "font.family": font, "font.size": 11, "text.color": INK, "figure.facecolor": PAPER,
        "axes.titlecolor": INK, "axes.edgecolor": GRID, "axes.labelcolor": DIM,
        "axes.spines.right": False, "axes.spines.top": False, "axes.spines.left": False,
        "axes.axisbelow": True, "axes.unicode_minus": False,
        "xtick.color": DIM, "ytick.color": DIM, "xtick.major.size": 0, "ytick.major.size": 0,
        "lines.linewidth": 2, "legend.frameon": False, "legend.fontsize": 10,
    })


def sheet(title, sub, cols, rows, height):
    fig, axes = plt.subplots(rows, cols, figsize=(16, height))
    fig.subplots_adjust(left=.074, right=.967, top=1-1.75/height, bottom=.92/height,
                        hspace=.55, wspace=.23)
    fig.text(.045, 1-.53/height, title, fontsize=23, weight="bold")
    fig.text(.045, 1-.94/height, sub, fontsize=12, color=DIM)
    fig.text(.966, 1-.50/height, "WWO    /    BUILD 492     •     08af0244",
             fontsize=11, ha="right", color=TEAL, weight="bold")
    for ax in axes.flat:
        ax.set_facecolor(PAPER)
        ax.set_xlim(0, 365)
        ax.set_xticks([0, 60, 120, 180, 240, 300, 365])
        ax.grid(axis="y", color=GRID, lw=.8)
        ax.tick_params(pad=6, labelsize=10)
        ax.yaxis.set_major_locator(ticker.MaxNLocator(5, integer=True))
        ax.yaxis.set_major_formatter(ticker.StrMethodFormatter("{x:,.0f}"))
    return fig, axes.flat


def save(fig, folder, name, note):
    fig.text(.045, .22/fig.get_figheight(), note, color=DIM, fontsize=10)
    for ext in ("png", "svg"):
        fig.savefig(folder / f"{name}.{ext}", dpi=225)
    plt.close(fig)


def heading(ax, title, stat):
    ax.set_title(title, loc="left", pad=14, weight="bold", fontsize=14)
    ax.set_title(stat, loc="right", pad=14, color=TEAL, fontsize=11)


def rolling(ax, days, values, color):
    ax.bar(days[1:], values, color=color, alpha=.28, width=1)
    ax.plot(days[7:], np.convolve(values, np.ones(7)/7, mode="valid"), color=color)
    ax.set_ylim(bottom=0)


def overview(folder, d):
    days, deaths, money = d["day"], d["famine"], d["cash"]
    periods = days[30::30]
    new = np.diff(deaths[::30])
    fig, axes = sheet("英国开局   /   全球经济首年",
                      "331 个市场     ·     每天 96 步     ·     横轴为模拟日，0 为开局     ·     每日转售图中深色线为 7 天均值", 2, 3, 12)
    a, b, c, e, f, g = axes
    heading(a, "饥荒死亡  /  人", f"全年 {deaths[-1]-deaths[0]:,.0f}")
    a.step(days, deaths-deaths[0], where="post", color=RED)
    a.fill_between(days, deaths-deaths[0], step="post", color=RED, alpha=.08)
    a.set_ylim(bottom=0)
    peak = new.argmax()
    heading(b, "每 30 天饥荒死亡  /  万人", f"峰值 D{periods[peak]:.0f}   {new.max():,.0f} 人")
    bars = b.bar(periods, new/10000, color=[RED if i == peak else "#de9883" for i in range(len(new))], width=21)
    b.set_xlim(10, 380)
    b.set_xticks(periods)
    b.bar_label(bars, fmt="%.1f", fontsize=9, padding=3)
    b.set_ylim(0, new.max()/10000*1.17)

    heading(c, "自然套利  /  累计批数", f"已购未售 {d['bought'][-1]-d['sold'][-1]:,.0f}")
    for key, name, color in [("bought", "采购", BLUE), ("sold", "转售", TEAL), ("bulk", "其中大宗", GOLD)]:
        c.step(days, d[key], where="post", color=color, label=f"{name}  {d[key][-1]:,.0f}")
        last = np.flatnonzero(np.diff(d[key]))
        if len(last):
            day = last[-1] + 1
            c.scatter(day, d[key][day], s=26, color=color, zorder=4)
            c.annotate(f"D{day}", (day, d[key][day]), xytext=(6, 5),
                       textcoords="offset points", color=color, fontsize=10)
    c.set_ylim(0, max(d["bought"][-1], 1) * 1.25)
    c.legend(ncol=3, loc="upper left", columnspacing=1.1, handlelength=1.5)
    sold = np.diff(d["sold"])
    heading(e, "每日转售  /  批", f"无转售 {np.count_nonzero(sold == 0)} 天")
    rolling(e, days, sold, TEAL)

    heading(f, "自然技改  /  日末记录", "圆点为数量变化日")
    stages = [("orders", "下单", BLUE), ("delivered", "交齐", GOLD),
              ("started", "开工", RED), ("switched", "切换", TEAL)]
    for y, (key, _, color) in enumerate(stages):
        changes = np.flatnonzero(np.diff(d[key])) + 1
        f.hlines(y, 0, 365, color=GRID, lw=1)
        if changes.size:
            f.hlines(y, changes[0], 365, color=color, lw=2)
            f.scatter(changes, np.full(len(changes), y), color=color, s=40, zorder=3)
            if changes.size < 5:
                for day in changes:
                    f.annotate(f"D{day}", (day, y), xytext=(0, 8), textcoords="offset points",
                               ha="center", color=color, fontsize=10)
    f.set_yticks(range(4), [f"{name}   {d[key][-1]:.0f}" for key, name, _ in stages])
    f.set_ylim(3.55, -.75)
    heading(g, "总现金较开局变化  /  万", f"净变动 {money[-1]-money[0]:+,.0f}")
    g.plot(days[1:], (money[1:]-money[0])/10000, color=BLUE)
    g.set_xlim(1, 365)
    g.set_xticks([1, 60, 120, 180, 240, 300, 365])
    g.yaxis.set_major_formatter(ticker.StrMethodFormatter("{x:,.1f}"))
    save(fig, folder, "economy-365",
         "饥荒每 30 天结算，最后一次在第 360 天。套利按货批去重，标记最后变动日。大宗含小麦、大米、糖、煤、钢和煤油。技改按整单设备交齐和运输合同统计，现金按账本最小单位计。")


def reserves(folder):
    series = {country: [] for country in COUNTRIES}
    with (folder / "reserves.csv").open(encoding="utf-8", newline="") as file:
        for row in csv.DictReader(file):
            key = row["issuer"].removeprefix("organization:gov_")
            if key in series:
                series[key].append(row)
    fig, axes = sheet("主要大国   /   银行券准备金率",
                      "金银准备金率 = 发行库金银合计 ÷ 未偿票面       ·       黄金覆盖率 = 发行库黄金 ÷ 未偿票面       ·       横轴为模拟日", 3, 3, 11)
    for ax, (key, rows) in zip(axes, series.items()):
        if len(rows) != 366:
            raise ValueError(f"Missing daily quotes for {key}")
        days, gold, silver, face = [np.array([int(r[col]) for r in rows])
                                    for col in ("day", "gold", "silver", "outstanding")]
        denom = np.where(face > 0, face, np.nan)
        both = 100 * (gold + silver) / denom
        cover = 100 * gold / denom
        stopped = [int(r["day"]) for r in rows[1:] if r["suspension"] != "None"]
        heading(ax, COUNTRIES[key], f"年内停兑 {len(stopped)} 天")
        for values, color, name in [(both, TEAL, "金银"), (cover, GOLD, "黄金")]:
            ax.plot(days, values, color=color,
                    label=f"{name}  {values[0]:.2f}%  →  {values[-1]:.2f}%")
        ax.axhline(25, color=RED, lw=1, ls="--")
        ax.scatter(stopped, [0]*len(stopped), color=RED, s=5, clip_on=False)
        ax.set_ylim(0, 195)
        ax.set_yticks([0, 25, 50, 75, 100, 125])
        ax.yaxis.set_major_formatter(ticker.PercentFormatter(100, decimals=0))
        ax.legend(loc="upper left", borderaxespad=0, handlelength=1.6, labelspacing=.27)
    save(fig, folder, "reserves-365",
         "图例为开局和年末值，按原始账面比值四舍五入。红虚线为 25% 警戒值，底部红点标记实际停兑日。战争停兑还受本土控制、港口封锁、参战和财政压力影响。")


def diagnostics(folder, d):
    day, elapsed = d["day"], d["elapsed_s"]
    fig, axes = sheet("首年日结   /   现金、库存与耗时",
                      "横轴为模拟日     ·     每日核对发行库、持有人和兑换商     ·     实物库存逐品计算，包含仓储损耗与救济", 2, 2, 8.7)
    a, b, c, e = axes
    diff = d["cash"] - d["authorized"]
    residual = np.diff(d["cash"]) - d["net_issue"][1:]
    heading(a, "现金账差  /  最小单位", f"最大绝对差 {max(abs(diff).max(), abs(residual).max()):,.0f}")
    a.plot(day, diff, color=BLUE, lw=3, label="现金总额 − 授权额")
    a.plot(day[1:], residual, color=GOLD, ls="--", label="日变动 − 凭证净发行")
    a.legend(loc="upper left")
    a.set_ylim(-1, 1)
    a.set_yticks([-1, 0, 1])
    net = d["net_issue"][1:]
    heading(b, "每日净发行  /  最小单位", f"净发行非零 {np.count_nonzero(net)} 天")
    b.bar(day[1:], net, color=np.where(net < 0, RED, BLUE), width=1.5)
    b.set_yscale("symlog", linthresh=10)
    b.yaxis.set_major_formatter(ticker.StrMethodFormatter("{x:,.0f}"))
    b.text(.97, .88, "绝对值超过 10 后使用对数刻度", ha="right", transform=b.transAxes, color=DIM, fontsize=10)
    b.axhline(0, color=DIM, lw=.6)
    err = d["max_error"][1:]
    heading(c, "65 种实物最大残差  /  1e-9", f"峰值 {err.max():.3e}")
    c.plot(day[1:], err * 1e9, color=TEAL, lw=1.25)
    c.set_ylim(bottom=0)
    heading(e, "每日用时  /  秒", f"合计 {elapsed[-1]:,.1f} 秒")
    rolling(e, day, np.diff(elapsed), BLUE)
    e.yaxis.set_major_formatter(ticker.StrMethodFormatter("{x:.1f}"))
    save(fig, folder, "settlement-365",
         "库存容差为每品当日核算规模的 1e-12，规模下限为 1。耗时含每日核算与记录，不含编译和载入，深色线为过去 7 天均值。")


if __name__ == "__main__":
    setup()
    directory = Path(sys.argv[1])
    daily = np.genfromtxt(directory / "daily.csv", names=True, delimiter=",")
    if not np.array_equal(daily["day"], np.arange(366)):
        raise SystemExit("Expected one opening row and 365 consecutive daily closes.")
    overview(directory, daily)
    reserves(directory)
    diagnostics(directory, daily)

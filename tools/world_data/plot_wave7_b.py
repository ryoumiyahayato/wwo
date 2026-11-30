"""Render the two acceptance figures from paired native, complete monthly CSVs."""
import argparse
import csv
from datetime import date, timedelta
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.dates as mdates
import matplotlib.pyplot as plt
import numpy as np

POWERS = dict(british_isles_1900="英国", country_fra="法国", german_empire="德国",
              russian_empire="俄国", qing_empire="清朝", empire_of_japan="日本",
              united_states_1900="美国")
GOODS = dict(wheat="小麦", coal="煤", pig_iron="生铁", cotton_cloth="棉布")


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
    a.plot(dates, series(rows, "population_world") / 1e6, color="black", label="全球")
    a.set_ylabel("全球人口（百万人）")
    for i, (k, label) in enumerate(POWERS.items()):
        right.plot(dates, series(rows, "population_" + k) / 1e6, color=f"C{i}", label=label)
    right.set_ylabel("七国人口（百万人）")
    legend(a, right, 4)
    for k, label in GOODS.items():
        p = series(rows, "price_" + k)
        b.plot(dates, 100 * p / p[0], label=label)
    b.set_ylabel("各市场等权价格指数（1900 年 1 月 = 100）")
    legend(b)
    right = c.twinx()
    for i, (k, label) in enumerate(POWERS.items()):
        cash = series(rows, "cash_" + k)
        debt = series(rows, "bond_debt_" + k)
        c.plot(dates, cash / 1e6, label=label, color=f"C{i}")
        right.plot(dates, 100 * ratio(debt, cash), ls=":", color=f"C{i}")
    c.set_yscale("symlog", linthresh=.001)
    c.set_ylabel("国库现金（百万最小货币单位，对称对数刻度）")
    right.set_ylabel("虚线为未偿债券本金 / 国库现金（%）")
    right.set_ylim(bottom=0)
    if all(not series(rows, "bond_debt_" + k).any() for k in POWERS):
        right.set_ylim(0, 1)
        right.set_yticks([0, .5, 1])
    legend(c, columns=4)
    right = d.twinx()
    if "daily_intercontinental_dispatches" in rows[0]:
        day_dates, daily = [], []
        for start, r in zip(dates, rows[1:]):
            counts = [int(v) for v in r["daily_intercontinental_dispatches"].split("|")]
            if len(counts) != int(r["interval_days"]) or sum(counts) != int(r["intercontinental_dispatches"]):
                raise ValueError("daily freight series does not reconcile to its monthly total")
            daily.extend(counts)
            day_dates.extend(start + timedelta(days=j + 1) for j in range(len(counts)))
        d.plot(day_dates, daily, lw=.48, alpha=.32, label="逐日发运", color="C0")
    d.plot(dates, ratio(series(rows, "intercontinental_dispatches"), series(rows, "interval_days")),
           label="当月日均", color="C0", lw=1.2)
    right.plot(dates, series(rows, "firms_live"), label="存活工厂", color="C1")
    right.plot(dates, ratio(series(rows, "interval_plant_days"), series(rows, "interval_days")),
               ls="--", label="日均有产出工厂", color="C2")
    right.plot(dates, series(rows, "bankruptcies"), label="累计破产案件", color="C3")
    d.set_ylabel("跨洲发运（批 / 日）")
    right.set_ylabel("企业数 / 案件数")
    legend(d, right, 2)
    right = e.twinx()
    loans = series(rows, "loan_principal")
    e.set_yscale("symlog", linthresh=100)
    e.plot(dates, series(rows, "bank_reserves"), label="银行现金准备金", color="C2", ls="--")
    e.plot(dates, loans, label="未偿贷款本金", color="C0")
    right.plot(dates, 100 * ratio(series(rows, "overdue_principal"), loans), label="有未偿本金月份的不良贷款率", color="C3", marker="o", ms=2.8)
    e.set_ylabel("贷款及准备金（最小货币单位，对称对数刻度）")
    right.set_ylabel("逾期本金占比（%，空白月份无未偿本金）")
    valid_npl = 100 * ratio(series(rows, "overdue_principal"), loans)
    observed = valid_npl[np.isfinite(valid_npl)]
    right.set_ylim(0, max(1, observed.max() * 1.08) if observed.size else 1)
    if observed.size and not observed.any():
        right.set_yticks([0, .5, 1])
    if not loans.any():
        e.text(.03, .72, "全期无未偿贷款，不良率无分母", transform=e.transAxes)
    legend(e, right)
    f.plot(dates, series(rows, "unrest_bp") / 100, label="政区动荡度")
    f.plot(dates, series(rows, "war_exhaustion_bp") / 100, label="主权政府战争疲惫度")
    f.set_ylabel("平均值（%）")
    legend(f)
    for ax, title in zip(axes.flat, ["A  人口", "B  大宗商品价格", "C  列强财政",
                                     "D  贸易与企业", "E  民间银行与贷款", "F  动荡与战争疲惫"]):
        ax.set_title(title, loc="left")
        years(ax)
    fig.suptitle("WWO 世界推演  |  1900—1910 年月度宏观指标", fontsize=19)
    fig.savefig(out / "wave7_b_10year_macro_dashboard.png", dpi=185)
    plt.close(fig)


def comparison(out, dates, before, after, *, original_timing):
    def tail_rate(rows):
        last = rows[-12:]
        return sum(int(r["intercontinental_dispatches"]) for r in last) / sum(int(r["interval_days"]) for r in last)

    measures = [
        ("十年人口变化（%）", lambda r: 100 * (float(r[-1]["population_world"]) / float(r[0]["population_world"]) - 1), 1),
        ("末年日均跨洲货批", tail_rate, 2),
        ("有未偿贷款的月末数", lambda r: np.count_nonzero(series(r, "loan_principal")[1:]), 0),
    ]
    # The additional raw replay contains real deaths, manufacturing shifts and
    # shipment durations. Its shared macro fields are reconciled by the audit.
    if all("famine_deaths" in r[0] for r in (before, after)):
        measures.insert(1, ("累计饥荒死亡（百万人）", lambda r: float(r[-1]["famine_deaths"]) / 1e6, 1))
    if all("max_delivery_days" in r[0] for r in (before, after)):
        measures.insert(2, ("终点最长在途计划（日）", lambda r: int(r[-1]["max_delivery_days"]), 0))
    if all("interval_plant_days" in r[0] for r in (before, after)):
        measures.append(("末年日均实际开工厂数", lambda r: sum(int(v["interval_plant_days"]) for v in r[-12:]) / 365, 2))
    else:
        measures.append(("月末实际开工率均值（%）", lambda r: 100 * np.mean(series(r, "plants_operating")[1:] / series(r, "firms_live")[1:]), 1))

    fig = plt.figure(figsize=(17, 9), layout="constrained")
    grid = fig.add_gridspec(2, len(measures), height_ratios=[1, 1.6])
    colors = ["#727f8f", "#087e83"]
    for i, (label, measure, decimals) in enumerate(measures):
        panel = fig.add_subplot(grid[0, i])
        values = [measure(run) for run in (before, after)]
        bars = panel.bar([0, 1], values, color=colors, width=.62)
        panel.bar_label(bars, labels=[f"{v:,.{decimals}f}" for v in values], padding=4)
        panel.axhline(0, linewidth=.7, color="#4b525a")
        panel.set_xticks([0, 1], ["调平前", "调平后"])
        panel.margins(y=.25)
        panel.set_title(label, fontsize=10.5)
    perf = fig.add_subplot(grid[1, :])
    twin = perf.twinx()
    years_ = np.arange(1900, 1910)
    for rows, color, name in [(original_timing, "#727f8f", "调平前"), (after, "#087e83", "调平后")]:
        costs, entities = [], []
        for year in years_:
            group = [r for prev, r in zip(dates, rows[1:]) if prev.year == year]
            costs.append(sum(float(r["step_ms"]) for r in group) / sum(int(r["interval_days"]) for r in group))
            entities.append(int(group[-1]["entities"]))
        perf.plot(years_, costs, marker="o", color=color, label=name + " · 毫秒 / 日")
        twin.plot(years_, entities, ls="--", color=color, label=name + " · 活动实体")
    perf.set_xticks(years_)
    perf.set_ylabel("日结算及校验（毫秒 / 日）")
    twin.set_ylabel("年末活动实体数")
    perf.set_title("逐年日结耗时与活动实体规模", loc="left")
    legend(perf, twin, 2)
    fig.suptitle("WWO 世界推演  |  调平前后与十年性能", fontsize=19)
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
    plt.rcParams.update({"font.family": "sans-serif",
                         "font.sans-serif": ["Noto Sans CJK SC", "Microsoft YaHei", "PingFang SC", "SimHei", "Noto Sans CJK JP", "DejaVu Sans"],
                         "axes.unicode_minus": False, "axes.spines.top": False, "axes.grid": True, "grid.alpha": .18,
                         "axes.axisbelow": True, "axes.titleweight": "bold"})
    dashboard(out, dates, after)
    observations = out / "wave7_b_before_observations.csv"
    original = before
    if observations.exists():
        replay_dates, original = read(observations)
        if replay_dates != dates or any(a["seed"] != b["seed"] or a["population_world"] != b["population_world"]
                                        for a, b in zip(before, original)):
            raise ValueError("raw observations do not match the original baseline")
    comparison(out, dates, original, after, original_timing=before)


if __name__ == "__main__":
    main()

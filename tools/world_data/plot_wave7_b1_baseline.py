#!/usr/bin/env python3
"""Plot and describe the native Wave 7-B1 export, including incomplete/failed runs.

The input is measured Rust state. Diagnostic thresholds below only select report
findings; they neither change gameplay nor constitute a new validation gate.
Requires matplotlib. No network access, synthetic series or interpolation is used.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import json
import math
from pathlib import Path
import textwrap
from typing import Callable

ROOT = Path(__file__).resolve().parents[2]
OUTPUT = ROOT / "local-artifacts/world-data-audit/wave7"
SCHEMA = "wwo_wave7_b1_baseline_v1"
COUNTRIES = {
    "british_isles_1900": ("Britain", "英国"),
    "german_empire": ("Germany", "德国"),
    "country_fra": ("France", "法国"),
    "russian_empire": ("Russia", "俄国"),
    "united_states_1900": ("United States", "美国"),
    "qing_empire": ("Qing", "清"),
    "empire_of_japan": ("Japan", "日本"),
    "swiss_confederation": ("Switzerland", "瑞士"),
}
COLORS = ["#2878b5", "#d97824", "#149b82", "#965ba0", "#c54f58", "#7c873a", "#52648c", "#a9795a"]
PRICES = {"staples": "Staples", "coal": "Coal", "iron_steel": "Iron / steel", "textiles": "Textiles"}


def finite(value) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def number(value, digits=2) -> str:
    if not finite(value):
        return "未观测"
    return f"{value:,.{digits}f}" if digits else f"{value:,.0f}"


def at(row: dict) -> str:
    return f"第 {row['day']} 天（{row['date']}）"


def scope_name(scope: str) -> str:
    return "全球" if scope == "global" else COUNTRIES[scope][1]


def region(row: dict, scope: str) -> dict:
    return row["global"] if scope == "global" else row["countries"][scope]


def load(path: Path) -> dict:
    def reject_nonfinite(value):
        raise ValueError(f"Non-standard JSON numeric literal {value}; expected an annotated null")

    data = json.loads(path.read_text(encoding="utf-8-sig"), parse_constant=reject_nonfinite)
    if data.get("schema") != SCHEMA:
        raise ValueError(f"Expected {SCHEMA}")
    completed = data["completed_days"]
    if not isinstance(completed, int) or not 0 <= completed <= data["requested_days"]:
        raise ValueError("Invalid completed/requested day count")
    samples, daily = data["samples"], data["daily_metrics"]
    if not samples or not daily:
        if not samples and not daily and completed == 0 and data["status"] == "failed" and data.get("error"):
            return data
        raise ValueError("Missing observations without an explicit opening failure")
    # This is input consistency, not a pass/fail assessment of the simulated world.
    # A failed native day is recorded in error; it is never counted as completed.
    days = [row["day"] for row in daily]
    if days != list(range(completed + 1)):
        raise ValueError("Daily observations must cover day 0 through completed_days exactly")
    sample_days = [row["day"] for row in samples]
    if sample_days != sorted(set(sample_days)) or sample_days[0] != 0 or sample_days[-1] != completed:
        raise ValueError("Samples must be ordered, unique, and include the opening and last completed day")
    if data["status"] == "completed" and completed != data["requested_days"]:
        raise ValueError("A partial run cannot be labeled completed")
    for row in daily + samples:
        if set(COUNTRIES) - row["countries"].keys():
            raise ValueError(f"Missing requested country at day {row['day']}")
    return data


@dataclass
class Finding:
    severity: int
    kind: str
    title: str
    scope: str
    first: dict
    peak: dict
    score: float
    evidence: str
    follow_up: str


def episode(rows: list[dict], predicate: Callable[[dict], bool], hold=1):
    """Return the actual onset and confirmation of a consecutive daily episode."""
    start = None
    length = 0
    for row in rows:
        if predicate(row):
            if start is None:
                start = row
            length += 1
            if length >= hold:
                return start, row
        else:
            start, length = None, 0
    return None


def findings(data: dict) -> list[Finding]:
    daily = data["daily_metrics"]
    candidates: list[Finding] = []
    error = data.get("error")
    if error and data["status"] == "failed":
        row = {"day": error["day"], "date": error["date"]}
        candidates.append(Finding(0, "runtime", "原生推演中断", "global", row, row, 1,
            f"阶段 `{error['phase']}`：{error['message']}。最后完整日为 {data['completed_days']}。",
            "先定位失败栈与原生日结；本轮不通过跳过步骤或更改参数继续运行。"))
    gaps = [r for r in daily if r["integrity"]["ledger_difference_centimes"] != 0]
    if gaps:
        worst = max(gaps, key=lambda r: abs(r["integrity"]["ledger_difference_centimes"]))
        candidates.append(Finding(0, "ledger", "正式账本总额与预算不一致", "global", gaps[0], worst,
            abs(worst["integrity"]["ledger_difference_centimes"]),
            f"首日差额 {number(gaps[0]['integrity']['ledger_difference_centimes'], 0)}；"
            f"最大绝对差额日的有符号差额 {number(worst['integrity']['ledger_difference_centimes'], 0)} 分币。",
            "沿实际转账、储备兑现和预算变动定位；不能用平账注资掩盖差额。"))

    if not daily:
        return candidates

    for scope in ("global", *COUNTRIES):
        rows = [{"day": r["day"], "date": r["date"], **region(r, scope)} for r in daily]
        base, last = rows[0], rows[-1]
        active = [r for r in rows if r["day"] > 0]
        population = base["population"]
        baseline_famine = base["famine_deaths_cumulative"]
        famine = [r for r in active if r["famine_deaths_cumulative"] > baseline_famine]
        if famine and population:
            peak = max(famine, key=lambda r: r["famine_deaths_cumulative"])
            deaths = peak["famine_deaths_cumulative"] - baseline_famine
            ratio = deaths / population
            candidates.append(Finding(1 if ratio >= .01 else 2, "famine", "累计饥荒死亡", scope,
                famine[0], peak, ratio,
                f"相对开局新增 {number(deaths, 0)} 人，占开局人口 {ratio:.2%}；"
                f"首个死亡日新增累计 {number(famine[0]['famine_deaths_cumulative'] - baseline_famine, 0)} 人。",
                "联查主食可获得性、人口营养覆盖和既有饥荒死亡计算；死亡记录本身不能证明单一原因。"))

        if population:
            hit = episode(active, lambda r: r["population"] <= population * .95)
            if hit:
                peak = min(active, key=lambda r: r["population"])
                loss = 1 - peak["population"] / population
                candidates.append(Finding(1, "population", "人口较开局减少至少 5%", scope, hit[0], peak, loss,
                    f"开局 {number(population, 0)} 人；最低 {number(peak['population'], 0)} 人（减少 {loss:.2%}）。",
                    "分解出生、自然死亡、饥荒死亡及迁移；不能把全部净减少归因于饥荒。"))

        hit = episode(active, lambda r: finite(r["enterprises"]["operating_rate"])
                      and r["enterprises"]["operating_rate"] <= .2, hold=7)
        if hit:
            observed = [r for r in active if finite(r["enterprises"]["operating_rate"])]
            peak = min(observed, key=lambda r: r["enterprises"]["operating_rate"])
            firms = peak["enterprises"]
            candidates.append(Finding(1, "enterprises", "企业开工率连续 7 天不超过 20%", scope,
                hit[0], peak, 1 - firms["operating_rate"],
                f"{at(hit[1])}确认连续 7 天；最低开工率 {firms['operating_rate']:.2%}，"
                f"当日开工/停产/破产/未观测 = {firms['operating']}/{firms['stopped']}/{firms['bankrupt']}/{firms['unobserved']}。",
                "区分原料、工资现金、需求和破产状态；开工率按实际日结有产出定义，不等于产能利用率。"))

        productive = next((r for r in active if finite(r["total_output_constant_centimes"])
                           and r["total_output_constant_centimes"] > 0), None)
        if productive:
            reference = productive["total_output_constant_centimes"]
            following = [r for r in active if r["day"] > productive["day"]]
            hit = episode(following, lambda r: finite(r["total_output_constant_centimes"])
                          and r["total_output_constant_centimes"] <= reference * .5, hold=7)
            if hit:
                observed = [r for r in following if finite(r["total_output_constant_centimes"])]
                peak = min(observed, key=lambda r: r["total_output_constant_centimes"])
                loss = 1 - peak["total_output_constant_centimes"] / reference
                candidates.append(Finding(1, "output", "固定价格总产出连续 7 天减半", scope, hit[0], peak, loss,
                    f"参考 {at(productive)}的 {number(reference)} 分币/日；"
                    f"最低 {number(peak['total_output_constant_centimes'])}（下降 {loss:.2%}）；"
                    f"{at(hit[1])}确认连续 7 天。",
                    "按商品和生产来源分解产量；采用固定价格总产出排除价格变化造成的名义错觉。"))

        hit = episode(active, lambda r: finite(r["nutrition_mean_bp"]) and r["nutrition_mean_bp"] < 8000, hold=7)
        if hit:
            observed = [r for r in active if finite(r["nutrition_mean_bp"])]
            peak = min(observed, key=lambda r: r["nutrition_mean_bp"])
            ratio = peak["nutrition_mean_bp"] / 10000
            candidates.append(Finding(1 if ratio < .5 else 2, "nutrition", "观测人口平均营养连续 7 天低于 0.8", scope,
                hit[0], peak, 1 - ratio,
                f"最低平均营养 {ratio:.4f}；该日覆盖 {number(peak['nutrition_covered_population'], 0)} 人，"
                f"其中低于 0.8 的人口 {number(peak['undernourished_population'], 0)}；"
                f"{at(hit[1])}确认连续 7 天。",
                "先核对营养统计覆盖范围，再分解当地消费与运输供应；此值不是逐人临床诊断。"))

        opening_cash = base["treasury_cash_centimes"]
        if finite(opening_cash) and opening_cash > 0:
            hit = episode(active, lambda r: finite(r["treasury_cash_centimes"])
                          and r["treasury_cash_centimes"] <= opening_cash * .1, hold=7)
            if hit:
                observed = [r for r in active if finite(r["treasury_cash_centimes"])]
                peak = min(observed, key=lambda r: r["treasury_cash_centimes"])
                loss = 1 - peak["treasury_cash_centimes"] / opening_cash
                candidates.append(Finding(2, "treasury", "国库现金连续 7 天不足开局的 10%", scope, hit[0], peak, loss,
                    f"开局 {number(opening_cash, 0)}；最低 {number(peak['treasury_cash_centimes'], 0)} 分币；"
                    f"同期政府债务 {number(peak['government_debt_centimes'], 0)}；{at(hit[1])}确认连续 7 天。",
                    "核对财政收入、真实支出与债务来源；现金下降不能单独判定财政破产。"))

        for commodity, label in PRICES.items():
            hit = episode(active, lambda r: finite(r["price_indices"][commodity])
                          and (r["price_indices"][commodity] >= 200 or r["price_indices"][commodity] <= 50), hold=7)
            if hit:
                observed = [r for r in active if finite(r["price_indices"][commodity])]
                peak = max(observed, key=lambda r: abs(math.log(max(r["price_indices"][commodity], .001) / 100)))
                value = peak["price_indices"][commodity]
                candidates.append(Finding(2, "prices", "核心商品价格持续翻倍或减半", scope, hit[0], peak,
                    abs(math.log(max(value, .001) / 100)),
                    f"{label} 指数首个异常日 {number(hit[0]['price_indices'][commodity])}；"
                    f"最大偏离值 {number(value)}（开局=100）；{at(hit[1])}确认连续 7 天。",
                    "检查该固定商品篮子的供给、需求、库存与价格计算；价格阈值仅供本报告筛选。"))

        hit = episode(active, lambda r: (finite(r["unrest_mean_bp"]) and r["unrest_mean_bp"] >= 7500)
                      or (finite(r["unrest_peak_bp"]) and r["unrest_peak_bp"] >= 9500), hold=7)
        if hit:
            observed = [r for r in active if finite(r["unrest_peak_bp"])]
            peak = max(observed, key=lambda r: (r["unrest_mean_bp"] or 0, r["unrest_peak_bp"]))
            candidates.append(Finding(2, "unrest", "政区动荡连续 7 天处于高位", scope, hit[0], peak,
                (peak["unrest_mean_bp"] or 0) / 10000,
                f"所选高位日平均/峰值 {number(peak['unrest_mean_bp'])}/{number(peak['unrest_peak_bp'], 0)} bp；"
                f"活跃动态危机 {peak['active_dynamic_crises']}；{at(hit[1])}确认连续 7 天。",
                "联查粮食、战争疲惫、组织决策与危机；同时发生不等于已证明因果关系。"))

    # One finding per failure mechanism, favoring the worst relative impact and
    # a named country when equally severe, so eight copies cannot crowd out others.
    selected: dict[str, Finding] = {}
    for item in candidates:
        previous = selected.get(item.kind)
        order = (item.severity, -item.score, item.scope == "global", item.first["day"])
        if previous is None or order < (previous.severity, -previous.score,
                                       previous.scope == "global", previous.first["day"]):
            selected[item.kind] = item
    priority = {kind: i for i, kind in enumerate(("runtime", "ledger", "famine", "population",
                                                 "enterprises", "output", "nutrition", "treasury", "prices", "unrest"))}
    return sorted(selected.values(), key=lambda item: (item.severity, priority[item.kind], -item.score))[:5]


def draw(data: dict, output: Path) -> Path:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.ticker import FuncFormatter, MaxNLocator, SymmetricalLogLocator

    if not data["samples"]:
        fig, ax = plt.subplots(figsize=(14, 7), facecolor="#f6f8fa")
        ax.axis("off")
        fig.text(.07, .85, "WWO / WAVE 7-B1", fontsize=14, color="#506c80")
        fig.text(.07, .71, "NO NATIVE SAMPLES", fontsize=28, weight="bold", color="#a53b37")
        error = data["error"]
        fig.text(.07, .61, f"Opening failed in {error['phase']} | completed: 0 / {data['requested_days']:,} days", fontsize=13)
        fig.text(.07, .49, textwrap.fill(error["message"], width=100), fontsize=11, va="top", linespacing=1.5)
        fig.text(.07, .16, "No curves can be drawn. No missing state has been replaced by zeros.", fontsize=11, color="#506c80")
        fig.text(.07, .1, f"Source: {data.get('source_commit', 'unrecorded')}", fontsize=10, color="#506c80")
        path = output / "wave7_b1_baseline_health_check.png"
        fig.savefig(path, dpi=180)
        plt.close(fig)
        return path
    # Show the first settled day explicitly. Connecting day 0 straight to day 30
    # would disguise an early collapse and hide firms whose day-0 rate is unknown.
    by_day = {r["day"]: r for r in data["samples"]}
    if data["completed_days"] >= 1:
        by_day[1] = data["daily_metrics"][1]
    rows = [by_day[day] for day in sorted(by_day)]
    days = [r["day"] for r in rows]
    global_rows = [r["global"] for r in rows]
    perf = data["performance"]
    plt.rcParams.update({"font.family": "DejaVu Sans", "font.size": 10,
                         "axes.spines.top": False, "axes.spines.right": False,
                         "figure.facecolor": "#f6f8fa", "axes.facecolor": "white"})
    fig, axes = plt.subplots(3, 2, figsize=(17, 13))
    fig.subplots_adjust(left=.075, right=.93, top=.805, bottom=.095, hspace=.56, wspace=.32)
    fig.text(.075, .96, "WWO / WAVE 7-B1", fontsize=12, weight="bold", color="#506c80")
    fig.text(.075, .921, "Native-world baseline before tuning", fontsize=25, weight="bold", color="#193d50")
    status = data["status"]
    status_color = "#a53b37" if status != "completed" else "#44616f"
    fig.text(.075, .886,
             f"{data['completed_days']:,} / {data['requested_days']:,} days  |  {data['start_date']} to {data['end_date']}  |  {status}",
             color=status_color, fontsize=11)
    fig.text(.075, .861,
             f"Native advance: {number(perf['simulation_seconds'])} s / {number(perf['days_per_second'])} days per second"
             f"    |    With observation + checkpoints: {number(perf['wall_days_per_second'])} days per second",
             color="#506c80", fontsize=9)

    def axis(ax, title, ylabel):
        ax.set_title(title, loc="left", weight="bold", fontsize=12, color="#193d50", pad=11)
        ax.set(xlabel="Simulation day", ylabel=ylabel, xlim=(0, max(1, data["completed_days"])))
        ax.xaxis.set_major_locator(MaxNLocator(6, integer=True))
        ax.grid(alpha=.16)

    def values(source, key, scale=1):
        return [r[key] / scale if finite(r[key]) else math.nan for r in source]

    ax = axes[0, 0]
    axis(ax, "A  |  Global gross daily output", "Million centimes / day")
    ax.plot(days, values(global_rows, "total_output_constant_centimes", 1e6), color="#217f88", lw=2.1,
            label="Fixed opening prices")
    ax.plot(days, values(global_rows, "total_output_current_centimes", 1e6), color="#be7950", lw=1.3,
            ls="--", label="Current prices")
    ax.legend(frameon=False, fontsize=8)

    ax = axes[0, 1]
    axis(ax, "B  |  Global core commodity prices", "Fixed-basket index (day 0 = 100)")
    for (key, label), color in zip(PRICES.items(), COLORS):
        prices = [r["price_indices"] for r in global_rows]
        ax.plot(days, values(prices, key), label=label, color=color, lw=1.7)
    ax.axhline(100, color="#8c979c", lw=.8, ls=":")
    ax.legend(frameon=False, fontsize=8, ncol=2)

    ax = axes[1, 0]
    axis(ax, "C  |  Available treasury cash: eight countries", "Centimes (symmetric log scale)")
    for (unit, (label, _)), color in zip(COUNTRIES.items(), COLORS):
        ax.plot(days, values([r["countries"][unit] for r in rows], "treasury_cash_centimes"),
                label=label, color=color, lw=1.6)
    ax.set_yscale("symlog", linthresh=1000)
    ax.yaxis.set_major_locator(SymmetricalLogLocator(base=10, linthresh=1000, subs=[1, 2, 5]))
    ax.yaxis.set_major_formatter(FuncFormatter(lambda value, _: f"{value:,.0f}" if abs(value) < 1e6 else f"{value / 1e6:g}m"))
    ax.legend(frameon=False, fontsize=8, ncol=2)

    ax = axes[1, 1]
    axis(ax, "D  |  Administrative unrest", "Basis points (0 to 10,000)")
    for (unit, (label, _)), color in zip(COUNTRIES.items(), COLORS):
        ax.plot(days, values([r["countries"][unit] for r in rows], "unrest_mean_bp"),
                label=label, color=color, lw=1.1, alpha=.75)
    ax.plot(days, values(global_rows, "unrest_mean_bp"), color="#263d49", lw=2, label="Global mean")
    ax.plot(days, values(global_rows, "unrest_peak_bp"), color="#263d49", lw=1.4, ls="--", label="Global peak")
    ax.set_ylim(-100, 10100)
    ax.legend(frameon=False, fontsize=7.5, ncol=3)

    ax = axes[2, 0]
    axis(ax, "E  |  Enterprises with observed daily output", "Operating share (%)")
    for (unit, (label, _)), color in zip(COUNTRIES.items(), COLORS):
        rates = [r["countries"][unit]["enterprises"] for r in rows]
        ax.plot(days, values(rates, "operating_rate", .01), label=label, color=color, lw=1.1, alpha=.75)
    ax.plot(days, values([r["enterprises"] for r in global_rows], "operating_rate", .01),
            color="#263d49", lw=2, label="Global")
    ax.set_ylim(-3, 103)
    ax.legend(frameon=False, fontsize=7.5, ncol=3)

    ax = axes[2, 1]
    axis(ax, "F  |  Nutrition coverage and famine mortality", "Covered population: mean nutrition (%)")
    ax.plot(days, values(global_rows, "nutrition_mean_bp", 100), color="#217f88", lw=2, label="Mean nutrition")
    ax.axhline(80, color="#9d8b5d", lw=.8, ls=":")
    ax.set_ylim(0, 105)
    right = ax.twinx()
    right.spines["right"].set_visible(True)
    right.plot(days, values(global_rows, "famine_deaths_cumulative", 1e6), color="#c54f58", lw=1.7,
               label="Cumulative famine deaths")
    right.set_ylabel("Cumulative famine deaths (millions)", color="#a3484f", fontsize=9)
    right.set_ylim(bottom=0)
    handles, labels = ax.get_legend_handles_labels()
    more_handles, more_labels = right.get_legend_handles_labels()
    ax.legend(handles + more_handles, labels + more_labels, frameon=False, fontsize=8, loc="best")

    fig.text(.075, .052,
             f"Opening, first settled day, {data['sample_interval_days']}-day samples and final day; gaps mean unobserved. Production includes farms/workshops and firms; it is gross output, not GDP.",
             color="#506c80", fontsize=8.5)
    fig.text(.075, .031,
             f"Read-only observation | {data['profile']} | Overflow checks: {data['overflow_checks']} | Source: {data.get('source_commit', 'unrecorded')}",
             color="#506c80", fontsize=8.5)
    path = output / "wave7_b1_baseline_health_check.png"
    fig.savefig(path, dpi=180)
    plt.close(fig)
    return path


def report(data: dict, selected: list[Finding], output: Path) -> Path:
    perf = data["performance"]
    source = data.get("source_commit", "未记录")
    lines = ["# WWO 第 7 波 · 任务 7-B1：调平前基线体检", "",
             f"**运行状态：`{data['status']}`。实际完成 {data['completed_days']:,} / {data['requested_days']:,} 天。**", "",
             f"引擎日期：{data['start_date']} → {data['end_date']}。每 {data['sample_interval_days']} 天保存曲线样本；每日记录用于账本检查和首发日定位。",
             f"源码提交：[`{source}`](https://github.com/ryoumiyahayato/wwo/commit/{source})。基准 main：`{data.get('base_main_commit', '未记录')}`。",
             f"构建配置：`{data['profile']}`；整数溢出检查：`{data['overflow_checks']}`。本报告来自未调平的原生世界，不更改开局、AI 或经济规则。", "",
             "## 耗时、速度与观测开销", "",
             "| 阶段 / 指标 | 实测 |", "|---|---:|",
             f"| 原生世界初始化 | {number(perf['bootstrap_seconds'])} 秒 |",
             f"| 原生推演 | {number(perf['simulation_seconds'])} 秒 |",
             f"| 指标采集 | {number(perf['observation_seconds'])} 秒 |",
             f"| 已完成检查点写出 | {number(perf['output_seconds'])} 秒 |",
             f"| 总计时（含初始化；不含编译、绘图和当前最终写出） | {number(perf['elapsed_seconds'])} 秒 |",
             f"| 原生推进速度 | {number(perf['days_per_second'])} 天/秒 |",
             f"| 含观测与已完成写出的推进速度 | {number(perf['wall_days_per_second'])} 天/秒 |", ""]
    if data["status"] == "time_budget_exceeded":
        lines += ["**本次因耗时预算终止。** 这是性能与可运行时长的限制，不计入 P0 宏观崩盘或运行异常。"
                  "已完成日的真实指标仍用于下文体检。", ""]
        if data.get("error"):
            stop = data["error"]
            lines += [f"预算终止位置：{at(stop)}，阶段 `{stop['phase']}`；{stop['message']}。", ""]
    # Observation and checkpoint I/O are already reported above and are not part
    # of simulation_seconds; keep them out of the native-stage percentage table.
    hotspots = sorted((item for item in perf.get("hotspots", [])
                       if item["name"] not in {"observation", "previous_checkpoint_io"}),
                      key=lambda item: item["seconds"], reverse=True)
    if hotspots:
        lines += ["原生阶段计时（用于定位耗时阶段，不是函数级 CPU 采样）：", "",
                  "| 阶段 | 累计秒 | 占原生推演耗时 |", "|---|---:|---:|"]
        for item in hotspots:
            share = item["seconds"] / perf["simulation_seconds"] if perf["simulation_seconds"] else 0
            lines.append(f"| `{item['name']}` | {number(item['seconds'])} | {share:.2%} |")
        lines.append("")
    coverage = data.get("runtime_coverage")
    if coverage:
        assets = coverage.get("runtime_assets", {})
        lines += ["## 本次运行输入覆盖", "",
                  "复用现有正式政区源多边形准备原生无头目录（`tools/world_data/plot_wave9_b.py --prepare`）；运行的是正式世界日结，没有渲染地图或实机交互验收。",
                  f"活动政区记录 {number(coverage.get('active_administrative_rows'), 0)} 条；"
                  f"资源政区 {number(coverage.get('resource_districts'), 0)} 个；"
                  f"正式地点绑定 {number(coverage.get('formal_place_bindings'), 0)} 个。",
                  f"复用人口资源 {number(assets.get('population_asset_bytes'), 0)} 字节；"
                  f"城市模型/规划资源 {number(assets.get('city_model_asset_bytes'), 0)} 字节。", ""]
        if assets.get("city_model_asset_bytes") == 0:
            lines += ["**本次未安装城市规划资源（city-plans）。** 依赖这些资源的建厂、扩建能力未覆盖；"
                      "相关投资或扩张不足不能直接归为经济参数失衡。报告中的已有企业产出和开工状态仍来自实际运行。", ""]
        if coverage.get("opening_seat_note_zh"):
            lines += [coverage["opening_seat_note_zh"], ""]
    lines += ["## 按严重程度排序的宏观失衡", "",
              "以下只列实际触发的诊断项，同一机制保留相对影响最大的国家或全球观测。P0 为运行或账务完整性异常，P1 为严重衰退，P2 为需定向排查的失衡。",
              "“首发”指相应阈值连续区间的起点，非病因发生日；连续 7 天的结论同时注明确认日。", ""]
    if not selected:
        lines += ["现有每日记录未触发下列筛选阈值，不能据此断言所有宏观机制已平衡。没有为了凑够 3–5 项编造问题。", ""]
    for i, item in enumerate(selected, 1):
        lines += [f"### {i}. P{item.severity} · {scope_name(item.scope)} · {item.title}", "",
                  f"- 首发：{at(item.first)}；最严重观测：{at(item.peak)}。",
                  f"- 观测：{item.evidence}",
                  f"- 7-B2 排查方向：{item.follow_up}", ""]
    if not data["daily_metrics"]:
        lines += ["## 尚未取得任何原生状态样本", "",
                  "开局初始化或首次观测失败，全球和八国宏观指标均未取得。图中只标注失败，没有补零、外推或捏造曲线。",
                  "当前不能提供宏观失衡 Top 3–5；可复核的结果仅为上面的原生失败信息与运行计时。", "",
                  "![初始化失败](wave7_b1_baseline_health_check.png)", ""]
        path = output / "wave7_b1_baseline_report.md"
        path.write_text("\n".join(lines), encoding="utf-8")
        return path
    first, last = data["daily_metrics"][0], data["daily_metrics"][-1]
    lines += ["## 全局与八国末日状态", "",
              "| 范围 | 人口 | 新增饥荒死亡 | 国库现金（分币） | 政府债务（分币） | 开工率 | 平均 / 峰值动荡（bp） | 战争 / 动态危机 |",
              "|---|---:|---:|---:|---:|---:|---:|---:|"]
    for scope in ("global", *COUNTRIES):
        start, row = region(first, scope), region(last, scope)
        rate = row["enterprises"]["operating_rate"]
        rate_text = f"{rate:.2%}" if finite(rate) else "未观测"
        lines.append(f"| {scope_name(scope)} | {number(row['population'], 0)} | "
                     f"{number(row['famine_deaths_cumulative'] - start['famine_deaths_cumulative'], 0)} | "
                     f"{number(row['treasury_cash_centimes'], 0)} | {number(row['government_debt_centimes'], 0)} | "
                     f"{rate_text} | {number(row['unrest_mean_bp'])} / {number(row['unrest_peak_bp'], 0)} | "
                     f"{row['active_wars']} / {row['active_dynamic_crises']} |")
    gaps = [abs(r["integrity"]["ledger_difference_centimes"]) for r in data["daily_metrics"]]
    covered = last["global"]["nutrition_covered_population"]
    population = last["global"]["population"]
    coverage = f"{covered / population:.2%}" if population else "未定义"
    lines += ["", f"每日账本差额最大绝对值：**{number(max(gaps), 0)} 分币**。"
              "完整日观测经过采样器的非有限值与已实现数值域检查；被拒绝的日观测记录在运行错误中，不算作完整日。",
              f"末日营养观测覆盖 {number(covered, 0)} 人，占全球人口 {coverage}。未覆盖人口不按营养正常处理。", "",
              "## 指标与解释边界", "",
              "- 总产出是模型内各商品物理产量按固定开局价格或现价计值的**毛产出**，可能包含中间品，不是 GDP。",
              "- 价格指数以 day 0 为 100，各组内商品价格相对数等权平均；全球指数使用固定开局人口权重。缺失报价保留为 null，不补零。",
              "- 国库读取现有政府账户；开工率按可观测正式企业当日有产出计，停产不等于破产，开局尚未日结时率为 null。",
              "- 营养为现有模型覆盖人口的统计值；低于 0.8 的人口和累计饥荒死亡分别报告，不混为一项。",
              "- 活跃战争按现有战争参与关系归属，国别数相加会重复计数。动荡平均为政区平均；峰值不能替代全国平均。",
              "- 实际日期使用原生 Gregorian 时钟。3,650 天是本任务指定长度，闰日会使终点早于 1910-01-01。",
              "- 诊断筛选：人口下降至少 5%；任意新增饥荒死亡；开工率≤20%、固定价产出≤首个正产出日50%、平均营养<0.8、国库≤开局10%、商品指数≥200或≤50、平均动荡≥7,500bp或峰值≥9,500bp持续7天。阈值只用于本报告排序，不写回世界或决定 CI 是否通过。",
              "- 首个正产出日作为产出降幅参考，day 0 的未结算零产出不作分母。报告排查方向是待验证假设，不是已证实的因果归责。", ""]
    definitions = data.get("metric_definitions")
    if definitions:
        lines += ["### 原生采样器记录的口径", "", "```json",
                  json.dumps(definitions, ensure_ascii=False, indent=2), "```", ""]
    if data["status"] != "completed":
        lines += ["## 尚未完成的范围", "",
                  f"本次仅有 {data['completed_days']:,} 天的完整原生状态，余下天数未生成。"
                  "曲线到最后已完成日结束，未外推，未将预算降级或失败标记为十年完成。", ""]
    lines += ["![基线体检图](wave7_b1_baseline_health_check.png)", "",
              "数据：`wave7_b1_baseline_metrics.json`（包含每日观测、30天样本、运行元数据和对账字段）。", ""]
    path = output / "wave7_b1_baseline_report.md"
    path.write_text("\n".join(lines), encoding="utf-8")
    return path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=OUTPUT / "wave7_b1_baseline_metrics.json")
    parser.add_argument("--output", type=Path, default=OUTPUT)
    args = parser.parse_args()
    data = load(args.input)
    args.output.mkdir(parents=True, exist_ok=True)
    selected = findings(data)
    chart = draw(data, args.output)
    markdown = report(data, selected, args.output)
    print(json.dumps({"status": data["status"], "completed_days": data["completed_days"],
                      "chart": str(chart), "report": str(markdown),
                      "findings": [{"severity": f"P{x.severity}", "scope": x.scope,
                                    "title": x.title, "first_day": x.first["day"],
                                    "peak_day": x.peak["day"]} for x in selected]}, ensure_ascii=False))


if __name__ == "__main__":
    main()

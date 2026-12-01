#!/usr/bin/env python3
"""Plot and describe native Wave 7-B1 observations without changing the baseline."""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path

COUNTRIES = (
    ("british_isles_1900", "Britain", "英国"),
    ("german_empire", "Germany", "德国"),
    ("country_fra", "France", "法国"),
    ("russian_empire", "Russia", "俄国"),
    ("united_states_1900", "United States", "美国"),
    ("qing_empire", "Qing", "清"),
    ("empire_of_japan", "Japan", "日本"),
    ("swiss_confederation", "Switzerland", "瑞士"),
)
COLORS = ("#24659e", "#bd4d37", "#239479", "#885bae",
          "#c08d22", "#ba5682", "#348eaa", "#697a43")
SEVERITY = {"critical": 0, "high": 1, "medium": 2, "info": 3}
SEVERITY_ZH = {"critical": "严重", "high": "高", "medium": "中", "info": "提示"}
ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DIRECTORY = ROOT / "local-artifacts/world-data-audit/wave7"


def reject_constant(value: str) -> None:
    raise ValueError(f"Non-finite JSON value: {value}")


def check_finite(value, path="$") -> None:
    """JSON's exponent form can overflow float even without a NaN token."""
    if isinstance(value, float) and not math.isfinite(value):
        raise ValueError(f"Non-finite number at {path}")
    if isinstance(value, dict):
        for key, child in value.items():
            check_finite(child, f"{path}.{key}")
    elif isinstance(value, list):
        for index, child in enumerate(value):
            check_finite(child, f"{path}[{index}]")


def validate_metrics(data: dict) -> dict:
    check_finite(data)
    if data.get("schema_version") != 1:
        raise ValueError("Unsupported Wave 7-B1 schema_version")
    metadata, samples = data["metadata"], data["samples"]
    requested, completed = metadata["requested_days"], metadata["completed_days"]
    if (type(requested) is not int or type(completed) is not int or
            requested < 1 or not 0 <= completed <= requested):
        raise ValueError("Invalid requested/completed day counts")
    if metadata["status"] not in {"running", "completed", "fallback_1095", "failed"}:
        raise ValueError("Unknown native completion status")
    if metadata["status"] == "completed" and completed != requested:
        raise ValueError("Completed baseline has an incomplete simulation horizon")
    if metadata["status"] == "fallback_1095" and (completed != 1095 or requested <= 1095):
        raise ValueError("Fallback must contain exactly 1,095 completed native days")
    for name in ("elapsed_seconds", "days_per_second"):
        if not isinstance(metadata[name], (int, float)) or metadata[name] < 0:
            raise ValueError(f"Invalid timing field {name}")
    if not samples or samples[0]["day"] != 0:
        raise ValueError("The native opening observation is missing")
    sample_days = [row["day"] for row in samples]
    if any(type(day) is not int for day in sample_days):
        raise ValueError("Non-integer sample day")
    if sample_days != sorted(set(sample_days)) or sample_days[-1] > completed:
        raise ValueError("Sample days are unordered, duplicated, or beyond the native horizon")
    if metadata["status"] in {"completed", "fallback_1095"} and sample_days[-1] != completed:
        raise ValueError("The declared final day has no native observation")
    for row in samples:
        missing = {unit for unit, _, _ in COUNTRIES}.difference(row["countries"])
        if missing:
            raise ValueError(f"Day {row['day']} omits required countries: {sorted(missing)}")
        for scope in [row["global"], *(row["countries"][c[0]] for c in COUNTRIES)]:
            required = {"output_constant_minor", "output_current_minor", "price_indices",
                        "treasury_cash_minor", "government_debt_minor", "enterprises",
                        "population", "nutrition_mean", "nutrition_population_covered", "undernourished_population",
                        "famine_deaths_cumulative", "unrest_mean_bp", "unrest_peak_bp",
                        "admin_regions", "admin_regions_with_markets", "admin_regions_without_markets",
                        "active_wars", "active_crises", "market_count"}
            if required.difference(scope):
                raise ValueError(f"Day {row['day']} has an incomplete scope observation: "
                                 f"{sorted(required.difference(scope))}")
            if {"staple", "coal", "iron_steel", "textiles"}.difference(scope["price_indices"]):
                raise ValueError(f"Day {row['day']} has an incomplete price basket")
            for group in ("staple", "coal", "iron_steel", "textiles"):
                if type(scope["price_indices"][group]) not in (int, float):
                    raise ValueError(f"Day {row['day']} is missing a core price observation: {group}")
            rate = scope["enterprises"].get("operating_rate")
            if rate is not None and not 0 <= rate <= 1:
                raise ValueError("Enterprise operating rate must be in [0, 1] or null")
            if (scope["admin_regions_with_markets"] + scope["admin_regions_without_markets"]
                    != scope["admin_regions"]):
                raise ValueError("Administrative market coverage does not match the represented region count")
            if scope["admin_regions_with_markets"] == 0 and (scope["unrest_mean_bp"] is not None
                                                            or scope["unrest_peak_bp"] is not None):
                raise ValueError("Unrest without native market coverage must remain null")
    ledger_days = [row["day"] for row in data["daily_ledger"]]
    # Opening (day 0) is allowed as an explicit opening-balance observation.
    expected_days = list(range(0 if ledger_days and ledger_days[0] == 0 else 1, completed + 1))
    if ledger_days != expected_days:
        raise ValueError("Daily ledger observations do not cover every completed native day")
    required_ledger_scopes = {"global", *(unit for unit, _, _ in COUNTRIES)}
    difference_fields = ("daily_account_difference", "maximum_account_difference",
                         "absolute_account_difference")
    for row in data["daily_ledger"]:
        scopes = row.get("scopes", {})
        if required_ledger_scopes.difference(scopes):
            raise ValueError(f"Day {row['day']} omits required ledger country coverage")
        for name, scope in scopes.items():
            if type(scope.get("accounts_checked")) is not int or scope["accounts_checked"] < 0:
                raise ValueError(f"Invalid ledger account coverage: {name}")
            if set(difference_fields).difference(scope):
                raise ValueError(f"Missing ledger reconciliation fields: {name}")
            for field in difference_fields:
                if scope["accounts_checked"] == 0 and scope[field] is not None:
                    raise ValueError(f"Uncovered ledger scope {name} must have null differences")
                if scope["accounts_checked"] > 0 and type(scope[field]) is not int:
                    raise ValueError(f"Observed ledger scope {name} requires integer differences")
    for breach in data["first_breaches"]:
        if breach["severity"] not in SEVERITY or not 0 <= breach["day"] <= completed:
            raise ValueError("Invalid native first-breach severity or day")
    return data


def load_metrics(path: Path) -> dict:
    with path.open(encoding="utf-8") as stream:
        data = json.load(stream, parse_constant=reject_constant)
    return validate_metrics(data)


def value_at(mapping: dict, dotted: str):
    value = mapping
    for key in dotted.split("."):
        if not isinstance(value, dict):
            return None
        value = value.get(key)
    return value


def series(samples: list[dict], field: str, unit: str | None = None,
           scale: float = 1) -> list[float]:
    values = []
    for row in samples:
        scope = row["global"] if unit is None else row["countries"][unit]
        value = value_at(scope, field)
        # A missing measurement is a visible gap, never a fabricated zero.
        values.append(float("nan") if value is None else value * scale)
    return values


def display_status(data: dict) -> str:
    native = data["metadata"]["status"]
    if data.get("execution", {}).get("status") == "failed":
        return f"INCOMPLETE / runner failed (native {native})"
    return {"completed": "COMPLETED", "fallback_1095": "3-YEAR FALLBACK",
            "running": "INCOMPLETE CHECKPOINT", "failed": "INCOMPLETE / NATIVE FAILURE"}[native]


def render(data: dict, destination: Path) -> None:
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.ticker import EngFormatter, PercentFormatter

    validate_metrics(data)
    samples, meta = data["samples"], data["metadata"]
    days = [row["day"] for row in samples]
    with plt.rc_context({"font.size": 10, "axes.titlesize": 12, "axes.titleweight": "bold",
                         "axes.titlepad": 22,
                         "axes.spines.top": False, "axes.spines.right": False,
                         "axes.grid": True, "grid.alpha": .15,
                         "figure.facecolor": "#f8f9fb", "axes.facecolor": "#f8f9fb"}):
        figure, axes = plt.subplots(3, 2, figsize=(16, 13))
        figure.suptitle("WWO · pre-balancing native-world health check", x=.065,
                       y=.974, ha="left", fontsize=23, weight="bold", color="#192d42")
        figure.text(.065, .943,
                    f"{meta.get('start_date', '?')} → {meta.get('end_date', '?')}  |  "
                    f"{meta['completed_days']:,}/{meta['requested_days']:,} simulated days  |  "
                    f"{meta['elapsed_seconds']:,.2f} s  |  {meta['days_per_second']:.3f} days/s  |  "
                    f"{display_status(data)}", fontsize=11, color="#405468")
        for ax in axes.flat:
            ax.set_xlabel("Native simulation day")
            ax.set_xlim(0, max(1, days[-1]))

        ax = axes[0, 0]
        ax.plot(days, series(samples, "output_constant_minor"), color="#1c6357", lw=2)
        ax.set(title="A   Global gross daily output at opening prices",
               ylabel="Simulation minor units / day")
        ax.yaxis.set_major_formatter(EngFormatter())
        ax.text(0, 1.015, "Gross production value, including intermediate goods; not GDP.",
                transform=ax.transAxes, va="bottom", fontsize=8, color="#52606b")

        ax = axes[0, 1]
        for key, label, color in (("staple", "Staple food", "#c09124"),
                                  ("coal", "Coal", "#485367"),
                                  ("iron_steel", "Iron / steel", "#bf5a42"),
                                  ("textiles", "Textiles", "#447eaa")):
            ax.plot(days, series(samples, f"price_indices.{key}"), label=label, color=color, lw=1.8)
        ax.axhline(100, color="#7c8790", lw=.8, ls=":")
        ax.set(title="B   Global core price indices", ylabel="Opening = 100")
        ax.text(0, 1.015,
                "Food / coal: demand baskets; metals / textiles: population-weighted quote indices.",
                transform=ax.transAxes, va="bottom", fontsize=8, color="#52606b")
        ax.legend(frameon=False, ncol=2, fontsize=9)

        def country_lines(ax, field, title, ylabel, scale=1, global_line=False):
            for (unit, name, _), color in zip(COUNTRIES, COLORS):
                ax.plot(days, series(samples, field, unit, scale), label=name, color=color, lw=1.5)
            if global_line:
                ax.plot(days, series(samples, field, scale=scale), label="Global", color="#172b3a", lw=2.4)
            ax.set(title=title, ylabel=ylabel)
            ax.legend(frameon=False, ncol=3, fontsize=8, loc="best")

        country_lines(axes[1, 0], "treasury_cash_minor", "C   Government treasury cash · eight countries",
                      "Simulation minor units (symmetric log scale)")
        axes[1, 0].set_yscale("symlog", linthresh=1000)
        axes[1, 0].yaxis.set_major_formatter(EngFormatter())

        ax = axes[1, 1]
        country_lines(ax, "unrest_mean_bp", "D   Market-linked district unrest · mean / global peak",
                      "Unrest / 10,000 basis points", global_line=True)
        ax.plot(days, series(samples, "unrest_peak_bp"), color="#172b3a", lw=1.6, ls="--", label="Global peak")
        ax.legend(frameon=False, ncol=3, fontsize=8, loc="best")
        ax.set_ylim(0, 10500)

        country_lines(axes[2, 0], "enterprises.operating_rate", "E   Enterprise operating share",
                      "Operating / all observed enterprises", scale=100, global_line=True)
        axes[2, 0].set_ylim(-2, 105)
        axes[2, 0].yaxis.set_major_formatter(PercentFormatter())

        country_lines(axes[2, 1], "nutrition_mean", "F   Resident-weighted nutrition",
                      "Native nutrition measure", scale=100, global_line=True)
        axes[2, 1].axhline(80, color="#7c8790", lw=.8, ls=":")
        axes[2, 1].set_ylim(-2, 105)
        axes[2, 1].yaxis.set_major_formatter(PercentFormatter())

        figure.text(.065, .034,
                    "Read-only observations of the native opening world. Curves: every 30 days plus fallback/endpoints. "
                    "First breaches and ledger reconciliation: daily.\n"
                    "Cash uses the simulation's shared minor-unit denomination, not historical national currencies. "
                    "Gaps mean unavailable measurements; no imputation.",
                    fontsize=9, color="#4b5c68", linespacing=1.6)
        commit = data.get("execution", {}).get("source_commit") or meta.get("source_commit") or "unrecorded"
        figure.text(.065, .012, f"Source commit: {commit}", fontsize=8, color="#657482")
        figure.subplots_adjust(left=.075, right=.97, top=.89, bottom=.105, hspace=.47, wspace=.26)
        destination.parent.mkdir(parents=True, exist_ok=True)
        figure.savefig(destination, dpi=180, facecolor=figure.get_facecolor())
        plt.close(figure)


def number(value, decimals=3) -> str:
    if value is None:
        return "未观测"
    if isinstance(value, int):
        return f"{value:,}"
    return f"{value:,.{decimals}f}"


def country_name(unit: str) -> str:
    if unit in ("global", "world"):
        return "全球"
    return next((zh for candidate, _, zh in COUNTRIES if candidate == unit), unit)


def top_breaches(data: dict, limit=5) -> list[dict]:
    """Rank only native daily observations; do not infer onset from monthly curves."""
    ranked = sorted(data["first_breaches"],
                    key=lambda row: (SEVERITY[row["severity"]], row["day"],
                                     row["metric"], row["country"]))
    # A metric can cross multiple severity thresholds. Show its most severe
    # crossing for each country, while retaining every original event in JSON.
    chosen, seen = [], set()
    for row in ranked:
        key = row["country"], row["metric"]
        if key not in seen:
            chosen.append(row)
            seen.add(key)
        if len(chosen) == limit:
            break
    return chosen


def escape(value) -> str:
    return str(value).replace("|", "\\|").replace("\n", " ")


def write_report(data: dict, destination: Path) -> None:
    validate_metrics(data)
    meta, performance = data["metadata"], data.get("performance", {})
    execution = data.get("execution", {})
    first, last = data["samples"][0], data["samples"][-1]
    lines = ["# WWO 第 7 波 · 7-B1 调平前基线体检", "",
             f"**运行状态：{display_status(data)}。** 实际完成 {meta['completed_days']:,} 天，"
             f"请求 {meta['requested_days']:,} 天。原生日历：{meta.get('start_date', '未记录')} → "
             f"{meta.get('end_date', '未记录')}。", "",
             f"原生推进、观测及写盘耗时 **{number(meta['elapsed_seconds'])} 秒**（不含初始化）；"
             f"速度 **{number(meta['days_per_second'])} 天/秒**。"
             "3,650 天是本任务约定的十年长度；日历日期以 GameClock 为准。", "",
             f"- 源码提交：`{execution.get('source_commit') or meta.get('source_commit') or '未记录'}`。",
             f"- 构建配置：`{meta.get('build_profile', '未记录')}`。",
             "- 数据：`wave7_b1_baseline_metrics.json`；体检图：`wave7_b1_baseline_health_check.png`。"]
    if execution.get("github_run_url"):
        lines.append(f"- 远端运行：{execution['github_run_url']}。")
    if execution.get("runner_wall_seconds") is not None:
        lines.append(f"- 包装器进程墙钟耗时：{number(execution['runner_wall_seconds'])} 秒（不含出图）。")
    if meta.get("initialization_seconds") is not None:
        lines.append(f"- 原生世界初始化：{number(meta['initialization_seconds'])} 秒。")
    if execution.get("ten_year_time_budget_seconds") is not None:
        lines.append(f"- 十年降级判断预算：{number(execution['ten_year_time_budget_seconds'])} 秒；"
                     f"包含三年保底的进程硬上限：{number(execution['watchdog_seconds'])} 秒。")
    if meta.get("fallback_reason"):
        lines += ["", f"**三年保底原因：** {meta['fallback_reason']}"]
    if meta.get("attempted_completed_days") is not None:
        lines += ["", f"完整尝试实际推进至第 {meta['attempted_completed_days']} 天，耗时 "
                  f"{number(meta.get('attempted_elapsed_seconds'))} 秒；本文件主序列恢复到真实第 1,095 天的"
                  "观测与该时刻计时，未把截断序列伪装为完整十年。"]
    if meta.get("failure") or execution.get("error"):
        lines += ["", "**本次运行未完成。以下仅为已保存的原生观测，不代表全程通过。**",
                  f"失败信息：`{escape(meta.get('failure') or execution.get('error'))}`。"]

    inputs = data.get("runtime_inputs", {})
    cities, administration = inputs.get("city_parcels"), inputs.get("administration")
    if cities or administration:
        lines += ["", "## 正式运行输入", ""]
    if cities:
        slots = cities["usable_reserves"]
        lines += [f"- 城市地块来自官方 `{cities['asset_name']}`（asset `{cities['asset_id']}`），"
                  f"原样恢复 {cities['city_count']} 城、{cities['reserve_count']} 个预留地块；"
                  f"其中现有可用工业地块 {slots['reserved_industrial']}，军事地块 {slots['reserved_military']}。"
                  "沿用原始容量与可用状态，未创造新建设槽位。",
                  f"- 城市资源传输 {cities['downloaded_bytes']:,} 字节；完整来源记录保存在 JSON 的 `runtime_inputs.city_parcels`。"]
    if administration:
        lines.append(f"- 行政目录含 {number(administration.get('active_administrative_rows'))} 个实际行政记录；"
                     f"{administration.get('geometry_basis_zh', '')}。")
    lines += ["", "## 指标口径与可比性", "",
              "- 总产出按实际生产流量乘固定开局价格计量，是总产值；包括中间产品，不是 GDP。另存当期价格总产值。",
              "- 四类价格指数均以开局为 100。主食、煤沿用固定开局校准居民需求的 Laspeyres 篮子；"
              "铁钢、纺织先在各国内对商品报价相对值等权平均，即 100 × mean(当期报价 / 开局报价)，"
              "全球再以固定开局国家人口加权国家指数。后两组是只读报价参考，不代表新增或被修改的居民需求。"
              "核心报价缺失或非有限即验收失败，不能以空曲线充当四类覆盖。",
              "- 国库现金与政府债务均用模拟共用的 minor unit，不换算为历史英镑、法郎或各国货币。",
              "- 营养是原生居民加权指标；低于 0.8 的人口和原生累计饥荒死亡分列，不能把营养不足人数当作死亡数。",
              "- 动荡度范围 0–10,000 基点；均值和峰值只覆盖原生已绑定市场的二级政区。"
              "有市场、无市场政区分别计数，未覆盖区域不以 0 稀释均值。企业开工率由实际企业状态计算。",
              "- 每 30 天保留全量宏观曲线，并补开局、1,095 天及终点。首个阈值越线与账本对账按日记录。",
              "- 下列严重度阈值只用于筛查下一轮调平问题，不是游戏规则，也不自动证明因果。"]
    definitions = data.get("definitions") or meta.get("metric_definitions")
    if definitions:
        lines += ["", "原生采样器补充定义：", ""]
        if isinstance(definitions, dict):
            lines += [f"- **{escape(key)}**：{escape(value)}" for key, value in definitions.items()]
        else:
            lines.append(escape(definitions))

    lines += ["", "## 按严重度排序的首要失衡点", "",
              "发生日来自每日原生首个越线记录。第 0 天表示开局已存在；重复严重度只列同一国家、同一指标最严重的一次。", ""]
    breaches = top_breaches(data)
    if breaches:
        lines += ["| 排名 | 严重度 | 原生日 | 国家 / 范围 | 指标 | 观测值 | 阈值 | 原生说明 |",
                  "| --- | --- | ---: | --- | --- | ---: | ---: | --- |"]
        for index, row in enumerate(breaches, 1):
            lines.append(f"| {index} | {SEVERITY_ZH[row['severity']]} | {row['day']} | "
                         f"{escape(country_name(row['country']))} | `{escape(row['metric'])}` | "
                         f"{number(row.get('value'))} | {number(row.get('threshold'))} | {escape(row['detail'])} |")
    else:
        lines += ["已完成区间没有记录到预设审计阈值越线。不能据此推断未观测区间或未定义指标没有问题。"]

    lines += ["", "## 八国终点状态", "",
              f"表中数值来自最后一个实际采样日：第 {last['day']} 天（{last['date']}）；"
              "国库与债务均为 simulation minor units。", "",
              "| 国家 | 国库（开局 → 终点） | 政府债务 | 开工 / 停产 / 破产 / 未观测 | 人口 | 营养均值 | 累计饥荒死亡 | 动荡均值 / 峰值 |",
              "| --- | ---: | ---: | --- | ---: | ---: | ---: | --- |"]
    for unit, _, zh in COUNTRIES:
        opening, end = first["countries"][unit], last["countries"][unit]
        enterprises = end["enterprises"]
        lines.append(f"| {zh} | {number(opening.get('treasury_cash_minor'))} → {number(end.get('treasury_cash_minor'))} | "
                     f"{number(end.get('government_debt_minor'))} | "
                     f"{number(enterprises.get('operating'))} / {number(enterprises.get('stopped'))} / {number(enterprises.get('bankrupt'))} / {number(enterprises.get('unobserved'))} | "
                     f"{number(end.get('population'))} | {number(end.get('nutrition_mean'))} | "
                     f"{number(end.get('famine_deaths_cumulative'))} | "
                     f"{number(end.get('unrest_mean_bp'))} / {number(end.get('unrest_peak_bp'))} |")

    world = last["global"]
    lines += ["", f"全球第 {last['day']} 天采样：总产值 {number(world.get('output_constant_minor'))}；"
              f"人口 {number(world.get('population'))}；活跃战争 {number(world.get('active_wars'))}；"
              f"活跃动态危机 {number(world.get('active_crises'))}；"
              f"营养不足人口 {number(world.get('undernourished_population'))}；"
              f"累计饥荒死亡 {number(world.get('famine_deaths_cumulative'))}。", "",
              "### 原生覆盖范围", "",
              f"全球纳入 {number(world.get('market_count'))} 个国家市场、"
              f"{number(world.get('admin_regions'))} 个二级政区；"
              f"其中 {number(world.get('admin_regions_with_markets'))} 个有原生市场绑定、"
              f"{number(world.get('admin_regions_without_markets'))} 个没有市场绑定；"
              f"营养指标覆盖 {number(world.get('nutrition_population_covered'))} 名模型居民。"
              "营养覆盖人数与世界人口总量分列，避免把未覆盖人口视为营养充足。", "",
              "| 国家 | 有市场的二级政区 | 无市场的二级政区 |",
              "| --- | ---: | ---: |"]
    for unit, _, zh in COUNTRIES:
        scope = last["countries"][unit]
        lines.append(f"| {zh} | {number(scope['admin_regions_with_markets'])} | "
                     f"{number(scope['admin_regions_without_markets'])} |")
    lines += ["",
              "没有生产计数器的工坊及服务企业列为未观测，并排除出开工率分母；"
              "没有可观测企业时开工率为 null，不能解释成全部停工。", "",
              "## 账本与数值完整性", "",
              f"逐日账本记录 {len(data['daily_ledger']):,} 条。JSON 已拒绝 NaN、Infinity 与溢出为非有限值的浮点数。"]
    for field, title in (("daily_difference", "单日总现金差额绝对峰值"),
                         ("cumulative_difference", "累计总现金差额绝对峰值"),
                         ("maximum_account_difference", "单账户新交易对账差额绝对峰值")):
        available = [row for row in data["daily_ledger"] if isinstance(row.get(field), (int, float))]
        if available:
            peak = max(available, key=lambda row: abs(row[field]))
            lines.append(f"- {title}：{number(abs(peak[field]))}，原生日 {peak['day']}。")
    lines += ["", "### 八国每日账户对账覆盖", "",
              "残差是账户余额变化扣除已入账收支与授权预算变化后的差额，不是国库余额增减。"
              "没有可归属账户的范围显示未观测；无法归属国家的真实账户单列。", "",
              "| 范围 | 终点账户数 | 有账户覆盖天数 | 最大日残差（保留符号） / 原生日 | 单账户差额绝对峰值 | 账户残差绝对值之和峰值 |",
              "| --- | ---: | ---: | --- | ---: | ---: |"]
    ledger_labels = [("global", "全球"), *((unit, zh) for unit, _, zh in COUNTRIES),
                     ("other_countries", "其他国家"), ("unattributed", "未能归属国家")]
    for unit, label in ledger_labels:
        rows = [(row["day"], row.get("scopes", {}).get(unit)) for row in data["daily_ledger"]]
        rows = [(day, scope) for day, scope in rows if scope is not None]
        covered = [(day, scope) for day, scope in rows if scope["accounts_checked"] > 0]
        last_count = rows[-1][1]["accounts_checked"] if rows else None
        if covered:
            day, peak = max(covered, key=lambda row: abs(row[1]["daily_account_difference"]))
            signed_peak = f"{number(peak['daily_account_difference'])} / {day}"
            maximum = max(scope["maximum_account_difference"] for _, scope in covered)
            absolute = max(scope["absolute_account_difference"] for _, scope in covered)
        else:
            signed_peak, maximum, absolute = "未观测", None, None
        lines.append(f"| {label} | {number(last_count)} | {len(covered)} | {signed_peak} | "
                     f"{number(maximum)} | {number(absolute)} |")
    lines += ["", "对账口径以原生采样器定义为准，仅覆盖正式 Ledger 的账户、凭据和授权预算；"
              "不等于 macro 的 producer_cash、household_cash、gold_reserve_units 等全部经济资产守恒。"
              "后者纳入非有限值扫描。正式账本全局现金守恒与账户流水对账分别观察；"
              "实际崩溃、非有限值或溢出会保留最后一次可写出的观测并使运行失败。", "",
              "## 实测性能热点", ""]
    domain_seconds = performance.get("domain_seconds", {})
    if domain_seconds:
        total = sum(domain_seconds.values())
        lines += ["以下为原生日结已有计时区段，按实测累计耗时排序。", "",
                  "| 日结区段 | 累计秒 | 已计时区段占比 |", "| --- | ---: | ---: |"]
        for name, seconds in sorted(domain_seconds.items(), key=lambda item: item[1], reverse=True):
            lines.append(f"| `{escape(name)}` | {number(seconds)} | {number(100 * seconds / total if total else 0, 2)}% |")
    else:
        lines.append("没有内部函数级剖析；仅可报告原生推进、观测、写盘等已计时阶段，不能据此虚构函数级热点。")
    for name in ("advance_seconds", "observation_seconds", "checkpoint_seconds"):
        if performance.get(name) is not None:
            lines.append(f"- `{name}`：{number(performance[name])} 秒。")
    slowest = performance.get("slowest_days", [])
    if slowest:
        lines += ["", "最慢原生日：" + "；".join(f"第 {row['day']} 天 {number(row['seconds'])} 秒" for row in slowest[:5]) + "。"]
    lines += ["", "## 7-B2 使用边界", "",
              "本轮没有修改经济、AI、军事、外交或人口参数。下一轮应先沿上表日数与指标定位对应日结，"
              "核查收入、成本、真实扣款及供需流量，再决定是否调整参数。此报告是原生无头基线，"
              "不代表完整游戏画面、玩家体验或修改后平衡性已经验收。", ""]
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text("\n".join(lines), encoding="utf-8")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, default=DEFAULT_DIRECTORY)
    args = parser.parse_args(argv)
    data = load_metrics(args.directory / "wave7_b1_baseline_metrics.json")
    render(data, args.directory / "wave7_b1_baseline_health_check.png")
    write_report(data, args.directory / "wave7_b1_baseline_report.md")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

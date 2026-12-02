"""Write the Windows baseline's daily observations to the Actions job summary."""
from argparse import ArgumentParser
import os
from pathlib import Path

from plot_wave7_b1_baseline import COUNTRIES, load, number


def markdown(data):
    daily = {row["day"]: row for row in data["daily_metrics"]}
    lines = [
        "## 1900 年开局复测",
        "",
        f"已记录 **{data['completed_days']} / {data['requested_days']} 天**"
        f"（原生检查点状态 `{data['status']}`）。完整 JSON 和 PNG 见 `wave7-baseline-recheck`。",
        "",
        "| 清国日数 | 毛产出（开局价格，分） | 累计饥荒死亡 | 二级政区动荡均值 / 峰值（基点） |",
        "| ---: | ---: | ---: | ---: |",
    ]
    for day in (1, 2, 3, 30, 365):
        qing = daily.get(day, {}).get("countries", {}).get("qing_empire", {})
        output = number(qing.get("total_output_constant_centimes"))
        deaths = number(qing.get("famine_deaths_cumulative"), 0)
        mean = number(qing.get("unrest_mean_bp"))
        peak = number(qing.get("unrest_peak_bp"), 0)
        lines.append(f"| {day} | {output} | {deaths} | {mean} / {peak} |")

    lines.extend(["", "| 国家 | 第 2 天开工工厂 | 第 365 天开工工厂 |", "| --- | ---: | ---: |"])
    for country, (_, name) in COUNTRIES.items():
        if country == "russian_empire":
            continue
        counts = []
        for day in (2, 365):
            row = daily.get(day, {}).get("countries", {}).get(country, {})
            counts.append(number(row.get("enterprises", {}).get("operating"), 0))
        lines.append(f"| {name} | {counts[0]} | {counts[1]} |")

    ledger = [(day, row["integrity"]["ledger_difference_centimes"]) for day, row in daily.items()]
    nonzero = sum(amount != 0 for _, amount in ledger)
    lines.extend(["", f"**账本差额**（账户余额合计 − 账本预算，分）"
                  f" · {len(ledger)} 个观测日，{nonzero} 个非零。", ""])
    if ledger:
        lines.extend(["<details><summary>查看逐日差额（含开局日）</summary>", "",
                      "| 日数 | 差额（分） |", "| ---: | ---: |"])
        lines.extend(f"| {day} | {amount:,} |" for day, amount in ledger)
        lines.extend(["", "</details>", ""])
    return "\n".join(lines)


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("metrics", type=Path)
    args = parser.parse_args()
    if args.metrics.is_file():
        summary = markdown(load(args.metrics))
    else:
        summary = "## 1900 年开局复测\n\n基线 JSON 未生成。请查看本任务的步骤日志。\n"
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a", encoding="utf-8") as file:
        file.write(summary + "\n")
    args.metrics.with_name("wave10_baseline_summary.md").write_text(summary, encoding="utf-8")


if __name__ == "__main__":
    main()

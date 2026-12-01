#!/usr/bin/env python3
"""Plot two Wave 8-B acceptance pages from an existing layered audit JSON.

This command never runs the audit, compiles Rust, or edits game data. Generate
its input separately with tools/audit_wave8_zh_cleanliness.py --output PATH.

    python3 tools/world_data/plot_wave8_b_zh_audit.py --input local-artifacts/world-data-audit/wave8/wave8_b_zh_audit.json

Requires matplotlib and a Chinese font; pass --font /path/to/font.ttf if needed.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

DEFAULT_OUT = Path("local-artifacts/world-data-audit/wave8")
PAPER, INK = "#f6f3eb", "#26382f"
GREEN, RED, AMBER = "#2c755f", "#b44d43", "#c18a3f"
LABELS = {
    "political_units": "政体", "capitals": "首府", "admin1": "一级政区（地理实体）",
    "historical_admin1": "历史一级政区名录", "ports": "港口", "shipping_routes": "航线",
    "transport_gateways": "交通门户", "maritime_corridors": "远洋走廊",
    "river_corridors": "河运走廊", "river_hubs": "河运枢纽", "people": "人物与职衔",
    "enterprises": "企业与厂址", "civic_organizations": "非政府组织与驻地",
    "commodities": "商品", "recipes": "生产配方", "technologies": "科技", "events": "历史事件",
    "core_enums": "核心枚举（全部类别）",
    "france_lower": "法国下级政区", "russian_empire": "俄国历史政区",
    "britain_counties": "英国历史郡", "german_administration": "德国历史政区",
    "france_communes": "法国基层市镇",
}


def load_report(path):
    report = json.loads(path.read_text(encoding="utf-8"))
    if (not isinstance(report, dict) or report.get("schema_version") != 1
            or report.get("audit") != "wave8_b_zh_cleanliness"):
        raise ValueError("Expected a Wave 8-B layered audit JSON (schema_version 1)")
    for tier in ("core", "long_tail"):
        section = report.get(tier)
        if not isinstance(section, dict) or not isinstance(section.get("groups"), dict):
            raise ValueError(f"Missing {tier}.groups")
        for group, counts in section["groups"].items():
            if not isinstance(counts, dict):
                raise ValueError(f"Invalid counts for {tier}.{group}")
            for field in ("total", "translated"):
                if type(counts.get(field)) is not int or counts[field] < 0:
                    raise ValueError(f"Invalid {tier}.{group}.{field}")
            if counts["translated"] > counts["total"]:
                raise ValueError(f"Translated count exceeds total for {tier}.{group}")
            if tier == "long_tail":
                for field in ("original_names", "missing_names"):
                    if type(counts.get(field)) is not int or counts[field] < 0:
                        raise ValueError(f"Invalid {tier}.{group}.{field}")
                if sum(counts[k] for k in ("translated", "original_names", "missing_names")) != counts["total"]:
                    raise ValueError(f"Long-tail partitions do not add up for {group}")
    if report["long_tail"].get("blocking") is not False:
        raise ValueError("Long-tail names must remain non-blocking")
    for field in ("errors", "warnings"):
        if not isinstance(report.get(field), list):
            raise ValueError(f"Missing {field} list")
    return report


def configure_fonts(plt, font_manager, custom_font):
    if custom_font:
        if not custom_font.is_file():
            raise ValueError(f"Font file does not exist: {custom_font}")
        font_manager.fontManager.addfont(str(custom_font))
        name = font_manager.FontProperties(fname=str(custom_font)).get_name()
    else:
        available = {font.name for font in font_manager.fontManager.ttflist}
        name = next((name for name in (
            "Noto Sans CJK SC", "Source Han Sans SC", "Microsoft YaHei", "SimHei",
            "Noto Sans CJK JP", "Noto Serif CJK SC", "DengXian", "SimSun",
        ) if name in available), None)
        if name is None:
            raise RuntimeError("Install a CJK font or supply --font /path/to/font.ttf")
    plt.rcParams.update({
        "font.family": name, "axes.unicode_minus": False, "font.size": 11,
        "text.color": INK, "axes.labelcolor": INK, "xtick.color": INK, "ytick.color": INK,
        "figure.facecolor": PAPER, "axes.facecolor": PAPER,
        "axes.spines.top": False, "axes.spines.right": False,
    })


def core_rows(report):
    rows, enums = [], {"total": 0, "translated": 0}
    for group, counts in report["core"]["groups"].items():
        if group.startswith("enum:"):
            enums["total"] += counts["total"]
            enums["translated"] += counts["translated"]
        else:
            rows.append((group, counts))
    rows.append(("core_enums", enums))
    return rows


def core_figure(report, plt, out, source_name):
    rows = core_rows(report)
    fig, ax = plt.subplots(figsize=(13.5, max(8, 3.2 + len(rows) * .38)))
    fig.subplots_adjust(left=.24, right=.96, top=.80, bottom=.13)
    errors = len(report["errors"])
    fig.text(.06, .945, "核心实体中文覆盖", fontsize=25, weight="bold")
    fig.text(.06, .897,
             f"中文展示合格 {report['core']['translated']:,} / {report['core']['total']:,} 项"
             f"　｜　核心问题 {errors:,} 项", fontsize=13)
    fig.text(.06, .854, "按稳定标识符查询：统一译名表优先，已有中文字段补充。", fontsize=11)
    for index, (group, counts) in enumerate(rows):
        total, translated = counts["total"], counts["translated"]
        fraction = 100 * translated / total if total else 0
        ax.barh(index, fraction, color=GREEN, height=.64, label="中文合格" if index == 0 else None)
        ax.barh(index, 100 - fraction if total else 0, left=fraction, color=RED,
                height=.64, label="缺项或无效展示" if index == 0 else None)
        ax.text(102, index, f"{translated:,} / {total:,}", va="center", fontsize=10)
    ax.set_yticks(range(len(rows)), [LABELS.get(group, group) for group, _ in rows])
    ax.invert_yaxis()
    ax.set(xlim=(0, 122), xlabel="每类有效中文展示比例（%）")
    ax.set_xticks([0, 25, 50, 75, 100])
    ax.grid(axis="x", alpha=.16)
    ax.set_axisbelow(True)
    ax.legend(frameon=False, ncol=2, loc="lower left", bbox_to_anchor=(0, 1.01))
    status = "存在核心阻断问题" if errors else "核心静态数据检查通过"
    fig.text(.06, .065, f"{status}。译名史实与实际游戏界面仍需另行复核。", fontsize=11,
             color=RED if errors else GREEN)
    fig.text(.06, .028, f"数据来源：{source_name}　｜　不包含运行时、编译或 CI 结论", fontsize=9)
    path = out / "wave8_b_core_zh_coverage.png"
    fig.savefig(path, dpi=200)
    plt.close(fig)
    return path


def layers_figure(report, plt, out, source_name):
    rows = list(report["long_tail"]["groups"].items())
    fig = plt.figure(figsize=(13.5, 8.5))
    fig.text(.06, .94, "基层名录与审计分层", fontsize=25, weight="bold")
    fig.text(.06, .888, "基层村镇只统计；保留原文及资料缺项均不改变核心 --strict 的退出码。", fontsize=12)
    ax = fig.add_axes([.24, .39, .72, .40])
    for index, (group, counts) in enumerate(rows):
        total = counts["total"]
        left = 0.0
        for key, label, color in (("translated", "中文名", GREEN),
                                   ("original_names", "保留原名", AMBER),
                                   ("missing_names", "名称缺项", RED)):
            share = 100 * counts[key] / total if total else 0
            ax.barh(index, share, left=left, height=.6, color=color,
                    label=label if index == 0 else None)
            left += share
        ax.text(102, index, f"{total:,} 条", va="center", fontsize=10)
    ax.set_yticks(range(len(rows)), [LABELS.get(group, group) for group, _ in rows])
    ax.invert_yaxis()
    ax.set(xlim=(0, 122), xlabel="各基层名录的名称构成（%）")
    ax.set_xticks([0, 25, 50, 75, 100])
    ax.grid(axis="x", alpha=.16)
    ax.set_axisbelow(True)
    if rows:
        ax.legend(frameon=False, ncol=3, loc="lower left", bbox_to_anchor=(0, 1.04))
    else:
        ax.text(.4, .5, "基层输入不可用；请查报告中的警告。", transform=ax.transAxes, ha="center")
    tail = report["long_tail"]
    labels = tail["administrative_type_labels"]
    details = [
        ("核心层（严格检查）", f"{len(report['errors']):,} 项阻断问题", RED if report["errors"] else GREEN),
        ("基层层（仅统计）", f"中文 {tail['translated']:,} · 原名 {tail['original_names']:,} · 缺项 {tail['missing_names']:,}", INK),
        ("基层行政说明（仅统计）", f"中文 {labels['translated']:,} / {labels['total']:,} 项", INK),
        ("史料与来源字段（排除）", f"{report['source_metadata_fields_excluded']:,} 处 · 不要求翻译机构原名或引文", INK),
        ("输入警告（非阻断）", f"{len(report['warnings']):,} 项 · 详情见审计 JSON", INK),
    ]
    for index, (title, detail, color) in enumerate(details):
        y = .285 - index * .041
        fig.text(.06, y, title, fontsize=11, weight="bold")
        fig.text(.35, y, detail, fontsize=11, color=color)
    fig.text(.06, .031, f"数据来源：{source_name}　｜　两层分开计数，基层原名不计作核心中文完成项", fontsize=9)
    path = out / "wave8_b_long_tail_and_audit_layers.png"
    fig.savefig(path, dpi=200)
    plt.close(fig)
    return path


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=DEFAULT_OUT / "wave8_b_zh_audit.json")
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--font", type=Path, help="optional Chinese font file")
    args = parser.parse_args(argv)
    report = load_report(args.input)
    # Optional rendering dependencies are only needed when plotting is requested.
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib import font_manager
    configure_fonts(plt, font_manager, args.font)
    args.out.mkdir(parents=True, exist_ok=True)
    for path in (core_figure(report, plt, args.out, args.input.name),
                 layers_figure(report, plt, args.out, args.input.name)):
        print(path)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

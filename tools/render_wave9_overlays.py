#!/usr/bin/env python3
"""Render Wave 9 acceptance figures from the native Rust projection export.

This script does not compute map projections, shipment progress, route tangents,
LOD or warning state. Those are exported by the same builders used in the game.
Only plot layout, legends and text rendering happen in matplotlib.

Usage:
    python tools/render_wave9_overlays.py local-artifacts/world-data-audit/wave9
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.collections import LineCollection, PolyCollection
from matplotlib.font_manager import FontProperties, fontManager
from matplotlib.lines import Line2D
import numpy as np

BG = "#0e181e"
INK = "#e4e8e3"
MUTED = "#a5b6ba"
RAIL = "#c67b50"
SEA = "#4faebb"
WARNING = "#df665d"


def setup_font() -> None:
    candidates = [
        Path("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
        Path(__file__).resolve().parents[1] / "assets/fonts/map/SourceHanSerifCN-Regular.otf",
        Path("C:/Windows/Fonts/msyh.ttc"),
    ]
    for path in candidates:
        if path.exists():
            fontManager.addfont(str(path))
            plt.rcParams["font.family"] = FontProperties(fname=str(path)).get_name()
            break
    plt.rcParams.update({
        "text.color": INK,
        "axes.labelcolor": INK,
        "axes.edgecolor": "#42525b",
        "axes.facecolor": BG,
        "figure.facecolor": BG,
        "savefig.facecolor": BG,
        "axes.unicode_minus": False,
        "font.size": 11,
    })


def mesh(ax: plt.Axes, data: dict) -> None:
    positions = np.asarray(data["positions"], dtype=float)
    indices = np.asarray(data["indices"], dtype=np.int64)
    colors = np.asarray(data["colors"], dtype=float)
    if not len(indices):
        return
    if not np.isfinite(positions).all() or indices.min() < 0 or indices.max() >= len(positions):
        raise ValueError("Invalid native overlay mesh")
    triangles = indices.reshape(-1, 3)
    polygons = positions[triangles]
    facecolors = colors[triangles[:, 0]] / 255.0
    ax.add_collection(PolyCollection(polygons, facecolors=facecolors, edgecolors="none", antialiaseds=False, zorder=5))


def base(ax: plt.Axes, view: dict, directory: Path) -> None:
    width, height = view["size"]
    reference = view.get("reference_relief")
    if reference:
        image = plt.imread(directory / reference)
        ax.imshow(image, extent=(0, width, height, 0), interpolation="bilinear", zorder=0)
    if view.get("graticule"):
        ax.add_collection(LineCollection(view["graticule"], colors="#9fb8bb", alpha=0.14, linewidths=0.5, zorder=1))
    ax.set_xlim(0, width)
    ax.set_ylim(height, 0)
    ax.set_aspect("equal")
    ax.set_xticks([])
    ax.set_yticks([])
    for spine in ax.spines.values():
        spine.set_linewidth(0.7)


def first(mapping: dict, *names: str, default=0):
    for name in names:
        if name in mapping:
            return mapping[name]
    return default


def resource_labels(ax: plt.Axes, snapshot: dict) -> None:
    for label in snapshot.get("labels", []):
        position = first(label, "position", "anchor", default=None)
        text = first(label, "text_zh", "text", "name_zh", "name", default="")
        if position is not None and text:
            ax.text(*position, text, color=INK, fontsize=6.2, va="center", clip_on=True, zorder=8,
                    bbox={"facecolor": BG, "alpha": 0.66, "edgecolor": "none", "pad": 1.2})


def resources_figure(payload: dict, directory: Path) -> Path:
    data = payload["resources"]
    views = data["views"]
    fig = plt.figure(figsize=(18, 10.5), dpi=240)
    fig.text(0.045, 0.955, "WWO · 地理视图自然资源分布", fontsize=23, weight="bold")
    fig.text(0.045, 0.920, "1900 年开局  /  正式 Rust 图层与 Camera 投影  /  总览叠加", fontsize=11, color=MUTED)
    positions = [[0.045, 0.225, 0.435, 0.64], [0.520, 0.225, 0.435, 0.64]]
    titles = ["全球总览 · 以欧非亚半球为中心", "欧洲中景 · 同一资源数据与渲染器"]
    summaries = []
    for view, pos, title in zip(views, positions, titles):
        ax = fig.add_axes(pos)
        base(ax, view, directory)
        mesh(ax, view["mesh"])
        snapshot = view["snapshot"]
        resource_labels(ax, snapshot)
        stats = snapshot.get("stats", {})
        markers = first(stats, "drawn_markers", default=len(snapshot.get("markers", [])))
        visible = first(stats, "visible_records", "visible", default=markers)
        aggregate = first(stats, "aggregated_records", "clustered", default=0)
        labels = len(snapshot.get("labels", []))
        vertices = len(view["mesh"]["positions"])
        lod = first(stats, "lod", default="unknown")
        ax.set_title(title, loc="left", fontsize=13, pad=12, color=INK)
        caption = f"{lod}  |  {view['mpp']:,.0f} m/px  |  可见 {visible:,}  →  绘制 {markers:,} 个标记"
        ax.text(0, -0.055, caption, transform=ax.transAxes, fontsize=9.5, color=INK)
        ax.text(0, -0.095, f"聚合 {aggregate:,} 条  ·  标签 {labels}/{stats.get('label_budget', '—')}  ·  顶点 {vertices:,}",
                transform=ax.transAxes, fontsize=9, color=MUTED)
        summaries.append({"view":view["id"],"markers":markers,"vertices":vertices,"lod":lod})
    handles = []
    for index, item in enumerate(data.get("legend", [])):
        rgb = np.asarray(item["color"][:3]) / 255.
        counts = [view["snapshot"]["stats"].get("represented_kind_counts", [0] * 8)[index] for view in views]
        handles.append(Line2D([], [], marker="D", linestyle="none", markerfacecolor=rgb,
                              markeredgecolor=rgb, markersize=7, label=f"{item['name'][0]}  {counts[0]:,} / {counts[1]:,}"))
    fig.legend(handles=handles, loc="lower center", bbox_to_anchor=(0.5, 0.110), ncol=4,
               frameon=False, fontsize=10, handletextpad=0.6, columnspacing=2.4,
               title="图例数字：全球 / 欧洲的类别记录数（聚合内成员全部计入）", title_fontsize=9)
    fig.text(0.045, 0.075, "低饱和半透明覆盖；图层网格直接读取原生顶点。储量未知时保留未知，土地与资源禀赋按来源口径显示。", color=MUTED, fontsize=9)
    fig.text(0.045, 0.047, "参考背景：既有 ETOPO 地形包。此图为无头投影验收图，不代替 QWG 水岸、城市模型或实际游戏窗口验收。", color=MUTED, fontsize=9)
    path = directory / "wave9_a_geo_resources_overlay_preview.png"
    fig.savefig(path, dpi=240)
    plt.close(fig)
    print(json.dumps({"file":str(path),"size":[4320,2520],"views":summaries}, ensure_ascii=False))
    return path


def freight_routes(ax: plt.Axes, view: dict) -> None:
    for mode, color, alpha in [("Rail", RAIL, 0.24), ("Shipping", SEA, 0.30)]:
        paths = [path for route in view.get("routes", []) if route["mode"] == mode for path in route["paths"] if len(path) > 1]
        if paths:
            ax.add_collection(LineCollection(paths, colors=color, alpha=alpha, linewidths=0.55, zorder=2))


def freight_figure(payload: dict, directory: Path) -> Path:
    data = payload["freight"]
    fig = plt.figure(figsize=(21, 9.6), dpi=240)
    fig.text(0.035, 0.955, "WWO · 经济视图在途货运", fontsize=24, weight="bold")
    minute = data["minute"]
    fig.text(0.035, 0.918, f"连续运行 {payload['simulated_days']} 天  /  世界分钟 {minute:,}  /  同一时刻的三个 Camera 视口", color=MUTED, fontsize=12)
    positions = [[0.035, 0.27, 0.30, 0.59], [0.35, 0.27, 0.30, 0.59], [0.665, 0.27, 0.30, 0.59]]
    titles = ["美洲—大西洋 · 全球尺度", "欧洲—亚洲 · 全球尺度", "欧洲铁路与地中海 · 中景"]
    summaries = []
    for view, pos, title in zip(data["views"], positions, titles):
        ax = fig.add_axes(pos)
        base(ax, view, directory)
        freight_routes(ax, view)
        mesh(ax, view["mesh"])
        frame = view["snapshot"]
        stats = frame.get("stats", {})
        markers = frame.get("markers", [])
        warnings = frame.get("warnings", [])
        rail = sum(str(marker.get("kind", "")).lower() in ("rail", "train", "convoy", "land", "road") for marker in markers)
        ships = sum(str(marker.get("kind", "")).lower() in ("ship", "shipping", "sea", "ocean") for marker in markers)
        lod = first(frame, "lod", default=first(stats, "lod", default="unknown"))
        vertices = len(view["mesh"]["positions"])
        ax.set_title(title, loc="left", fontsize=12, pad=12)
        ax.text(0, -0.060, f"{lod}  |  标记 {len(markers):,}  ·  陆运 {rail:,}  /  货轮 {ships:,}",
                transform=ax.transAxes, fontsize=9.7, color=INK)
        ax.text(0, -0.105, f"警示段 {len(warnings):,}  ·  顶点 {vertices:,}  ·  聚合 {stats.get('aggregated_cargo', 0):,}  ·  剔除 {stats.get('culled_cargo', 0):,}",
                transform=ax.transAxes, fontsize=9.2, color=MUTED)
        summaries.append({"view":view["id"],"markers":len(markers),"warnings":len(warnings),"vertices":vertices,"stats":stats})
    legend = [
        Line2D([], [], marker="D", linestyle="none", color=RAIL, markersize=9, label="列车 / 陆运车队 + 方向箭头"),
        Line2D([], [], marker=">", linestyle="none", color=SEA, markersize=10, label="海运货轮 + 方向箭头"),
        Line2D([], [], linestyle="--", color=WARNING, linewidth=2, label="当前封锁 / 受阻 / 绕行航段"),
        Line2D([], [], color="#7a919a", linewidth=1, label="正式运输网络 / 源几何"),
    ]
    fig.legend(handles=legend, loc="lower center", bbox_to_anchor=(0.5, 0.163), ncol=4, frameon=False, fontsize=11, columnspacing=2)
    final = payload["daily"][-1]
    active = final.get("active_freight_legs", {})
    line = f"未交付宏观货批 {final['macro_lots']:,}  |  实际移动铁路航段 {active.get('Rail', 0):,}  |  实际移动海运航段 {active.get('Shipping', 0):,}"
    fig.text(0.035, 0.132, line, fontsize=11, color=INK)
    scenario = next(event for event in payload["scenario_events"] if event["kind"] == "explicit_acceptance_scenario")
    fig.text(0.035, 0.101, f"封锁验收情景：第{scenario['day']}天通过正式外交与海军命令令法国现有地中海舰队封锁英国苏伊士通道；使用真实开局煤储备，无资源注入。", fontsize=9.2, color=MUTED)
    fig.text(0.035, 0.073, "标识大小由实际载货量分级；聚合标识代表同格货批。所有标识、箭头、警示来自 Rust Mesh，不由 Python 虚构或移动。", fontsize=9.2, color=MUTED)
    fig.text(0.035, 0.045, "路线沿现有运输图几何；服务关系端点不冒充精测轨迹。背景为既有 ETOPO 参考，非 GPU / QWG / 城市模型实机截图。", fontsize=9.2, color=MUTED)
    path = directory / "wave9_a_econ_in_transit_freight_preview.png"
    fig.savefig(path, dpi=240)
    plt.close(fig)
    print(json.dumps({"file":str(path),"size":[5040,2304],"views":summaries}, ensure_ascii=False))
    return path


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    payload = json.loads((args.directory / "wave9_overlay_projection.json").read_text(encoding="utf-8"))
    if payload["schema"] != "wwo_wave9_actual_overlay_projection_v1" or payload["simulated_days"] != 180:
        raise ValueError("Expected a native 180-day Wave9 projection export")
    global RAIL, SEA, WARNING
    palette = payload["freight"]["palette"]
    RAIL, SEA, WARNING = (tuple(np.asarray(palette[key][:3]) / 255.) for key in ("train", "ship", "warning"))
    setup_font()
    resources_figure(payload, args.directory)
    freight_figure(payload, args.directory)


if __name__ == "__main__":
    main()

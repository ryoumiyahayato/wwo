"""Render the measured coverage comparison and a six-continent catalogue sample."""
import argparse
import json
import textwrap
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib import font_manager

ROOT = Path(__file__).resolve().parents[2]
WORLD = ROOT / "data/world_map"
HIST = WORLD / "historical"
INK, BLUE, ORANGE = "#152c3b", "#126b74", "#b66f41"

def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))

def keyed(file, collection, field="id"):
    return {v[field]: v for v in read(file)[collection]}

def charts(before, after, out):
    labels = list(after)
    short = ["政区与城市", "港口与干线", "人物与职衔", "企业与组织", "商品与配方", "科技树", "事件与枚举"]
    fig, axes = plt.subplots(1, 2, figsize=(13, 6.5))
    for ax, title, metric in zip(axes, ["中文完整度（%）", "原始标识泄漏（处）"],
                                [lambda x: 100*x["ok"]/x["total"], lambda x: x["raw_id"]]):
        for offset, series, color, tag in [(-.18, before, ORANGE, "清洗前"), (.18, after, BLUE, "清洗后")]:
            bars = ax.barh([i+offset for i in range(7)], [metric(series[k]) for k in labels],
                           height=.31, color=color, label=tag)
            ax.bar_label(bars, fmt="%.1f" if "%" in title else "%.0f", padding=4, fontsize=9)
        ax.set_yticks(range(7), short)
        ax.invert_yaxis()
        ax.spines[["top","right","left"]].set_visible(False)
        ax.margins(x=.18)
        ax.set_title(title, loc="left", fontsize=14)
        ax.legend(loc="upper center", bbox_to_anchor=(.5,-.07), ncol=2, frameon=False)
    fig.suptitle("世界资料中文展示审计", x=.04, ha="left", fontsize=23, color=INK)
    fig.text(.04,.035,"按字段和可静态识别的展示分支计数。空值、纯外文均计入完整度缺口，另列原始标识泄漏。")
    fig.subplots_adjust(left=.13,right=.97,bottom=.18,top=.83,wspace=.38)
    fig.savefig(out/"wave8_b_zh_coverage_before_after.png", dpi=200)
    plt.close(fig)

def card(out):
    states = keyed(HIST/"political_units_1900.json","units")
    offices = keyed(HIST/"government_offices_1900.json","governments","polity")
    firms = keyed(HIST/"industrial_enterprises_1900.json","sites","key")
    orgs = keyed(HIST/"civic_organizations_1900.json","organizations")
    events = keyed(HIST/"events_1900.json","events")
    ports = keyed(WORLD/"ports.json","ports")
    rails = keyed(WORLD/"rail_segments.json","segments")
    goods = keyed(ROOT/"data/alpha/commodity_market_1900.json","commodities","commodity_id")
    tech = read(HIST/"tech_tree_1900.json")["technologies"]
    def office(key):
        person = offices[key]["members"][0]
        return person["name"]+" · "+person["title"]
    def event(key):
        e = events[key]
        return e["first_day"][:4]+" 年 · "+e["title"]
    rows = [
        ("亚洲","empire_of_japan",[("人物与职衔",office("empire_of_japan")),("港口",ports["port_yokohama"]["name"]),("企业",firms["mitsubishi_goshi"]["name"])]),
        ("欧洲","country_fra",[("铁路",rails["rail_paris_rouen"]["name"]),("商品",goods["pig_iron"]["name_zh"]),("科技",tech["ironworks"]["name"])]),
        ("非洲","ethiopian_empire",[("人物与职衔",office("ethiopian_empire")),("政治组织",orgs["organization:civic_et_taytu"]["name_zh"]),("历史事件",event("dire_dawa_train"))]),
        ("北美洲","united_states_1900",[("人物与职衔",office("united_states_1900")),("企业",firms["carnegie_steel"]["name"]),("历史事件",event("us_census_preparation"))]),
        ("南美洲","brazil_1900",[("人物与职衔",office("brazil_1900")),("商业组织",orgs["organization:civic_br_acrj"]["name_zh"]),("港口",ports["port_rio_de_janeiro"]["name"])]),
        ("大洋洲","cshapes_gw_901",[("殖民政区",states["cshapes_gw_901"]["name_zh"]),("港口",ports["port_sydney"]["name"]),("后续事件",event("australian_federation"))]),
    ]
    fig, axs = plt.subplots(3,2,figsize=(14,10))
    fig.suptitle("六大洲 · 开局世界译名抽样",x=.05,ha="left",fontsize=24,color=INK)
    for ax,(region,state,items) in zip(axs.flat, rows):
        ax.axis("off")
        ax.text(.02,.91,region,transform=ax.transAxes,color=BLUE,fontsize=13)
        ax.text(.02,.70,states[state]["name_zh"],transform=ax.transAxes,color=INK,fontsize=20)
        for i,(key,value) in enumerate(items):
            y=.48-.18*i
            ax.text(.02,y,key,transform=ax.transAxes,color="#52646d",fontsize=10)
            ax.text(.24,y,"\n".join(textwrap.wrap(value,26)),transform=ax.transAxes,color=INK,fontsize=12)
        ax.plot([.02,.96],[.02,.02],transform=ax.transAxes,color="#a9bcbf",lw=.8)
    fig.text(.05,.025,"取自正式目录。事件显示触发窗口起始年份，企业、商品和技术为各目录的独立展示样本。")
    fig.subplots_adjust(left=.04,right=.98,top=.91,bottom=.065,hspace=.14,wspace=.12)
    fig.savefig(out/"wave8_b_sample_entities_audit_card.png",dpi=200)
    plt.close(fig)

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--out", type=Path, default=ROOT/"local-artifacts/world-data-audit/wave8")
    args = parser.parse_args()
    fonts = {f.name for f in font_manager.fontManager.ttflist}
    families = [f for f in ("Noto Sans CJK SC","Noto Sans CJK JP","Microsoft YaHei","SimHei") if f in fonts]
    if not families:
        raise SystemExit("Install a CJK font before rendering")
    plt.rcParams["font.family"] = families
    args.out.mkdir(parents=True,exist_ok=True)
    charts(read(args.before)["summary"],read(args.after)["summary"],args.out)
    card(args.out)

if __name__ == "__main__":
    main()

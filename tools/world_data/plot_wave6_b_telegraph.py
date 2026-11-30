"""Render the 120-day newspaper audit from the native dispatch export."""
import argparse
import json
import os
import textwrap
from collections import Counter
from datetime import date, timedelta
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib import font_manager as fm

SECTIONS = {"Diplomacy": ("外交政局", "#365e73"), "Economy": ("商情金融", "#be8e46"),
            "Military": ("战报军情", "#944441"), "Science": ("科工突破", "#568276"),
            "Society": ("社会工潮", "#777184")}
INK, PAPER, RED = "#26221d", "#f8f3e7", "#923d32"
OUT = Path("local-artifacts/world-data-audit/wave6")


def fonts():
    if path := os.environ.get("WWO_TELEGRAPH_FONT"):
        fm.fontManager.addfont(path)
    available = {f.name for f in fm.fontManager.ttflist}
    for name in ("Noto Serif CJK SC", "Noto Serif CJK JP", "Source Han Serif SC", "SimSun", "Microsoft YaHei", "DengXian", "Yu Mincho"):
        if name in available:
            plt.rcParams.update({"font.family": name, "axes.unicode_minus": False, "text.color": INK})
            return
    raise RuntimeError("Install a CJK font (e.g. Noto Serif CJK SC) to render the acceptance pages")


def volume(rows, first, last, out):
    days = list(range(first, last + 1))
    counts = Counter((r["day"], r["section"]) for r in rows)
    rank = Counter(r["importance"] for r in rows)
    fig, (ax, mix) = plt.subplots(2, 1, figsize=(13, 7.1), gridspec_kw={"height_ratios": [4, 1]})
    fig.subplots_adjust(left=.08, right=.96, top=.80, bottom=.10, hspace=.64)
    fig.patch.set_facecolor(PAPER)
    fig.text(.08,.915,"世界电讯报  /  发稿统计", fontsize=23, weight="bold")
    fig.text(.08,.855,f"连续 {len(days)} 日　｜　实发 {len(rows)} 则　｜　无电 {sum(not any(counts[d,s] for s in SECTIONS) for d in days)} 日",
             fontsize=12)
    base = [0] * len(days)
    for key,(label,color) in SECTIONS.items():
        n = [counts[d,key] for d in days]
        ax.bar(days,n,.90,bottom=base,label=label,color=color)
        base = [a+b for a,b in zip(base,n)]
    ax.set(xlim=(first-1,last+1), ylabel="当日发稿（则）", xlabel="游戏日期")
    ticks = [first]+list(range(((first // 20) + 1)*20,last+1,20))
    ax.set_xticks(ticks, [(date(1900,1,1)+timedelta(days=t)).strftime("%m/%d") for t in ticks])
    ax.set_axisbelow(True)
    ax.grid(axis="y",alpha=.22)
    ax.legend(ncol=5,frameon=False,loc="upper right")
    ax.set_facecolor(PAPER)
    for side in ("top","right"):
        ax.spines[side].set_visible(False)
    left = 0
    for k,label,col in (("Headline","头版头条",RED),("Brief","要闻简讯","#625e58")):
        n = rank[k]
        if n:
            mix.barh([0],[n],left=left,color=col,height=.52)
            mix.text(left+n/2,0,f"{label}  {n} 则  ·  {n/len(rows):.0%}",ha="center",va="center",color="white",fontsize=12)
        left += n
    mix.set(xlim=(0,len(rows)),ylim=(-.38,.38))
    mix.set_axis_off()
    fig.savefig(out/"wave6_b_telegraph_volume_and_categories.png",dpi=210)
    plt.close(fig)


def frontpage(rows, last_day, out):
    # Retrospective special edition. Every dateline and article retains its own filing date.
    selected = []
    for key in ("Military", "Diplomacy", "Economy", "Science", "Society"):
        candidates = [r for r in rows if r["section"] == key]
        preferred = {"Military": "battle:", "Diplomacy": "telegraph_peace", "Economy": "bankruptcy:"}.get(key)
        if preferred:
            candidates = [r for r in candidates if r["source_id"].startswith(preferred)] or candidates
        selected.append(max(candidates, key=lambda r:(r["importance"]=="Headline", r["day"])))
    fig = plt.figure(figsize=(10.6,12.6),facecolor=PAPER)
    def txt(x,y,s,size,**kw):
        return fig.text(x,y,s,fontsize=size,va="top",**kw)
    def rule(y, lw=1, x=.065, end=.935):
        fig.add_artist(plt.Line2D([x,end],[y,y],transform=fig.transFigure,color=INK,lw=lw))
    rule(.958,2)
    txt(.5,.95,"世 界 电 讯 报",39,ha="center",weight="bold")
    issue = date(1900, 1, 1) + timedelta(days=last_day)
    txt(.065,.878,"各埠来电汇刊",13,color=RED)
    txt(.935,.878,f"公历 {issue.year} 年 {issue.month} 月 {issue.day} 日　·　各埠电讯选刊",12,ha="right")
    rule(.851,2)
    rule(.847,.6)
    lead,*rest=selected
    def stamp(r):
        return f'{r["dateline"]}　｜　{r["date"]}　｜　{SECTIONS[r["section"]][0]}'
    txt(.065,.82,stamp(lead),13,color=RED)
    txt(.065,.782,"\n".join(textwrap.wrap(lead["title"],24)),27,weight="bold")
    txt(.065,.69,"\n".join(textwrap.wrap(lead["summary"],38)),15,linespacing=1.55)
    rule(.603,1.2)
    for i,r in enumerate(rest):
        x=.065+(i%2)*.453
        y=.58-(i//2)*.239
        txt(x,y,stamp(r),10,color=RED)
        txt(x,y-.038,"\n".join(textwrap.wrap(r["title"],13)),16,weight="bold",linespacing=1.26)
        txt(x,y-.113,"\n".join(textwrap.wrap(r["summary"],20)),11.5,linespacing=1.58)
    fig.add_artist(plt.Line2D([.5,.5],[.118,.586],transform=fig.transFigure,color=INK,lw=.6))
    rule(.359,.6)
    rule(.10,1.1)
    txt(.065,.083,"本期所收各电，均依原发日期刊载。",11)
    txt(.935,.083,"世界电讯报馆　编印",11,ha="right")
    fig.savefig(out/"wave6_b_telegraph_frontpage_sample.png",dpi=210)
    plt.close(fig)
    for r in selected:
        print(json.dumps(r,ensure_ascii=True))


if __name__ == "__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input",type=Path,default=OUT/"wave6_b_telegraph_dispatches.json")
    parser.add_argument("--out",type=Path,default=OUT)
    args=parser.parse_args()
    data=json.loads(args.input.read_text(encoding="utf-8"))
    rows=data["dispatches"]
    args.out.mkdir(parents=True,exist_ok=True)
    fonts()
    volume(rows,data["first_day"],data["last_day"],args.out)
    frontpage(rows,data["last_day"],args.out)

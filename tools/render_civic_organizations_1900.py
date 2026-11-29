#!/usr/bin/env python3
"""Reproduce task 2-A acceptance figures from validated formal data only."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import math
import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
from matplotlib import font_manager
from matplotlib.collections import PolyCollection
from matplotlib.lines import Line2D
from matplotlib.patches import Patch
from matplotlib.transforms import offset_copy
from validate_civic_organizations_1900 import ROOT, HISTORICAL, GROUPS, TRACKS, read, validate_schema, validate_ids

LABELS = ['政党', '工会', '财团/商会', '政治派系', '秘密/地下']
COLORS = dict(zip(LABELS, ['#3765ad', '#cf7043', '#3b8b79', '#9270ac', '#b84b65']))
CONTINENTS = {'Europe': '欧洲', 'Asia': '亚洲', 'Africa': '非洲',
              'North America': '北美洲', 'South America': '南美洲', 'Oceania': '大洋洲'}
MAJORS = ['british_isles_1900', 'country_fra', 'german_empire', 'russian_empire', 'qing_empire',
          'empire_of_japan', 'united_states_1900', 'austria_hungary', 'kingdom_of_italy',
          'ottoman_empire', 'kingdom_of_spain', 'argentina_1900']
MAJOR_NAMES = ['英国', '法国', '德国', '俄国', '清帝国', '日本', '美国', '奥匈帝国', '意大利', '奥斯曼', '西班牙', '阿根廷']


def setup_font():
    fonts = {f.name for f in font_manager.fontManager.ttflist}
    for name in ['Noto Sans CJK JP', 'Noto Sans CJK SC', 'Microsoft YaHei', 'SimHei']:
        if name in fonts:
            plt.rcParams['font.family'] = name
            break
    else:
        raise RuntimeError('Install Noto Sans CJK or another supported Chinese font before rendering')
    plt.rcParams.update({'axes.unicode_minus': False, 'font.size': 11, 'figure.facecolor': '#f8fafc',
                         'axes.facecolor': '#f8fafc', 'text.color': '#23334a', 'axes.labelcolor': '#23334a'})


def stack(ax, sets, names, title):
    left = [0] * len(sets)
    for group in LABELS:
        vals = [sum(GROUPS[r['organization_kind']] == group for r in rows) for rows in sets]
        ax.barh(names, vals, left=left, height=.65, color=COLORS[group], label=group)
        for i, (n, start) in enumerate(zip(vals, left)):
            if n >= 2:
                ax.text(start+n/2, i, str(n), ha='center', va='center', color='white', fontsize=10)
        left = [a+b for a, b in zip(left, vals)]
    for i, total in enumerate(left):
        ax.text(total+.28, i, str(total), va='center', weight='bold')
    ax.invert_yaxis()
    ax.set_xlim(0, max(left)*1.15)
    ax.set_title(title, loc='left', fontsize=15, pad=16, weight='bold')
    ax.set_xlabel('组织数（不是成员数）')
    ax.spines[['top', 'right', 'left']].set_visible(False)
    ax.tick_params(axis='y', length=0)
    ax.xaxis.grid(True, alpha=.13)
    ax.set_axisbelow(True)


def country_chart(rows, stats, out):
    fig = plt.figure(figsize=(18, 12))
    gs = fig.add_gridspec(2, 2, height_ratios=[1, .36], width_ratios=[1.08, 1],
                          left=.08, right=.96, top=.83, bottom=.12, wspace=.25, hspace=.35)
    stack(fig.add_subplot(gs[0, 0]), [[r for r in rows if r['polity'] == p] for p in MAJORS],
          MAJOR_NAMES, '主要国家 · 正式组织载体')
    stack(fig.add_subplot(gs[0, 1]), [[r for r in rows if r['continent'] == c] for c in CONTINENTS],
          list(CONTINENTS.values()), f"六大洲 · 含补充属地，总计 {stats['organizations']}")
    ax = fig.add_subplot(gs[1, :]); ax.axis('off')
    table_rows = []
    for track, label in zip(TRACKS, ['党魁', '实业家', '革命']):
        table_rows.append([label, str(stats['career_carriers'][track]),
                           f"{stats['career_sovereigns'][track]} / 53", '6 / 6'])
    table = ax.table(cellText=table_rows, colLabels=['路线载体', '可挂接组织数', '有该路线的主权国', '六大开局国覆盖'],
                     cellLoc='center', loc='center', bbox=[.05, .02, .90, .87])
    table.auto_set_font_size(False);table.set_fontsize(12)
    for (r, c), cell in table.get_celld().items():
        cell.set_edgecolor('#dce2eb')
        cell.set_facecolor('#e5edf5' if r == 0 else '#ffffff')
        if r == 0:cell.set_text_props(weight='bold')
    fig.text(.07, .95, '1900 年全球非政府组织生态', fontsize=26, weight='bold')
    fig.text(.07, .91, 'WWO · 第 2 波 / 2-A     |     正式开局 1900-01-01', fontsize=13, color='#607085')
    fig.text(.95, .95, f"{stats['organizations']} 个组织    53 / 53 主权国（100%）", ha='right', fontsize=16, weight='bold')
    fig.text(.95, .91, f"另含 5 个属地政体 · {stats['bound_historical_people']} 位已绑定历史人物", ha='right', fontsize=12)
    fig.legend(handles=[Patch(color=COLORS[g], label=g) for g in LABELS], loc='upper center', bbox_to_anchor=(.5,.89), ncol=5, frameon=False)
    fig.text(.07, .065, '口径：财团+辛迪加合并；秘密结社+地下组织合并。两张条形图分别汇总，不能相加。路线可能重叠。', fontsize=11)
    fig.text(.07, .035, '可达性指有正式组织载体及登记接口，不代表完整职业玩法已实现。成员估计不作为人口或资产生成指令。', fontsize=11, color='#607085')
    fig.savefig(out/'wave2_a_orgs_by_country_and_kind.png', dpi=240)
    plt.close(fig)


def polygons():
    features = read(ROOT, 'cshapes_1900_snapshot.json')['features']
    result = []
    for feature in features:
        geom = feature['geometry']
        poly = geom['coordinates'] if geom['type'] == 'MultiPolygon' else [geom['coordinates']]
        for rings in poly:
            ring = rings[0]
            if max(p[0] for p in ring)-min(p[0] for p in ring) < 180:
                result.append(ring)
    return result


def draw_map(ax, rows, boundaries, extent, title, small=False):
    ax.set_facecolor('#e7f0f5')
    ax.add_collection(PolyCollection(boundaries, facecolors='#f5f3e9', edgecolors='#adb9c3', linewidths=.30))
    ax.set_xlim(extent[:2]);ax.set_ylim(extent[2:]);ax.set_aspect('auto')
    ax.grid(alpha=.16, linewidth=.5)
    ax.tick_params(labelsize=8)
    ax.set_title(title, loc='left', fontsize=14, weight='bold', pad=10)
    grouped=defaultdict(Counter)
    for r in rows:
        x,y = r['location']['longitude'],r['location']['latitude']
        if extent[0]<=x<=extent[1] and extent[2]<=y<=extent[3]:
            grouped[(x,y)][(GROUPS[r['organization_kind']],r['legality'])]+=1
    markers={'legal':'o','semi_legal':'D','underground':'^'}
    for (x,y), groups in grouped.items():
        ax.scatter([x],[y],s=4,color='#657582',zorder=3)
        for i,((kind,legal),n) in enumerate(sorted(groups.items())):
            angle=2*math.pi*i/max(len(groups),1)
            radius=(7 if small else 9) if len(groups)>1 else 0
            trans=offset_copy(ax.transData,fig=ax.figure,x=radius*math.cos(angle),y=radius*math.sin(angle),units='points')
            ax.scatter([x],[y],s=(20 if small else 26)*n,c=[COLORS[kind]],marker=markers[legal],
                       edgecolors='#23334a' if legal=='underground' else 'white',linewidths=.6,
                       alpha=.9,transform=trans,zorder=5)
            if n>=3:
                ax.text(x,y,str(n),transform=trans,ha='center',va='center',fontsize=7,color='white',zorder=6)


def map_chart(rows, stats, out):
    fig = plt.figure(figsize=(20, 14))
    gs=fig.add_gridspec(2,3,height_ratios=[1.5,1],left=.045,right=.965,top=.85,bottom=.12,hspace=.22,wspace=.13)
    boundaries=polygons()
    draw_map(fig.add_subplot(gs[0,:]),rows,boundaries,(-180,180,-58,78),'全球 · 首府政区 / 活动城市锚点',True)
    draw_map(fig.add_subplot(gs[1,0]),rows,boundaries,(-12,42,35,65),'欧洲 · 政党与工会网络')
    draw_map(fig.add_subplot(gs[1,1]),rows,boundaries,(95,148,15,48),'东亚 · 秘密结社与官商集团')
    draw_map(fig.add_subplot(gs[1,2]),rows,boundaries,(-127,-30,-55,52),'美洲 · 政党与工商组织')
    fig.text(.045,.96,'1900 年全球非政府组织分布',fontsize=27,weight='bold')
    fig.text(.045,.925,f"{stats['organizations']} 个正式组织 · 58 个政体 · 53 个主权国家全覆盖",fontsize=14,color='#607085')
    handles=[Line2D([0],[0],marker='o',ls='',color=COLORS[g],label=g,markersize=9) for g in LABELS]
    handles += [Line2D([0],[0],marker=m,ls='',color='#64748b',label=t,markersize=8)
                for m,t in [('o','合法'),('D','半合法'),('^','地下')]]
    fig.legend(handles=handles,loc='upper center',bbox_to_anchor=(.50,.91),ncol=8,frameon=False,fontsize=11)
    fig.text(.045,.072,'符号颜色＝五类组织；形状＝开局法律状态；面积＝同城同类同状态的组织数。共济会等秘密结社可能合法。',fontsize=11)
    fig.text(.045,.047,'同城符号仅作显示偏移，灰点保留原锚点。首府锚点不宣称精确总部；政区回退已在数据逐项标注。',fontsize=11)
    fig.text(.045,.022,'底图：仓库正式 CShapes 1900-03-12 快照（组织截点为 1900-01-01）；不使用旧原型组织或现代国界。',fontsize=10,color='#607085')
    fig.savefig(out/'wave2_a_global_org_map.png',dpi=240)
    plt.close(fig)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output',type=Path,default=ROOT/'local-artifacts/world-data-audit/wave2')
    args=parser.parse_args();args.output.mkdir(parents=True,exist_ok=True)
    data=read(ROOT,'civic_organizations_1900.json');validate_schema(data);stats=validate_ids(data)
    setup_font();country_chart(data['organizations'],stats,args.output);map_chart(data['organizations'],stats,args.output)
    for name in ['wave2_a_orgs_by_country_and_kind.png','wave2_a_global_org_map.png']:
        print(args.output/name)


if __name__=='__main__':
    main()

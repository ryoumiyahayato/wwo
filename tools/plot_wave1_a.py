#!/usr/bin/env python3
"""Rebuild the two high-resolution Wave 1-A acceptance plots from audited data.

Requires matplotlib and a Chinese font (Noto Sans CJK by default).
Run: python tools/plot_wave1_a.py [--font /path/to/chinese-font.ttf]
"""
import argparse
from collections import Counter
from pathlib import Path

import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
from matplotlib import font_manager
from matplotlib.patches import Patch, Polygon
from matplotlib.collections import PatchCollection
import numpy as np

from audit_wave1_a import audit, ROOT, read_json
from wave1_a_contracts import META, CONTINENTS, SECTORS

COLORS = dict(zip(CONTINENTS, ['#4477AA', '#EE7733', '#228833', '#AA3377', '#33AABB', '#BB8866']))

def render(root=ROOT, output=None, font=None):
    report = audit(root)
    if not report['id_validation']['passed'] or not report['numeric_targets_met']:
        raise ValueError('Refusing to chart data that failed the full Wave 1-A audit')
    meta = read_json(root, META)
    if font:
        font_manager.fontManager.addfont(str(font))
        family = font_manager.FontProperties(fname=str(font)).get_name()
    else:
        family = next((name for name in ['Noto Sans CJK JP', 'Noto Sans CJK SC', 'WenQuanYi Zen Hei', 'Microsoft YaHei']
                       if any(f.name == name for f in font_manager.fontManager.ttflist)), None)
        if not family: raise RuntimeError('Install a Chinese font or pass --font; missing glyphs are not acceptable')
    plt.rcParams.update({'font.family': family, 'axes.unicode_minus': False, 'font.size': 11,
                         'axes.spines.top': False, 'axes.spines.right': False, 'figure.facecolor': '#F7F9FC',
                         'savefig.facecolor': '#F7F9FC'})
    out = output or root / 'local-artifacts/world-data-audit/wave1'
    out.mkdir(parents=True, exist_ok=True)
    figures = report['coverage']['figures_by_polity']
    before = meta['baseline']['figures_by_polity']
    polities = meta['polities']
    ordered = sorted(figures, key=lambda p: (p == 'south_african_republic', CONTINENTS.index(polities[p]['continent']), -figures[p], p))
    fig, ax = plt.subplots(figsize=(14, 21))
    fig.subplots_adjust(left=.33, right=.94, bottom=.065, top=.88)
    y = np.arange(len(ordered))
    values = [figures[p] for p in ordered]
    ax.barh(y, values, color=[COLORS[polities[p]['continent']] for p in ordered], height=.72)
    ax.barh(y, [before.get(p, 0) for p in ordered], color='#263445', height=.15, label='扩容前人物数')
    labels = [polities[p]['name'] + (' 〔交战国，另计〕' if p == 'south_african_republic' else '') for p in ordered]
    ax.set_yticks(y, labels, fontsize=11)
    ax.invert_yaxis()
    for i, value in enumerate(values): ax.text(value+.12, i, str(value), va='center', fontsize=11, weight='bold')
    ax.set_xlim(0, max(values)+1.2)
    ax.set_xticks(range(max(values)+1))
    ax.set_xlabel('开局人物数（JSON 名单 + 既有 Rust 内嵌人物）', labelpad=12)
    ax.set_axisbelow(True); ax.xaxis.grid(True, color='#DDE3EA', linewidth=.7)
    ax.spines['left'].set_visible(False); ax.spines['bottom'].set_color('#BAC4D0')
    ax.tick_params(axis='y', length=0, pad=12)
    ax.axhline(len(ordered)-1.5, color='#9CAABD', linestyle='--', linewidth=1)
    fig.text(.06, .965, 'WWO · 1900 年开局历史人物扩容', fontsize=24, weight='bold', color='#142C48')
    fig.text(.06, .936, f"{sum(figures.values())} 位人物  ·  54 个政体  ·  主权国家零空缺", fontsize=17, color='#36516E')
    fig.text(.06, .907, '扩容前：19/53 主权国家（35.8%）+ 南非共和国 = 20 政体\n'
             '扩容后：53/53 主权国家（100%）+ 南非共和国 = 54 政体', fontsize=12, linespacing=1.6)
    handles = [Patch(color=COLORS[c], label=c) for c in CONTINENTS if any(v['continent']==c for v in polities.values())]
    handles.append(Patch(color='#263445', label='细条：扩容前'))
    fig.legend(handles=handles, loc='upper right', bbox_to_anchor=(.955,.943), ncol=3, frameon=False, fontsize=11)
    fig.text(.06, .025, '口径：沿用仓库 53 国注册名单；南非共和国单列。俄罗斯按欧洲、奥斯曼按亚洲归组。\n'
             '仅计体制内在任人物；不含在野革命家、反对党领袖及独立实业家。驻地是注册节点代理。', fontsize=10, color='#53657C')
    path1 = out / 'wave1_a_53_countries_figures.png'
    fig.savefig(path1, dpi=240); plt.close(fig)

    sites = meta['sites']
    matrix = np.array([[sum(m['continent']==c and m['sector']==s for m in sites.values()) for s in SECTORS] for c in CONTINENTS])
    fig = plt.figure(figsize=(18, 13))
    grid = fig.add_gridspec(2, 2, height_ratios=[1, 1.85], width_ratios=[4.4, 1], hspace=.27, wspace=.17)
    fig.subplots_adjust(left=.075, right=.95, bottom=.14, top=.86)
    heat = fig.add_subplot(grid[0,0])
    heat.imshow(matrix, cmap='Blues', vmin=0, vmax=max(1,matrix.max()), aspect='auto')
    heat.set_xticks(range(len(SECTORS)), SECTORS, fontsize=12)
    heat.set_yticks(range(len(CONTINENTS)), CONTINENTS, fontsize=12)
    heat.tick_params(length=0, pad=10)
    for i in range(6):
        for j in range(7): heat.text(j,i,str(matrix[i,j]),ha='center',va='center',fontsize=16,weight='bold',color='white' if matrix[i,j]>matrix.max()*.5 else '#18344F')
    heat.set_title('六大洲 × 七类实体行业（单位：家）', loc='left', fontsize=16, pad=18)
    totals = fig.add_subplot(grid[0,1]); totals.axis('off')
    totals.text(0,1,'各洲合计',fontsize=16,weight='bold',va='top')
    for i,c in enumerate(CONTINENTS): totals.text(0,.80-i*.12,f'{c}  {matrix[i].sum():>2} 家',fontsize=14,color=COLORS[c])
    ax = fig.add_subplot(grid[1,:])
    coast = read_json(root, 'data/world_map/world_coastlines.json')
    polygons = [Polygon(poly['outer'], closed=True) for feature in coast['features'] for poly in feature['polygons']]
    ax.add_collection(PatchCollection(polygons,facecolor='#E0E6EC',edgecolor='#BBC7D3',linewidth=.35,zorder=1))
    palette = ['#444D8D','#EE7733','#0077BB','#CC3311','#009988','#AA3377','#997700']
    markers = ['o','s','^','D','P','v','X']
    for sector,color,marker in zip(SECTORS,palette,markers):
        rows = [m for m in sites.values() if m['sector']==sector]
        ax.scatter([m['lon'] for m in rows],[m['lat'] for m in rows],s=60,marker=marker,c=color,edgecolors='white',linewidths=.6,alpha=.88,zorder=3,label=f'{sector}（{len(rows)}）')
    ax.set_xlim(-180,180);ax.set_ylim(-60,80)
    ax.set_xticks(np.arange(-180,181,60));ax.set_yticks(np.arange(-60,81,30))
    ax.grid(alpha=.3,linewidth=.6);ax.set_facecolor('#F0F6FB')
    ax.set_xlabel('经度');ax.set_ylabel('纬度');ax.set_aspect('equal',adjustable='box')
    ax.set_title('全球厂址与运输经营站 · 同城点位允许重叠',loc='left',fontsize=16,pad=14)
    handles, labels = ax.get_legend_handles_labels()
    fig.legend(handles, labels, loc='upper center',bbox_to_anchor=(.55,.10),ncol=7,frameon=False,fontsize=10)
    fig.text(.075,.952,'WWO · 1900 年实体企业分布',fontsize=25,weight='bold',color='#142C48')
    fig.text(.075,.91,f'8 → {len(sites)} 家  ·  六大洲全覆盖  ·  七类实体行业  ·  银行另期接入',fontsize=17,color='#36516E')
    fig.text(.075,.022,'厂址为近似地理点，洲别按厂址归属（巴库计亚洲）。底图为现代海岸轮廓，仅用于定位。\n'
             '矿冶含冶炼与炼油；农产加工承接农业原料。产能、库存及配方均为游戏校准，不表示历史实测产量。',fontsize=10,color='#53657C')
    path2 = out / 'wave1_a_enterprises_distribution.png'
    fig.savefig(path2,dpi=240);plt.close(fig)
    return path1,path2

if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root',type=Path,default=ROOT)
    parser.add_argument('--output',type=Path)
    parser.add_argument('--font',type=Path)
    args=parser.parse_args()
    for path in render(args.root,args.output,args.font): print(path)

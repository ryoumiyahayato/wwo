#!/usr/bin/env python3
"""Validate the real 1900 opening and render the two Wave 1-D acceptance PNGs.

Run from any directory: python tools/world_data/audit_wave1_d_diplomacy.py
Use --no-plots for dependency-free validation; plots require numpy + matplotlib.
IDs come from the dated political registry using OpeningGovernments::load rules,
not from the incomplete list of literal IDs occurring in the two Rust files.
"""
from __future__ import annotations

import argparse
from collections import Counter
import json
import math
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]
HISTORICAL = ROOT / 'data/world_map/historical'
RUST = ROOT / 'rust/strategic-host/src'
OUT = ROOT / 'local-artifacts/world-data-audit/wave1'
DATE = '1900-01-01'
PREFIX = 'organization:gov_'

# Presentation metadata only. Never used as an alternative legal-ID registry.
# Russia is grouped with Europe; the Ottoman Empire with Asia for readability.
GROUPS = {
    'Europe': [
        ('british_isles_1900', 'UK', 'United Kingdom'),
        ('country_fra', 'FR', 'France'), ('german_empire', 'DE', 'Germany'),
        ('austria_hungary', 'AH', 'Austria-Hungary'),
        ('kingdom_of_italy', 'IT', 'Italy'), ('russian_empire', 'RU', 'Russia'),
        ('kingdom_of_portugal', 'PT', 'Portugal'), ('kingdom_of_spain', 'ES', 'Spain'),
        ('kingdom_of_belgium', 'BE', 'Belgium'), ('kingdom_of_netherlands', 'NL', 'Netherlands'),
        ('grand_duchy_of_luxembourg', 'LU', 'Luxembourg'),
        ('swiss_confederation', 'CH', 'Switzerland'),
        ('sweden_norway_union', 'SN', 'Sweden-Norway'),
        ('kingdom_of_denmark', 'DK', 'Denmark'),
        ('kingdom_of_romania', 'RO', 'Romania'), ('kingdom_of_serbia', 'RS', 'Serbia'),
        ('principality_of_montenegro', 'ME', 'Montenegro'),
        ('principality_of_bulgaria', 'BG', 'Bulgaria'), ('kingdom_of_greece', 'GR', 'Greece'),
    ],
    'Asia': [
        ('ottoman_empire', 'OT', 'Ottoman Empire'), ('qing_empire', 'QG', 'Qing Empire'),
        ('empire_of_japan', 'JP', 'Japan'), ('korean_empire', 'KR', 'Korea'),
        ('kingdom_of_siam', 'SI', 'Siam'), ('persia_qajar', 'PE', 'Persia'),
        ('emirate_of_afghanistan', 'AF', 'Afghanistan'),
        ('kingdom_of_nepal', 'NP', 'Nepal'), ('kingdom_of_bhutan', 'BT', 'Bhutan'),
        ('sultanate_of_muscat_oman', 'OM', 'Muscat & Oman'),
    ],
    'Africa': [
        ('ethiopian_empire', 'ET', 'Ethiopia'), ('republic_of_liberia', 'LI', 'Liberia'),
        ('moroccan_sultanate', 'MA', 'Morocco'), ('congo_free_state', 'CG', 'Congo Free State'),
        ('sultanate_of_zanzibar', 'ZN', 'Zanzibar'),
        ('south_african_republic', 'SAR', 'South African Republic'),
        ('orange_free_state', 'OFS', 'Orange Free State'),
    ],
    'North America': [
        ('united_states_1900', 'US', 'United States'), ('mexican_republic', 'MX', 'Mexico'),
        ('guatemala_1900', 'GT', 'Guatemala'), ('honduras_1900', 'HN', 'Honduras'),
        ('el_salvador_1900', 'SV', 'El Salvador'), ('nicaragua_1900', 'NI', 'Nicaragua'),
        ('costa_rica_1900', 'CR', 'Costa Rica'), ('haiti_1900', 'HT', 'Haiti'),
        ('dominican_republic_1900', 'DR', 'Dominican Republic'),
    ],
    'South America': [
        ('republic_of_colombia_1900', 'CO', 'Colombia'), ('venezuela_1900', 'VE', 'Venezuela'),
        ('ecuador_1900', 'EC', 'Ecuador'), ('peru_1900', 'PR', 'Peru'),
        ('bolivia_1900', 'BO', 'Bolivia'), ('chile_1900', 'CL', 'Chile'),
        ('argentina_1900', 'AR', 'Argentina'), ('paraguay_1900', 'PY', 'Paraguay'),
        ('uruguay_1900', 'UY', 'Uruguay'), ('brazil_1900', 'BR', 'Brazil'),
    ],
}
COLORS = {'Europe': '#e6b75c', 'Asia': '#be91df', 'Africa': '#59b9a4',
          'North America': '#7ca9e0', 'South America': '#ed9d80'}
META = {PREFIX + p: (group, code, label) for group, members in GROUPS.items()
        for p, code, label in members}


def read_contract():
    """Read both requested Rust files, then follow the runtime's ID authority."""
    source = (RUST / 'formal_organization_diplomacy.rs').read_text(encoding='utf-8')
    ai_tests = (RUST / 'formal_ai/diplomacy_tests.rs').read_text(encoding='utf-8')
    match = re.search(r'enum OpeningTie\s*\{([^}]+)\}', source)
    if not match:
        raise ValueError('OpeningTie declaration not found')
    variants = re.findall(r'\b[A-Z][A-Za-z]+\b', match[1])
    ties = {re.sub(r'(?<!^)(?=[A-Z])', '_', x).lower() for x in variants}
    registry = json.loads((HISTORICAL / 'political_units_1900.json').read_text(encoding='utf-8'))
    governments = {PREFIX + u['id']: u for u in registry['units']
                   if u['valid_from'] <= DATE <= u['valid_to']
                   and u['relationship'] in ('independent_state', 'belligerent_state')}
    literal_ids = set(re.findall(r'organization:gov_[a-z0-9_]+', source + ai_tests))
    if not literal_ids <= governments.keys():
        raise ValueError(f'Rust literal IDs absent from registry: {sorted(literal_ids - governments.keys())}')
    return ties, governments, literal_ids


def validate(data, ties, governments):
    errors = []
    if set(data) != {'date', 'score_basis', 'relations'}:
        errors.append('invalid top-level fields')
    if data.get('date') != DATE or not str(data.get('score_basis', '')).strip():
        errors.append('invalid opening date or missing score basis')
    rows = data.get('relations', [])
    if not isinstance(rows, list):
        raise ValueError('relations must be an array')
    degree = Counter({g: 0 for g in governments})
    pairs = set()
    for i, row in enumerate(rows):
        if not isinstance(row, dict) or set(row) != {'parties', 'tie', 'score', 'source'}:
            errors.append(f'row {i}: invalid fields')
            continue
        parties = row['parties']
        if not isinstance(parties, list) or len(parties) != 2 or not all(isinstance(p, str) for p in parties):
            errors.append(f'row {i}: exactly two string parties required')
            continue
        a, b = parties
        if a == b:
            errors.append(f'row {i}: self loop {a}')
        key = tuple(sorted(parties))
        if key in pairs:
            errors.append(f'row {i}: duplicate unordered pair {key}')
        pairs.add(key)
        for g in parties:
            if g not in governments:
                errors.append(f'row {i}: unregistered government {g}')
            else:
                degree[g] += 1
        tie, score = row['tie'], row['score']
        if not isinstance(tie, str) or tie not in ties:
            errors.append(f'row {i}: illegal OpeningTie {tie!r}')
        if type(score) is not int or not -100 <= score <= 100:
            errors.append(f'row {i}: score must be an integer in [-100, 100]')
        elif ((tie == 'war' and score != -100) or (tie == 'rivalry' and score >= 0)
              or (tie == 'alliance' and score <= 0)):
            errors.append(f'row {i}: score inconsistent with {tie}')
        if not isinstance(row['source'], str) or not re.search(r'https://\S+', row['source']):
            errors.append(f'row {i}: missing historical source URL')
    sovereigns = {g for g, u in governments.items() if u['relationship'] == 'independent_state'}
    if len(sovereigns) != 53:
        errors.append(f'expected 53 independent_state entries, found {len(sovereigns)}')
    isolated = sorted(g for g in governments if degree[g] == 0)
    if isolated:
        errors.append(f'isolated governments: {isolated}')
    if errors:
        raise ValueError('\n'.join(errors))
    # Connectivity is reported, not fabricated by filling all unobserved pairs with zero.
    neighbors = {g: set() for g in governments}
    for a, b in pairs:
        neighbors[a].add(b)
        neighbors[b].add(a)
    pending, components = set(governments), []
    while pending:
        todo, found = [min(pending)], set()
        while todo:
            g = todo.pop()
            if g not in found:
                found.add(g)
                todo.extend(neighbors[g] - found)
        pending -= found
        components.append(len(found))
    return {
        'date': DATE, 'relations': len(rows), 'legal_ties': sorted(ties),
        'independent_states': len(sovereigns), 'covered_independent_states': len(sovereigns),
        'coverage_percent': 100, 'belligerent_states': len(governments) - len(sovereigns),
        'covered_governments': len(governments), 'isolated_governments': isolated,
        'duplicate_unordered_pairs': 0, 'self_loops': 0, 'invalid_ids': 0,
        'ties': dict(sorted(Counter(r['tie'] for r in rows).items())),
        'score_range': [min(r['score'] for r in rows), max(r['score'] for r in rows)],
        'minimum_independent_degree': min(degree[g] for g in sovereigns),
        'connected_component_sizes': sorted(components, reverse=True),
        'degree_definition': 'Distinct incident pairs, including ties to the two belligerent governments.',
        'governments': {g: {'name': u['name_zh'], 'relationship': u['relationship'], 'degree': degree[g]}
                        for g, u in sorted(governments.items())},
    }


def plots(data, report, governments, output):
    import matplotlib
    matplotlib.use('Agg')
    import matplotlib.pyplot as plt
    from matplotlib.lines import Line2D
    from matplotlib.patches import FancyArrowPatch, Patch, Rectangle
    import numpy as np

    if governments.keys() != META.keys():
        raise ValueError('Plot metadata and dated registry disagree')
    plt.rcParams.update({'font.family': 'DejaVu Sans', 'font.size': 11,
                         'axes.spines.top': False, 'axes.spines.right': False,
                         'savefig.facecolor': '#f7f9fc', 'figure.facecolor': '#f7f9fc'})
    rows = data['relations']
    degree = {g: item['degree'] for g, item in report['governments'].items()}
    sovereigns = {g for g,u in governments.items() if u['relationship'] == 'independent_state'}
    palette = {'alliance': '#168347', 'trade_agreement': '#2475b8',
               'rivalry': '#c8484e', 'war': '#9c1023', 'suzerainty': '#806044'}

    def draw(ax, positions, *, detail=False, full_names=False):
        selected = set(positions)
        for row in sorted(rows, key=lambda r: {'trade_agreement': 0, 'rivalry': 1,
                                              'suzerainty': 2, 'alliance': 3, 'war': 4}[r['tie']]):
            a,b = row['parties']
            if a not in selected or b not in selected:
                continue
            tie = row['tie']
            positive = tie == 'alliance' or (tie == 'trade_agreement' and row['score'] >= 0)
            color = palette[tie] if row['score'] >= 0 or tie not in ('trade_agreement',) else palette['rivalry']
            width = 2.7 if tie in ('war', 'alliance') else 1.8 if positive else 1.1
            ax.add_patch(FancyArrowPatch(positions[a], positions[b],
                arrowstyle='-|>' if tie == 'suzerainty' else '-', mutation_scale=13,
                connectionstyle='arc3,rad=0.10' if not detail else 'arc3,rad=0.04',
                color=color, linewidth=width, linestyle='--' if tie == 'suzerainty' else '-',
                alpha=0.80 if detail or tie in ('alliance','war') else 0.31,
                shrinkA=13, shrinkB=13, zorder=1))
        for g,(x,y) in positions.items():
            group,code,label = META[g]
            ax.scatter([x],[y],s=620 if detail else 260 + degree[g]*7,
                       c=COLORS[group], edgecolors='#24334b', linewidths=1.0,
                       marker='o' if g in sovereigns else 's', zorder=3)
            ax.text(x,y,code,fontsize=10 if detail else 9,ha='center',va='center',
                    color='#132339',weight='bold',zorder=4)
            if full_names:
                ax.annotate(label,(x,y),xytext=(0,-23),textcoords='offset points',
                            ha='center',va='top',fontsize=10,zorder=5,
                            bbox={'facecolor':'#f7f9fc','edgecolor':'none','alpha':0.8,'pad':1})
        ax.axis('off')

    fig = plt.figure(figsize=(25,17))
    gs = fig.add_gridspec(3, 2, width_ratios=[2.25,1], left=.035, right=.97,
                          top=.865, bottom=.125, hspace=.28, wspace=.05)
    ax = fig.add_subplot(gs[:,0])
    anchors = {'Europe': (0,5.5,4.4,3.0), 'Asia': (7.1,.9,3.1,3.2),
               'Africa': (4.3,-5.8,3.8,2.0), 'North America': (-7.7,1.1,2.8,2.8),
               'South America': (-5.9,-5.7,3.5,2.4)}
    positions = {}
    for group,members in GROUPS.items():
        x,y,rx,ry = anchors[group]
        for i,(p,_,_) in enumerate(members):
            angle = math.pi/2 + 2*math.pi*i/len(members)
            positions[PREFIX+p] = (x+rx*math.cos(angle),y+ry*math.sin(angle))
        ax.text(x,y,group.upper(),ha='center',va='center',fontsize=14,weight='bold',
                color='#4b5d75',bbox={'facecolor':'#f7f9fc','edgecolor':'none','alpha':.9,'pad':5},zorder=2)
    draw(ax,positions)
    ax.set_xlim(-11.7,11.0)
    ax.set_ylim(-9.3,9.1)
    panels = [
        ('European alliances', {'UK':(-2,1.6),'FR':(0,1.6),'RU':(2,1.6),
                               'DE':(-1.8,-.3),'AH':(0,-.3),'IT':(1.8,-.3),'RO':(0,-2)}),
        ('East Asian competition', {'UK':(-2,1.5),'RU':(0,1.5),'US':(2,1.5),
                                   'QG':(-2,-1),'KR':(0,-1),'JP':(2,-1)}),
        ('American regional powers', {'US':(-2,1.8),'MX':(0,1.8),'BR':(2,1.8),
                                      'AR':(-2,-.2),'CL':(0,-.2),'BO':(2,-.2),'PR':(0,-2)}),
    ]
    by_code = {v[1]: g for g,v in META.items()}
    for i,(title,coords) in enumerate(panels):
        sub = fig.add_subplot(gs[i,1])
        sub.set_title(title,loc='left',fontsize=15,weight='bold',pad=14,color='#17324d')
        draw(sub,{by_code[c]:xy for c,xy in coords.items()},detail=True,full_names=True)
        sub.set_xlim(-3.1,3.1)
        sub.set_ylim(-2.9,2.3)
    fig.text(.035,.965,'WWO  /  WORLD DATA AUDIT  /  WAVE 1-D',fontsize=12,weight='bold',color='#52657d')
    fig.text(.035,.927,'Diplomatic relations at 1 January 1900',fontsize=29,weight='bold',color='#132b46')
    fig.text(.035,.892,f"53 / 53 independent states covered  |  + 2 Boer belligerent governments  |  {len(rows)} bilateral ties  |  0 isolated nodes",
             fontsize=14,color='#445873')
    continent_handles = [Patch(facecolor=c,edgecolor='#24334b',label=g) for g,c in COLORS.items()]
    fig.legend(handles=continent_handles,loc='lower left',bbox_to_anchor=(.03,.069),ncol=5,frameon=False,fontsize=11)
    edge_handles = [Line2D([0],[0],color=palette[t],lw=3 if t in ('alliance','trade_agreement') else 2,
                          linestyle='--' if t=='suzerainty' else '-', label=label)
                    for t,label in [('alliance','Alliance'),('trade_agreement','Commercial / navigation agreement'),
                                    ('rivalry','Rivalry / negative score'),('war','War'),('suzerainty','Suzerain -> subject')]]
    fig.legend(handles=edge_handles,loc='lower left',bbox_to_anchor=(.03,.04),ncol=5,frameon=False,fontsize=10)
    fig.text(.035,.025,'Schematic layout; circle size reflects degree. Squares: Boer belligerents. Insets repeat selected edges; they do not add relations.',fontsize=10,color='#52657d')
    fig.text(.035,.010,'Registry scope: no separate Oceania government. Display grouping: Russia in Europe, Ottoman Empire in Asia. Scores are simulation assumptions; sources are in the JSON.',fontsize=10,color='#52657d')
    fig.savefig(output/'wave1_d_diplomacy_network.png',dpi=240)
    plt.close(fig)

    codes = 'UK FR DE AH IT RU US JP QG OT PE AF SI KR BR MX AR CL ET MA'.split()
    majors = [by_code[c] for c in codes]
    n=len(majors)
    matrix=np.full((n,n),np.nan)
    indices={g:i for i,g in enumerate(majors)}
    for row in rows:
        a,b=row['parties']
        if a in indices and b in indices:
            matrix[indices[a],indices[b]]=matrix[indices[b],indices[a]]=row['score']
    fig=plt.figure(figsize=(25,21))
    grid=fig.add_gridspec(2,1,height_ratios=[2.1,1],left=.075,right=.94,top=.90,bottom=.15,hspace=.38)
    ax=fig.add_subplot(grid[0])
    cmap=plt.get_cmap('RdYlGn').copy()
    cmap.set_bad('#e3e8ef')
    im=ax.imshow(np.ma.masked_invalid(matrix),cmap=cmap,vmin=-100,vmax=100,aspect='equal')
    labels=[META[g][2] for g in majors]
    ax.set_xticks(range(n),labels,rotation=55,ha='left',rotation_mode='anchor',fontsize=10)
    ax.xaxis.tick_top()
    ax.set_yticks(range(n),labels,fontsize=10)
    ax.tick_params(length=0,pad=6)
    for i in range(n):
        for j in range(n):
            if i==j:
                ax.add_patch(Rectangle((j-.5,i-.5),1,1,facecolor='#c1cbd8'))
                text='—'
            elif not np.isnan(matrix[i,j]):
                text=f'{int(matrix[i,j]):+d}' if matrix[i,j] else '0'
            else:
                text=''
            ax.text(j,i,text,ha='center',va='center',fontsize=8,
                    color='white' if not np.isnan(matrix[i,j]) and abs(matrix[i,j])>=65 else '#22354c')
    ax.set_xticks(np.arange(-.5,n,1),minor=True)
    ax.set_yticks(np.arange(-.5,n,1),minor=True)
    ax.grid(which='minor',color='white',linewidth=.7)
    ax.tick_params(which='minor',length=0)
    fig.colorbar(im,ax=ax,fraction=.023,pad=.03,label='Bilateral score (simulation scale)',ticks=[-100,-50,0,50,100])
    fig.text(.075,.83,'53 / 53',fontsize=52,weight='bold',color='#132b46')
    fig.text(.075,.802,'Independent states with at least one relation',fontsize=14,color='#52657d')
    fig.text(.075,.744,f"{len(rows)} bilateral relations",fontsize=23,weight='bold',color='#132b46')
    fig.text(.075,.714,'0 isolated states  |  0 duplicate pairs  |  0 self loops',fontsize=13,color='#52657d')
    for i,(tie,label) in enumerate([('alliance','Alliance'),('trade_agreement','Commercial / navigation agreement'),
                                   ('rivalry','Rivalry'),('suzerainty','Suzerainty'),('war','War')]):
        fig.text(.075,.655-i*.035,f"{report['ties'].get(tie,0):>2}   {label}",fontsize=16,color=palette[tie])
    fig.text(.075,.485,'Scores are scenario estimates,\nnot measurements from historical sources.\n\nOne dominant tie is encoded per pair.\nTrade agreements do not imply alliances.\n\nThe two Boer belligerent governments\nare retained outside the 53-state denominator.',
             fontsize=13,linespacing=1.5,va='top',color='#52657d')
    ax.legend(handles=[Patch(facecolor='#e3e8ef',label='Unlisted pair (runtime defaults to 0)'),
                       Patch(facecolor='#c1cbd8',label='Self / not applicable')],
              loc='upper center',bbox_to_anchor=(.5,-.025),ncol=2,frameon=False,fontsize=10)

    bars=fig.add_subplot(grid[1])
    ordered=[PREFIX+p for members in GROUPS.values() for p,_,_ in members if PREFIX+p in sovereigns]
    xx=np.arange(len(ordered))
    bars.bar(xx,[degree[g] for g in ordered],color=[COLORS[META[g][0]] for g in ordered],width=.77,zorder=3)
    for x,g in zip(xx,ordered):
        bars.text(x,degree[g]+.35,str(degree[g]),ha='center',va='bottom',fontsize=9)
    bars.set_xticks(xx,[META[g][2] for g in ordered],rotation=65,ha='right',fontsize=10)
    bars.set_ylim(0,max(degree.values())+4)
    bars.set_xlim(-.7,len(ordered)-.3)
    bars.set_ylabel('Number of distinct bilateral relations')
    bars.set_title(f"All 53 independent states  |  minimum degree: {report['minimum_independent_degree']}  |  isolated states: 0",
                   fontsize=17,weight='bold',loc='left',pad=20,color='#132b46')
    bars.yaxis.grid(True,color='#d7dfe9',zorder=0)
    fig.legend(handles=continent_handles,loc='lower left',bbox_to_anchor=(.07,.055),ncol=5,frameon=False)
    fig.text(.04,.975,'WWO  /  WORLD DATA AUDIT  /  WAVE 1-D',fontsize=12,weight='bold',color='#52657d')
    fig.text(.04,.945,'Great-power scores & diplomatic coverage',fontsize=29,weight='bold',color='#132b46')
    fig.text(.04,.035,'Snapshot: 1900-01-01. Matrix shows 20 powers. Blank cells are not evidence of neutrality; only explicitly seeded pairs receive a number.',fontsize=12,color='#52657d')
    fig.text(.04,.016,f"Degree includes the two registered Boer belligerents (SAR: {degree[by_code['SAR']]}; OFS: {degree[by_code['OFS']]}), shown in the network but excluded from the 53-state bars.",fontsize=12,color='#52657d')
    fig.savefig(output/'wave1_d_great_powers_matrix.png',dpi=240)
    plt.close(fig)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--data',type=Path,default=HISTORICAL/'diplomacy_1900.json')
    parser.add_argument('--output-dir',type=Path,default=OUT)
    parser.add_argument('--no-plots',action='store_true')
    args=parser.parse_args()
    ties,governments,literal_ids=read_contract()
    data=json.loads(args.data.read_text(encoding='utf-8'))
    report=validate(data,ties,governments)
    report['rust_literal_ids_checked']=len(literal_ids)
    args.output_dir.mkdir(parents=True,exist_ok=True)
    if not args.no_plots:
        plots(data,report,governments,args.output_dir)
    (args.output_dir/'wave1_d_diplomacy_audit.json').write_text(
        json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps({k:v for k,v in report.items() if k!='governments'},ensure_ascii=False,indent=2))
    if not args.no_plots:
        for name in ('wave1_d_diplomacy_network.png','wave1_d_great_powers_matrix.png'):
            print(args.output_dir/name)


if __name__=='__main__':
    main()

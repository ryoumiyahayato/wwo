#!/usr/bin/env python3
"""Audit the real 1900 tech catalog and optionally regenerate both Wave 1-E PNGs.

python tools/world_data/audit_wave1_e_tech.py --plots
Validation uses only the standard library. Plotting additionally needs matplotlib.
Legal category/modifier names are extracted from the Rust serde enums, not copied.
"""
from __future__ import annotations

import argparse
from collections import Counter
from graphlib import CycleError, TopologicalSorter
import json
from pathlib import Path
import re
import textwrap

ROOT = Path(__file__).resolve().parents[2]
TECH_PATH = Path('data/world_map/historical/tech_tree_1900.json')
POLITY_PATH = Path('data/world_map/historical/political_units_1900.json')
PROFILE_PATH = Path('tools/world_data/wave1_e_opening_profiles.json')
CATEGORIES = ['industry', 'agriculture_population', 'transport', 'military']
LABELS = ['工业与能源', '农业、人口与行政', '交通与民用通信', '军事与军医']
COLORS = ['#3878ad', '#41947e', '#d49c3c', '#ae5063']
PRESERVED_BELLIGERENTS = {'organization:gov_south_african_republic', 'organization:gov_orange_free_state'}


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f'duplicate JSON key: {key}')
        result[key] = value
    return result


def read_json(path):
    return json.loads(path.read_text(encoding='utf-8'), object_pairs_hook=unique_object)


def rust_enum(source, name):
    match = re.search(r'pub enum ' + re.escape(name) + r'\s*\{([^}]+)\}', source)
    if not match:
        raise ValueError(f'Rust enum {name} not found')
    return {re.sub(r'(?<!^)(?=[A-Z])', '_', x).lower()
            for x in re.findall(r'\b[A-Z][a-zA-Z]+\b', match[1])}


def retired_production_modifiers(root, techs):
    # The migration table records historical bonuses. PM requirements alone
    # also include technologies whose non-production modifiers must remain.
    methods = read_json(root / 'data/alpha/tech_pm_1900_1925.json')['methods']
    direct = {}
    for method in methods:
        for key in method['requires']:
            if key not in techs:
                raise ValueError(f'{key}: unknown PM prerequisite')
            direct.setdefault(key, set()).add(method['id'])

    catalog = root / 'data/tech_v2'
    bridge = read_json(catalog / 'tech_pm_bridge_1900.json')
    gates = {r['tech_id']: r for r in bridge['entries'] + bridge['prerequisite_only']}
    sealed = {r['tech_id']: r for r in read_json(catalog / 'sealed_and_prereq_27.json')['rows']}
    expansion = {r['tech_id']: r for r in read_json(catalog / 'pm_expansion_51.json')['entries']}

    def pending(key):
        if key not in gates:
            return False
        gate = gates[key]
        binding = gate.get('binding')
        pre = sorted(techs[key]['prerequisites'])
        if sorted(gate['requires']) != pre:
            return False
        if binding and binding['kind'] == 'proposed':
            if key not in expansion:
                return False
            entry = expansion[key]
            output = entry['commission']['output']
            return (sorted(entry['requires']) == pre and output['object'] == binding['object']
                    and output['kind'] == binding['asset_kind'])
        if key not in sealed:
            return False
        record = sealed[key]
        return (sorted(record['requires']) == pre and record['acceptance']
                and record['capabilities'] and record['observations']
                and ((not binding and record['kind'] == 'prerequisite_record' and record['subject'] == key)
                     or (binding and binding['kind'] == 'held' and record['kind'] == 'facility_record'
                         and record['subject'] == binding['object'])))

    retired = set()
    table = (root / 'docs/tech_pm_migration.md').read_text(encoding='utf-8')
    for line in table.splitlines():
        if not line.startswith('| `'):
            continue
        _, token, name, *values, target, _ = map(str.strip, line.split('|'))
        key = token.strip('`')
        ids = set(re.findall(r'`([a-z0-9_.]+)`', target))
        if (key in retired or key not in techs or techs[key]['name'] != name
                or len(values) != 3 or values == ['—'] * 3
                or not all(re.fullmatch(r'—|\+[1-9]\d*', v) for v in values)
                # Later methods can add dependencies beyond the migration snapshot.
                or not ids <= direct.get(key, set()) or (not ids and (key in direct or not pending(key)))):
            raise ValueError(f'{key}: invalid production modifier migration')
        retired.add(key)
    return retired


def audit(data, political, rust_source, profiles, root=ROOT):
    def require(condition, message):
        if not condition:
            raise ValueError(message)

    require(set(data) == {'basis', 'technologies', 'opening'}, 'unknown catalog fields')
    require(isinstance(data['basis'], str) and data['basis'], 'empty catalog basis')
    techs, opening = data['technologies'], data['opening']
    categories = rust_enum(rust_source, 'Category')
    modifiers = rust_enum(rust_source, 'Modifier')
    active = {r['id']: r for r in political['units']
              if r['valid_from'] <= '1900-01-01' <= r['valid_to']}
    sovereign = {'organization:gov_' + k: v for k, v in active.items()
                 if v['relationship'] == 'independent_state'}
    governments = {'organization:gov_' + k for k, v in active.items()
                   if v['relationship'] in {'independent_state', 'belligerent_state'}}
    require(len(sovereign) == 53, f'expected 53 sovereigns, got {len(sovereign)}')
    require(set(opening) <= governments, f'unknown government IDs: {set(opening) - governments}')
    require(set(opening) == set(sovereign) | PRESERVED_BELLIGERENTS,
            f'opening roster mismatch: missing {set(sovereign) - set(opening)}; '
            f'extra {set(opening) - set(sovereign) - PRESERVED_BELLIGERENTS}')
    require(set(profiles['profiles']) == {k.removeprefix('organization:gov_') for k in opening},
            'profile IDs differ from opening IDs')
    fields = {'name', 'category', 'available_from', 'research_days', 'prerequisites',
              'modifiers', 'history', 'source'}
    graph = {}
    for key, row in techs.items():
        require(re.fullmatch(r'[a-z0-9_]+', key), f'invalid tech ID: {key}')
        require(set(row) == fields, f'{key}: unknown/missing fields')
        require(row['category'] in categories, f'{key}: invalid category')
        require(type(row['available_from']) is int and 1900 <= row['available_from'] <= 1925,
                f'{key}: invalid available_from')
        require(type(row['research_days']) is int and 0 < row['research_days'] <= 65535,
                f'{key}: invalid research_days')
        require(all(isinstance(row[x], str) and row[x].strip() for x in ['name', 'history', 'source']),
                f'{key}: empty text')
        require(row['source'].startswith('https://'), f'{key}: missing HTTPS source')
        require(isinstance(row['modifiers'], dict) and
                set(row['modifiers']) <= modifiers, f'{key}: invalid modifier')
        require(all(type(v) is int and 0 <= v <= 65535 for v in row['modifiers'].values()),
                f'{key}: modifier is not a u16')
        pre = row['prerequisites']
        require(isinstance(pre, list) and len(pre) == len(set(pre)), f'{key}: repeated prerequisite')
        require(set(pre) <= set(techs), f'{key}: unknown prerequisite')
        graph[key] = pre
    try:
        order = list(TopologicalSorter(graph).static_order())
    except CycleError as exc:
        raise ValueError(f'cyclic prerequisites: {exc.args[1]}') from exc
    for key, row in techs.items():
        require(all(techs[p]['available_from'] <= row['available_from'] for p in graph[key]),
                f'{key}: prerequisite dated after child')
    retired = retired_production_modifiers(root, techs)
    for key, row in techs.items():
        require(row['modifiers'] or key in retired, f'{key}: invalid modifier')
    counts, tier_stats, bonuses = [], {}, {}
    for owner, seed in opening.items():
        require(set(seed) == {'unlocked', 'agenda'}, f'{owner}: invalid opening schema')
        unlocked = seed['unlocked']
        require(isinstance(unlocked, list) and len(unlocked) == len(set(unlocked)),
                f'{owner}: repeated opening technology')
        require(set(unlocked) <= set(techs), f'{owner}: unknown opening technology')
        known = set(unlocked)
        for key in unlocked:
            require(techs[key]['available_from'] <= 1900, f'{owner}/{key}: future opening')
            require(set(graph[key]) <= known,
                    f'{owner}/{key}: missing opening prerequisites {set(graph[key]) - known}')
        planned = set(known)
        require(isinstance(seed['agenda'], list), f'{owner}: agenda must be a list')
        for key in seed['agenda']:
            require(key in techs and key not in planned, f'{owner}/{key}: invalid/repeated agenda item')
            require(set(graph[key]) <= planned, f'{owner}/{key}: agenda lacks prerequisites')
            planned.add(key)
        require(any(k not in known and techs[k]['available_from'] <= 1900 and
                    set(graph[k]) <= known for k in order), f'{owner}: no opening research choice')
        reachable = set(known)
        for key in order:
            if techs[key]['available_from'] <= 1925 and set(graph[key]) <= reachable:
                reachable.add(key)
        require(reachable == set(techs), f'{owner}: unreachable technologies')
        profile = profiles['profiles'][owner.removeprefix('organization:gov_')]
        require(profile['tier'] in {1, 2, 3, 4} and profile['rationale'], f'{owner}: invalid profile')
        bonus = Counter()
        for key in known:
            bonus.update(techs[key]['modifiers'])
        bonuses[owner] = dict(sorted(bonus.items()))
        if owner in sovereign:
            cats = Counter(techs[k]['category'] for k in known)
            counts.append({'id': owner, 'name': sovereign[owner]['name_zh'],
                           'tier': profile['tier'], 'total': len(known),
                           'categories': {c: cats[c] for c in CATEGORIES}})
    for tier in range(1, 5):
        values = [r['total'] for r in counts if r['tier'] == tier]
        tier_stats[str(tier)] = {'countries': len(values), 'min': min(values), 'max': max(values)}
    return {'technology_count': len(techs), 'dependency_edges': sum(map(len, graph.values())),
            'sovereign_count': len(sovereign), 'opening_count': len(opening),
            'preserved_belligerents': sorted(PRESERVED_BELLIGERENTS),
            'categories': sorted(categories), 'modifiers': sorted(modifiers),
            'checks': {'dag': 'PASS', 'opening_closure': 'PASS', 'agenda_closure': 'PASS',
                       'legal_ids_and_fields': 'PASS', 'year_order': 'PASS',
                       'all_sovereigns_have_opening_research': 'PASS',
                       'structural_reachability_at_1925': 'PASS'},
            'tier_summary': tier_stats, 'countries': counts, 'opening_bonus_basis_points': bonuses}, order


def plots(data, profiles, result, order, out):
    import matplotlib
    matplotlib.use('Agg')
    import matplotlib.pyplot as plt
    from matplotlib import font_manager
    from matplotlib.patches import FancyArrowPatch, Patch
    # A real CJK font is required; do not silently produce square placeholder labels.
    font = next((f.name for f in font_manager.fontManager.ttflist
                 if f.name in {'Noto Sans CJK JP', 'Noto Sans CJK SC', 'Microsoft YaHei', 'SimHei'}), None)
    if not font:
        raise RuntimeError('Install a CJK font (e.g. Noto Sans CJK) before plotting')
    plt.rcParams.update({'font.family': font, 'axes.unicode_minus': False, 'font.size': 11})
    fig, ax = plt.subplots(figsize=(18, 23), facecolor='#fafbf9')
    fig.subplots_adjust(left=.265, right=.94, top=.91, bottom=.075)
    rows = sorted(result['countries'], key=lambda r: (r['tier'], -r['total'], r['id']))
    left = [0] * len(rows)
    for c, label, color in zip(CATEGORIES, LABELS, COLORS):
        values = [r['categories'][c] for r in rows]
        ax.barh(range(len(rows)), values, left=left, height=.69, color=color, label=label)
        left = [a + b for a, b in zip(left, values)]
    ax.set_yticks(range(len(rows)), [r['name'] for r in rows], fontsize=11)
    ax.invert_yaxis()
    for i, r in enumerate(rows):
        ax.text(r['total'] + .55, i, str(r['total']), va='center', fontsize=11, weight='bold')
    for tier in range(1, 5):
        indices = [i for i, r in enumerate(rows) if r['tier'] == tier]
        lo, hi = min(indices) - .5, max(indices) + .5
        ax.axhspan(lo, hi, color=['#e9eff4', '#f0f4eb', '#f8f1e2', '#f2eeee'][tier - 1],
                   alpha=.6, zorder=0)
        ax.text(51, (lo + hi) / 2, profiles['tiers'][str(tier)] + '\n' +
                str(len(indices)) + ' 国', ha='right', va='center', fontsize=12, color='#56616b')
    ax.set_xlim(0, 52)
    ax.set_ylim(len(rows) - .4, -.8)
    ax.set_xticks(range(0, 46, 5))
    ax.set_xlabel('开局已解锁科技项数（含全部前置）', labelpad=14)
    ax.xaxis.grid(True, alpha=.18); ax.set_axisbelow(True)
    for spine in ax.spines.values(): spine.set_visible(False)
    ax.tick_params(axis='y', length=0, pad=10)
    fig.legend(loc='upper left', bbox_to_anchor=(.26, .93), ncol=4, frameon=False, fontsize=11)
    fig.text(.075, .967, 'WWO · 1900 年 53 国科技开局梯度', fontsize=25, weight='bold', color='#253b4c')
    fig.text(.075, .942, f"{result['technology_count']} 项科技目录  /  53 个主权开局  /  分类堆叠 · 层内按数量排序", fontsize=13, color='#59666d')
    fig.text(.075, .037, '口径：1900-01-01；仅统计政治登记中的 53 个 independent_state。原南非共和国交战政府配置另行保留。\n'
             '数量是游戏技术覆盖度，不是工业产值或人均发展排名；小型工业国及农业出口国保留专长。\n'
             '“农业、人口与行政”对应 agriculture_population；零项只表示目录未收录其传统能力。', fontsize=10.5, color='#59666d', linespacing=1.6)
    fig.savefig(out / 'wave1_e_53_countries_tech_ladder.png', dpi=200)
    plt.close(fig)

    techs = data['technologies']; rank = {key: i for i, key in enumerate(order)}
    groups = {}; centers = {}; bounds = {}; y = 0
    for category in CATEGORIES:
        by_year = {}
        for key, row in techs.items():
            if row['category'] == category:
                by_year.setdefault(row['available_from'], []).append(key)
        height = max(map(len, by_year.values())) + 3
        centers[category] = y + height / 2
        bounds[category] = (y, y + height)
        for year, keys in by_year.items():
            keys.sort(key=lambda key: rank[key])
            for index, key in enumerate(keys):
                groups[key] = (year, centers[category] + index - (len(keys) - 1) / 2)
        y += height
    fig, ax = plt.subplots(figsize=(44, 29), facecolor='#fafbf9')
    fig.subplots_adjust(left=.08, right=.985, top=.92, bottom=.075)
    for category, color in zip(CATEGORIES, COLORS):
        lo, hi = bounds[category]
        ax.axhspan(lo, hi, color=color, alpha=.065)
        ax.axhline(hi, color='#9ba5ad', lw=.7, alpha=.5)
    new_ids = set(profiles["new_technology_ids"])
    boxes = {}
    for key, row in techs.items():
        x, yy = groups[key]; color = COLORS[CATEGORIES.index(row['category'])]
        boxes[key] = ax.text(x, yy, '\n'.join(textwrap.wrap(row['name'], width=9)), ha='center', va='center', fontsize=10, color='#172b36', zorder=3,
                bbox={'boxstyle': 'round,pad=.32', 'facecolor': '#fffdf5' if key in new_ids else 'white',
                      'edgecolor': '#d18424' if key in new_ids else color, 'linewidth': 1.2 if key in new_ids else .7})
    ax.set_xlim(1899.15, 1925.8); ax.set_ylim(y + .4, -.7)
    ax.set_xticks(range(1900, 1926)); ax.tick_params(axis='x', labelsize=13)
    ax.set_yticks([centers[c] for c in CATEGORIES], LABELS, fontsize=16)
    ax.tick_params(axis='y', length=0, pad=18)
    ax.grid(axis='x', alpha=.12); ax.set_axisbelow(True)
    ax.set_xlabel('available_from · 可开始采用的游戏年份', fontsize=18, labelpad=18)
    for spine in ax.spines.values(): spine.set_visible(False)
    fig.text(.055, .968, 'WWO · 1900–1925 科技树依赖总图', fontsize=34, weight='bold', color='#253b4c')
    fig.text(.055, .942, f"{len(techs)} 节点  /  {result['dependency_edges']} 条前置关系  /  DAG 无环 · 53 国前置闭环 · 全节点结构可达", fontsize=19, color='#59666d')
    fig.legend(handles=[Patch(facecolor='white', edgecolor=c, label=l) for c, l in zip(COLORS, LABELS)] +
               [Patch(facecolor='#fffdf5', edgecolor='#d18424', label='本波新增节点')],
               loc='upper right', bbox_to_anchor=(.985, .98), ncol=3, frameon=False, fontsize=14)
    fig.text(.055, .027, '箭头：前置 → 后续；1900 列包含此前已出现的技术，同年依赖仍须先后研究。纵向仅作分类及避让，不表示技术高低。\n'
             '“全节点结构可达”指至 1925 年日期门槛开放且依赖可满足，不表示单个研究槽能在 25 年内完成整棵树。\n'
             '历史起点见各节点 source；采用年份、前置路径、研究天数与基点属于游戏建模。', fontsize=14, color='#59666d', linespacing=1.6)
    fig.canvas.draw()
    bend_pixels = ax.transData.transform((1900.55, 0))[0] - ax.transData.transform((1900, 0))[0]
    for key, row in techs.items():
        x2, y2 = groups[key]
        for pre in row['prerequisites']:
            x1, y1 = groups[pre]
            if x1 == x2:
                distance = abs(ax.transData.transform((x1, y1))[1] - ax.transData.transform((x2, y2))[1])
                rad = 2 * bend_pixels / max(1, distance)
            else:
                rad = .035 if y1 < y2 else -.035
            ax.add_patch(FancyArrowPatch((x1, y1), (x2, y2),
                patchA=boxes[pre].get_bbox_patch(), patchB=boxes[key].get_bbox_patch(),
                connectionstyle=f'arc3,rad={rad}', arrowstyle='-|>', mutation_scale=11,
                lw=.8, alpha=.4, color='#60727f', shrinkA=2, shrinkB=3, zorder=1))
    fig.savefig(out / 'wave1_e_tech_tree_dag.png', dpi=180)
    plt.close(fig)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--root', type=Path, default=ROOT)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--plots', action='store_true')
    args = parser.parse_args()
    out = args.output or args.root / 'local-artifacts/world-data-audit/wave1'
    data = read_json(args.root / TECH_PATH)
    profiles = read_json(args.root / PROFILE_PATH)
    result, order = audit(data, read_json(args.root / POLITY_PATH),
                          (args.root / 'rust/strategic-host/src/formal_tech.rs').read_text(encoding='utf-8'),
                          profiles, args.root)
    out.mkdir(parents=True, exist_ok=True)
    (out / 'wave1_e_tech_audit.json').write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    if args.plots:
        plots(data, profiles, result, order, out)
    print(json.dumps({k: v for k, v in result.items() if k not in {'countries', 'opening_bonus_basis_points'}},
                     ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()

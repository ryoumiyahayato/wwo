#!/usr/bin/env python3
"""Validate the 1900 ideology data and regenerate the requested two audit PNGs.

python tools/world_data/audit_wave2_b_ideology.py --plots
Requires jsonschema; plotting also requires matplotlib and a CJK font.
Only this catalogue and its authoritative reference files are inspected.
"""
from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HIST = ROOT / 'data/world_map/historical'
AXES = ['conservative', 'liberal', 'nationalist', 'socialist', 'militarist']
LABELS = ['保守主义', '自由主义', '民族主义', '社会主义', '军国主义']
COLORS = ['#17365D', '#56B4E9', '#E5B72F', '#E32636', '#47464D']
POLICY_AXES = ['trade', 'tax', 'labor', 'social_spending', 'public_order']


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f'duplicate JSON key: {key}')
        result[key] = value
    return result


def read(path):
    return json.loads(path.read_text(encoding='utf-8'), object_pairs_hook=unique_object)


def district_owners():
    owners = {}
    for filename in ['britain_historic_counties_identity.json',
                     'france_administrative_identity_1900.json',
                     'german_administration_1900_identity.json',
                     'russian_empire_1897_identity.json']:
        for row in read(HIST / filename)['units']:
            owners[row['id']] = row['polity_id'].removeprefix('state:')
    for row in read(HIST / 'global_admin2_1900.json')['regions']:
        owners[row['id']] = row['polity']
    for row in read(HIST / 'qing_admin2_reference.json'):
        owners['administrative_region:qing_reference_' + row['id']] = 'qing_empire'
    return owners


def distribution(rows):
    means = {axis: sum(r['bps'][axis] for r in rows) / len(rows) for axis in AXES}
    counts = Counter(dominant(r) for r in rows)
    return {'count': len(rows), 'mean_bps': means,
            'mean_percent': {k: v / 100 for k, v in means.items()},
            'dominant_counts': {axis: counts[axis] for axis in AXES}}


def validate(data):
    from jsonschema import Draft202012Validator
    schema = read(HIST / 'ideologies_1900.schema.json')
    Draft202012Validator.check_schema(schema)
    Draft202012Validator(schema).validate(data)
    political = read(HIST / 'political_units_1900.json')
    # Use the same full political roster as the economy audit, including the
    # three Rhodesian IDs valid from Jan 29. They have priors but no Jan 1 map.
    roster = {r['id'] for r in political['units']}
    active = {r['id'] for r in political['units']
              if r['valid_from'] <= data['snapshot_date'] <= r['valid_to']}
    sovereigns = {r['id'] for r in political['units']
                  if r['id'] in active and r['relationship'] == 'independent_state'}
    registry = read(HIST / 'admin_id_registry.json')
    owners = district_owners()
    defaults, overrides = data['polity_defaults'], data['district_overrides']
    ids = {r['polity_id'] for r in defaults}
    if len(ids) != len(defaults):
        raise ValueError('duplicate polity default')
    if ids != roster:
        raise ValueError(f'baseline roster differs: missing={sorted(roster-ids)}, extra={sorted(ids-roster)}')
    districts = [r['district_id'] for r in overrides]
    if len(districts) != len(set(districts)):
        raise ValueError('duplicate district override')
    for row in defaults + overrides:
        label = row.get('district_id', row['polity_id'])
        if not row['name_zh'].strip() or not row['rationale'].strip():
            raise ValueError(f'{label}: blank name or rationale')
        # JSON Schema permits 1.0 for integer; the storage contract requires JSON ints.
        if any(type(value) is not int or not 0 <= value <= 10000 for value in row['bps'].values()):
            raise ValueError(f'{label}: bps must be nonnegative JSON integers')
        if sum(row['bps'].values()) != 10000:
            raise ValueError(f'{label}: bps do not sum to 10000')
        if not set(row['source_ids']) <= set(data['metadata']['sources']):
            raise ValueError(f'{label}: missing source')
        if 'district_id' in row:
            if row['polity_id'] not in active:
                raise ValueError(f'{label}: inactive or unknown polity')
            if not 1 <= registry.get(label, 0) <= 65535:
                raise ValueError(f'{label}: unregistered district')
            if owners.get(label) != row['polity_id']:
                raise ValueError(f'{label}: incorrect polity ownership')
    politics = read(ROOT / data['metadata']['policy_reference_path'])
    forces = {r['kind']: r for r in politics['forces']}
    expected_kinds = dict(zip(AXES, ['conservative', 'liberal', 'regional', 'labor', 'military']))
    for ideology, mapping in data['metadata']['policy_reference_mapping'].items():
        if mapping['reference_force_kind'] != expected_kinds[ideology]:
            raise ValueError(f'{ideology}: incorrect reference force')
        reference = forces[mapping['reference_force_kind']]['policy_preferences']
        if mapping['policy_preferences'] != {k: reference[k] for k in POLICY_AXES}:
            raise ValueError(f'{ideology}: policy reference differs from existing values')
    total = distribution(defaults)
    counts = Counter(r['polity_id'] for r in overrides)
    return {'snapshot_date': data['snapshot_date'],
            'polities_covered': len(ids & roster), 'polities_expected': len(roster),
            'coverage_percent': round(100 * len(ids & roster) / len(roster), 2),
            'active_polities_covered': len(ids & active), 'active_polities_expected': len(active),
            'inactive_polities': sorted(roster - active),
            'sovereigns_covered': len(ids & sovereigns), 'sovereigns_expected': len(sovereigns),
            'missing_polities': sorted(roster - ids), 'extra_polities': sorted(ids - roster),
            'district_overrides': len(overrides), 'override_counts_by_polity': dict(sorted(counts.items())),
            'checks': dict.fromkeys(['json_schema', 'bps_conservation', 'nonnegative_integers',
                                    'polity_whitelist', 'district_whitelist', 'district_ownership',
                                    'unique_ids', 'policy_reference_alignment'], 'PASS'),
            'global_mean_method': data['metadata']['global_mean_method'],
            'global_mean_bps': total['mean_bps'], 'global_mean_percent': total['mean_percent'],
            'dominant_counts': total['dominant_counts'],
            'sovereigns': distribution([r for r in defaults if r['polity_id'] in sovereigns]),
            'other_polities': distribution([r for r in defaults if r['polity_id'] not in sovereigns]),
            'countries': [{'polity_id': r['polity_id'], 'name_zh': r['name_zh'],
                           'override_count': counts[r['polity_id']], 'bps': r['bps'],
                           'dominant': dominant(r)} for r in defaults]}


def dominant(row):
    return max(AXES, key=lambda axis: row['bps'][axis])


def plots(data, report, out):
    import matplotlib
    matplotlib.use('Agg')
    import matplotlib.pyplot as plt
    from matplotlib import font_manager
    from matplotlib.collections import PatchCollection
    from matplotlib.patches import Patch, Polygon
    from matplotlib.ticker import PercentFormatter

    font = next((f.name for f in font_manager.fontManager.ttflist
                 if f.name in {'Noto Sans CJK SC', 'Noto Sans CJK JP', 'Microsoft YaHei', 'SimHei'}), None)
    if font is None:
        raise RuntimeError('A CJK font is required for readable Chinese labels')
    plt.rcParams.update({'font.family': font, 'axes.unicode_minus': False,
                         'font.size': 11, 'savefig.facecolor': '#FAFBFD'})
    handles = [Patch(color=c, label=label) for c, label in zip(COLORS, LABELS)]
    by_polity = {r['polity_id']: r for r in data['polity_defaults']}
    by_district = {r['district_id']: r for r in data['district_overrides']}

    def stacked(ax, rows, labels, height=.7, numbers=True, fontsize=10):
        left = [0.] * len(rows)
        for axis, color in zip(AXES, COLORS):
            values = [r['bps'][axis] / 100 for r in rows]
            ax.barh(range(len(rows)), values, left=left, height=height, color=color, edgecolor='white', linewidth=.35)
            if numbers:
                for i, (start, width) in enumerate(zip(left, values)):
                    if width >= 6:
                        ax.text(start + width / 2, i, f'{width:g}', va='center', ha='center', fontsize=fontsize,
                                color='#142131' if axis in {'liberal', 'nationalist'} else 'white')
            left = [a + b for a, b in zip(left, values)]
        ax.set_yticks(range(len(rows)), labels, fontsize=fontsize)
        ax.set_xlim(0, 100)
        ax.set_ylim(len(rows) - .45, -.65)
        ax.xaxis.set_major_formatter(PercentFormatter(100))
        ax.set_xticks(range(0, 101, 20))
        ax.grid(axis='x', alpha=.15, zorder=0)
        ax.set_axisbelow(True)
        ax.tick_params(axis='y', length=0, pad=8)
        for spine in ax.spines.values():
            spine.set_visible(False)

    fig, panels = plt.subplots(1, 3, figsize=(36, 26), facecolor='#FAFBFD')
    fig.subplots_adjust(left=.135, right=.98, top=.905, bottom=.09, wspace=.55)
    rows = data['polity_defaults']
    inactive = set(report['inactive_polities'])
    size = (len(rows) + len(panels) - 1) // len(panels)
    for i, ax in enumerate(panels):
        part = rows[i * size:(i + 1) * size]
        labels = [r['name_zh'] + (' *' if r['polity_id'] in inactive else '') for r in part]
        stacked(ax, part, labels, fontsize=10)
    fig.text(.06, .967, 'WWO · 1900 年政体初始思潮分布', fontsize=27, weight='bold', color='#17365D')
    fig.text(.06, .946, f'第 2 波 · 任务 2-B  |  {len(rows)} 条默认值  ·  {len(by_district)} 条政区覆写  ·  {data["snapshot_date"]}', fontsize=14, color='#516273')
    fig.legend(handles=handles, loc='upper center', bbox_to_anchor=(.61, .931), ncol=5, frameon=False, fontsize=12)
    means = '    '.join(f'{label} {report["global_mean_percent"][axis]:.2f}%' for axis, label in zip(AXES, LABELS))
    fig.text(.06, .055, '全名册等权均值  ' + means, fontsize=12, weight='bold', color='#17365D')
    fig.text(.06, .025,
             '星号标出 1 月 29 日才生效的名册项。每行合计 10,000 基点，图中数字为百分比。\n'
             '历史情境下的游戏估计。各政体等权，均值排除政区覆写。民族项含地方自主与反殖民抵抗。来源与逐条理由见正式 JSON。',
             fontsize=10.5, color='#516273', linespacing=1.6)
    fig.savefig(out / 'wave2_b_polities_ideology_profile.png', dpi=220)
    plt.close(fig)

    political = read(HIST / 'political_units_1900.json')
    units = {r['geometry_feature_id']: r for r in political['units']}
    geo = read(HIST / 'cshapes_1900_snapshot.json')
    # Restrict the opening map, but not the profile or audit, to valid units.
    by_polity = {k: v for k, v in by_polity.items() if k not in inactive}
    geometries = {f['id']: f for f in geo['features']}
    # The roster admits French Somaliland and Eritrea on Jan 1, but their
    # snapshot polygons start Jan 24. Show their capitals without backdating.
    markers_only = set()
    for unit in political['units']:
        if unit['id'] in by_polity:
            feature = geometries[unit['geometry_feature_id']]
            if not feature['valid_from'] <= data['snapshot_date'] <= feature['valid_to']:
                if unit['relationship'] == 'independent_state':
                    raise ValueError(f'{unit["id"]}: map geometry not valid on opening date')
                markers_only.add(unit['id'])
    fig = plt.figure(figsize=(24, 23), facecolor='#FAFBFD')
    grid = fig.add_gridspec(2, 1, height_ratios=[1.25, 1], hspace=.30,
                          left=.065, right=.97, top=.895, bottom=.112)
    map_ax = fig.add_subplot(grid[0])

    def draw_map(ax, extent, markers=True):
        patches, colors = [], []
        for feature in geo['features']:
            unit = units[feature['id']]
            row = None if unit['id'] in markers_only else by_polity.get(unit['id'])
            color = COLORS[AXES.index(dominant(row))] if row else '#DCE1E7'
            geometry = feature['geometry']
            polygons = geometry['coordinates'] if geometry['type'] == 'MultiPolygon' else [geometry['coordinates']]
            for poly in polygons:
                # Source polygons may cross the antimeridian; unwrap and clip copies.
                ring = poly[0]
                xs, ys = [ring[0][0]], [ring[0][1]]
                for lon, lat in ring[1:]:
                    while lon - xs[-1] > 180: lon -= 360
                    while lon - xs[-1] < -180: lon += 360
                    xs.append(lon); ys.append(lat)
                for shift in [-360, 0, 360]:
                    shifted = [x + shift for x in xs]
                    if max(shifted) >= extent[0] and min(shifted) <= extent[1]:
                        patches.append(Polygon(list(zip(shifted, ys)), closed=True)); colors.append(color)
        ax.add_collection(PatchCollection(patches, facecolor=colors, edgecolor='white', linewidth=.3, zorder=2))
        if markers:
            for unit in political['units']:
                if unit['id'] in by_polity:
                    cap = unit['capital']; col = COLORS[AXES.index(dominant(by_polity[unit['id']]))]
                    ax.scatter(cap['lon'], cap['lat'], s=20, c=col, edgecolors='white', linewidths=.5, zorder=3)
        ax.set_xlim(*extent[:2]); ax.set_ylim(*extent[2:]); ax.set_facecolor('#F0F4F8')
        ax.set_aspect('equal', adjustable='box')
        ax.set_xticks(range(-180, 181, 60)); ax.set_yticks(range(-60, 91, 30))
        ax.set_xlim(*extent[:2]); ax.set_ylim(*extent[2:])
        ax.tick_params(labelsize=9, colors='#657383')
        ax.grid(alpha=.2, lw=.5, zorder=0)
        for spine in ax.spines.values(): spine.set_color('#CBD3DD')

    draw_map(map_ax, [-180, 180, -60, 85])
    map_ax.set_title(f'A  |  开局有效的 {len(by_polity)} 个政体的主导思潮', loc='left', fontsize=19, weight='bold', color='#17365D', pad=20)
    inset = map_ax.inset_axes([.015, .04, .24, .35])
    draw_map(inset, [-12, 34, 35, 62]); inset.set_xticks([]); inset.set_yticks([])
    inset.set_title('欧洲局部 · 小国首都点', fontsize=10)
    key = '灰色表示政体或边界尚未生效\n属地使用自身默认值'
    if markers_only:
        key += '\n仅标首府的政体有 ' + '、'.join(by_polity[k]['name_zh'] for k in sorted(markers_only))
    map_ax.text(.78, .04, key, transform=map_ax.transAxes,
                ha='right', va='bottom', fontsize=11, color='#516273', bbox={'facecolor':'white','edgecolor':'none','alpha':.85})
    panels = grid[1].subgridspec(2, 3, hspace=.58, wspace=.55)
    examples = [
        ('british_isles_1900', '英国', ['gb_historic_middlesex','gb_historic_lancashire','gb_historic_glamorgan','uk_constituent_ireland'], ['米德尔塞克斯','兰开夏工业郡','格拉摩根矿区','爱尔兰整体']),
        ('country_fra', '法国', ['france_seine','france_nord','france_vendee','france_finistere'], ['塞纳省 / 巴黎','北部工业省','旺代农村','菲尼斯泰尔']),
        ('german_empire', '德国', ['germany_prussia_brandenburg','germany_prussia_rheinprovinz','germany_prussia_ostpreussen','germany_prussia_posen'], ['勃兰登堡参考区','莱茵省 / 鲁尔','东普鲁士','波森边疆']),
        ('russian_empire', '俄国', ['ristat_province_2','ristat_province_48','ristat_group_finland','ristat_province_56'], ['圣彼得堡省','莫斯科省','芬兰大公国','坦波夫农业省']),
        ('qing_empire', '清帝国', ['qing_reference_jiangsu','qing_reference_guangdong','qing_reference_zhili','qing_reference_sichuan'], ['江苏 / 上海腹地','广东 / 岭南','直隶省','四川内陆']),
        ('empire_of_japan', '日本', ['codh_jp_13','codh_jp_27','codh_jp_35','codh_jp_46'], ['东京府','大阪工业商业','山口 / 长州','鹿儿岛 / 萨摩'])]
    for index, (pid, label, districts, labels) in enumerate(examples):
        ax = fig.add_subplot(panels[index // 3, index % 3])
        rows = [by_polity[pid]] + [by_district['administrative_region:' + d] for d in districts]
        stacked(ax, rows, ['全国基线*'] + labels, fontsize=10.5)
        ax.set_title(label, loc='left', fontsize=16, weight='bold', color='#17365D', pad=13)
        ax.axhline(.5, color='#AFBAC6', lw=.9)
    fig.text(.065, .96, 'WWO · 全球主导思潮与国内异质地区', fontsize=29, weight='bold', color='#17365D')
    fig.text(.065, .937, '第 2 波 · 任务 2-B  |  政体默认值与政区覆写  |  1900-01-01', fontsize=14, color='#516273')
    fig.legend(handles=handles, loc='upper center', bbox_to_anchor=(.52, .921), ncol=5, frameon=False, fontsize=13)
    fig.text(.065, .474, 'B  |  六国全国基线 vs 典型异质地区', fontsize=19, weight='bold', color='#17365D')
    active_counts = Counter(dominant(row) for row in by_polity.values())
    fig.text(.065, .058,
             '* 全国基线是全国倾向的设计估计，也是未配置地区的回退值；不是用所列地区计算的人口加权平均。地区条形采用正式注册范围。\n'
             '清朝通商口岸影响体现在江苏、广东省级参考区；勃兰登堡不冒充柏林独立区，莱茵省也不等于鲁尔工人区。\n'
             '开局有效政体主导类别  ' + ' / '.join(f'{label} {active_counts[k]}' for k, label in zip(AXES, LABELS)),
             fontsize=11, color='#516273', linespacing=1.7)
    fig.text(.065, .017,
             '底图采用仓库 CShapes 2.0 历史快照（1900-03-12），着色限开局日有效的几何。Schvitz et al. (2022), CC BY-NC-SA 4.0。\n'
             '颜色为本任务的历史游戏估计；不代表现实调查或现代边界。数据理由与史料链接见 ideologies_1900.json。',
             fontsize=9.5, color='#667585', linespacing=1.6)
    fig.savefig(out / 'wave2_b_global_ideology_and_overrides.png', dpi=220)
    plt.close(fig)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--plots', action='store_true')
    parser.add_argument('--out', type=Path, default=ROOT / 'local-artifacts/world-data-audit/wave2')
    args = parser.parse_args()
    data = read(HIST / 'ideologies_1900.json')
    report = validate(data)
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / 'wave2_b_ideology_report.json').write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    if args.plots:
        plots(data, report, args.out)
    print(json.dumps({k: v for k, v in report.items() if k != 'countries'}, ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()

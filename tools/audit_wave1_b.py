#!/usr/bin/env python3
"""Audit the event parser contract, IDs, branch satisfiability and chronology.

python tools/audit_wave1_b.py --plots
python -m unittest discover -s tools -p 'test_wave1_b_events.py'
Requires jsonschema; --plots additionally requires matplotlib and numpy.
No simulation rules are changed. Actual runtime evaluation is tested in Rust.
"""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict, deque
from datetime import date, timedelta
import json
from pathlib import Path
import re

from jsonschema import Draft202012Validator, FormatChecker

if __package__:
    from .wave1_b_links import BASE_COUNT, check_originals, checked_links
else:
    from wave1_b_links import BASE_COUNT, check_originals, checked_links

ROOT = Path(__file__).resolve().parents[1]
HIST = Path('data/world_map/historical')
OUT = Path('local-artifacts/world-data-audit/wave1')
FORMAL = Path('rust/strategic-host/src/formal_events.rs')
GROUP_NAMES = {
    'china': '清末新政与民国', 'east_asia': '日俄战争与东亚',
    'crises': '摩洛哥、巴尔干与七月危机', 'wwi': '一战各战区',
    'russia': '俄国革命与内战', 'mexico': '墨西哥革命',
    'postwar': '战后秩序', 'americas': '美洲干预与改革',
    'africa': '非洲殖民与独立运动', 'asia': '亚洲反殖民运动',
    'oceania': '太平洋与大洋洲',
}


def read(path, root=ROOT):
    return json.loads((root / path).read_text(encoding='utf-8'))


def parser_contract(root=ROOT):
    """Fail closed on parser changes, including new variants/fields."""
    source = (root / FORMAL).read_text(encoding='utf-8')
    expected = {
        'Condition': {'controller': ['admin', 'government'], 'organization_active': ['id'],
                      'person_alive': ['id', 'alive'], 'chosen': ['event', 'option']},
        'Effect': {'record': [], 'territory': ['change', 'occupation'],
                   'procurement': ['organization', 'good', 'quantity_milli'],
                   'market_reserve': ['unit', 'centimes', 'days']},
    }
    contract = {}
    for name, wanted in expected.items():
        body = re.search(r'pub enum ' + name + r'\s*\{(.*?)\n\}', source, re.S)[1]
        body = re.sub(r'//[^\n]*', '', body)
        variants = re.findall(r'([A-Z][A-Za-z]+)\s*(?:\{([^{}]*)\})?\s*,', body)
        actual = {re.sub(r'(?<!^)([A-Z])', r'_\1', key).lower():
                  re.findall(r'(\w+)\s*:', fields) for key, fields in variants}
        if actual != wanted:
            raise ValueError(f'{name} parser changed: {actual}')
        contract[name] = actual
    contract['territory_actions'] = {
        'initialize': ['regions', 'controller: {existing: organization} | {founded: seed}'],
        'transfer': ['regions', 'from', 'to'],
        'secede': ['regions', 'from', 'founded: seed'], 'merge': ['from', 'into'],
    }
    territory_source = (root / 'rust/strategic-host/src/formal_organization_registration/territory.rs').read_text(encoding='utf-8')
    body = re.search(r'pub enum TerritorialChange\s*\{(.*?)\n\}', territory_source, re.S)[1]
    actual = {key.lower(): re.findall(r'(\w+)\s*:', fields)
              for key, fields in re.findall(r'([A-Z][A-Za-z]+)\s*\{([^{}]*)\}', body)}
    wanted = {'initialize':['regions','controller'], 'transfer':['regions','from','to'],
              'secede':['regions','from','founded'], 'merge':['from','into']}
    if actual != wanted:
        raise ValueError('TerritorialChange parser changed: ' + str(actual))
    seed_body = re.search(r'pub struct PoliticalOrganizationSeed\s*\{(.*?)\n\}', territory_source, re.S)[1]
    if re.findall(r'pub (\w+)\s*:', seed_body) != ['id','name','kind']:
        raise ValueError('PoliticalOrganizationSeed parser changed')
    contract['seed'] = ['id', 'name', 'kind: government | warlord']
    contract['notes'] = [
        'conditions are AND; chosen refers to an exact event/option pair',
        'controller.government is nullable; AdminId is a nonzero u16',
        'territory changes control, not legal title; secede needs remaining predecessor territory',
        'market_reserve is a temporary receipt-account hold, never reparations',
        'person_alive is a predicate, never a person mutation',
        'Each option has exactly one effect; no composite, war, indemnity or person mutation variant',
    ]
    return contract


def registries(root=ROOT):
    # Resolve authoritative registration sources directly so this task does not
    # depend on a script from an unmerged, parallel Wave 1-A branch.
    units = read(HIST / 'political_units_1900.json', root)
    districts = read(HIST / 'admin_id_registry.json', root)
    registration = root / 'rust/strategic-host/src/formal_organization_registration'
    territory = (registration / 'territory.rs').read_text(encoding='utf-8')
    government = (registration / 'government.rs').read_text(encoding='utf-8')
    offices = (registration / 'historical_offices.rs').read_text(encoding='utf-8')
    for expected, source in [
        ('if !matches!(polity.relationship.as_str(), "independent_state" | "belligerent_state")', territory),
        ('let id = office.organization.clone();', territory),
        ('organization: format!("organization:gov_{}", unit.id)', government),
        ('gov.organization != format!("organization:gov_{}", gov.polity)', offices),
    ]:
        if expected not in source:
            raise ValueError('Runtime registration contract changed: ' + expected)
    governments = {'organization:gov_' + row['id'] for row in units['units']
                   if row['relationship'] in {'independent_state', 'belligerent_state'}}
    embedded = offices.split('pub(super) const OPENING_OFFICES', 1)[1].split('];', 1)[0]
    legacy = [dict(re.findall(r'(person|organization):\s*"([^"]+)"', block))
              for block in re.findall(r'OpeningOffice\s*\{(.*?)\n\s*\}', embedded, re.S)]
    if not legacy or any(set(row) != {'person', 'organization'} for row in legacy):
        raise ValueError('Cannot resolve embedded opening people/organizations')
    workforce_path = root / 'rust/strategic-host/src/formal_population/workforce.rs'
    workforce = workforce_path.read_text(encoding='utf-8')
    include = re.search(r'include_bytes!\("([^"\n]*commodity_market_1900\.json)"\)', workforce)
    if not include:
        raise ValueError('Cannot resolve runtime commodity catalogue')
    catalogue = json.loads((workforce_path.parent / include[1]).read_text(encoding='utf-8'))
    goods = {row['commodity_id'] for row in catalogue['commodities']}
    roster = read(HIST / 'government_offices_1900.json', root)
    people = {r['person'] for r in legacy}
    people.update(m['person'] for g in roster['governments'] for m in g['members'])
    source = (root / 'rust/strategic-host/src/formal_bootstrap.rs').read_text(encoding='utf-8')
    body = source.split('pub const OPENINGS:', 1)[1].split('];', 1)[0]
    cities = re.findall(r'\("[^"]+", "([^"]+)"\)', body)
    directory = (root / 'rust/strategic-host/src/formal_organization_registration/directory.rs').read_text(encoding='utf-8')
    if 'format!("opening_{city}_merchant")' not in directory or not cities:
        raise ValueError('Opening merchant registration contract changed')
    merchants = {'organization:opening_' + city + '_merchant' for city in cities if city != 'paris'}
    orgs = governments | merchants | {r['organization'] for r in legacy}
    compact = read('data/alpha/historical_world_economy_1900/countries_compact.json', root)
    index = compact['field_order'].index('entity_id')
    markets = {r[index] for r in compact['rows']}
    return dict(organizations=orgs, governments=governments, merchants=merchants,
                people=people, admins=set(districts.values()),
                admin_keys={v: k for k, v in districts.items()},
                markets=markets, goods=goods)


def validate(doc, registry, schema, manifest, *, links=None):
    errors = []
    for error in Draft202012Validator(schema, format_checker=FormatChecker()).iter_errors(doc):
        errors.append('schema ' + '/'.join(map(str, error.absolute_path)) + ': ' + error.message[:180])
    if errors:
        return {'errors': errors, 'schema_passed': False}
    events = {e['id']: e for e in doc['events']}
    if len(events) != len(doc['events']):
        errors.append('duplicate event ID')
    children, parents, checked, creates = defaultdict(set), defaultdict(list), Counter(), {}
    for e in events.values():
        eid = e['id']
        if not date(1900, 1, 1) <= date.fromisoformat(e['first_day']) <= date.fromisoformat(e['last_day']) <= date(1925, 12, 31):
            errors.append(f'{eid}: invalid scope/window')
        opts = {o['id'] for o in e['options']}
        if len(opts) != len(e['options']):
            errors.append(f'{eid}: duplicate option ID')
        if e.get('default_option') and e['default_option'] not in opts:
            errors.append(f'{eid}: unknown default option')
        for c in e['conditions']:
            if c['type'] == 'chosen':
                checked['event_option'] += 1
                prior = events.get(c['event'])
                if prior is None or c['option'] not in {o['id'] for o in prior['options']}:
                    errors.append(f'{eid}: unknown prerequisite {c}')
                    continue
                children[c['event']].add(eid)
                parents[eid].append((c['event'], c['option']))
                if prior['first_day'] > e['last_day']:
                    errors.append(f'{eid}: prerequisite opens after descendant closes')
        for o in e['options']:
            fx = o['effect']
            if fx['type'] != 'territory':
                continue
            change = fx['change']
            seed = change.get('founded') or change.get('controller', {}).get('founded')
            if seed:
                ident = seed['id']
                if ident in creates or ident in registry['organizations']:
                    errors.append(f'{eid}: duplicate founded organization {ident}')
                creates[ident] = (eid, o['id'])
    # Kahn order detects all cycles, including an otherwise unreachable cycle.
    degree = {i: len({p for p, _ in parents[i]}) for i in events}
    queue = deque(sorted(i for i, n in degree.items() if n == 0))
    order = []
    while queue:
        i = queue.popleft()
        order.append(i)
        for child in sorted(children[i]):
            degree[child] -= 1
            if degree[child] == 0:
                queue.append(child)
    if len(order) != len(events):
        errors.append('cycle in chosen dependency graph: ' + ', '.join(i for i, n in degree.items() if n))
    closures, earliest, default_time, default_choices, depths = {}, {}, {}, {}, {}
    default_reachable = []
    for eid in order:
        e = events[eid]
        choices = defaultdict(set)
        for p, opt in parents[eid]:
            choices[p].add(opt)
            for a, values in closures[p].items():
                choices[a].update(values)
        for p, opts in choices.items():
            if len(opts) > 1 and not events[p].get('cooldown_days'):
                errors.append(f'{eid}: mutually exclusive ancestor options {p}: {sorted(opts)}')
        closures[eid] = dict(choices)
        depths[eid] = max([depths[p] + 1 for p, _ in parents[eid]] + [1])
        earliest[eid] = max([date.fromisoformat(e['first_day'])] + [earliest[p] for p, _ in parents[eid]])
        if earliest[eid] > date.fromisoformat(e['last_day']):
            errors.append(f'{eid}: transitive prerequisites miss event window')
        # Schedule eligibility only: availability of goods/cash/control is checked by runtime tests.
        if all(default_choices.get(p) == opt and default_time[p] <= date.fromisoformat(e['last_day']) for p, opt in parents[eid]):
            default_reachable.append(eid)
            default_choices[eid] = e.get('default_option')
            default_time[eid] = date.fromisoformat(e['last_day']) + timedelta(days=1)
    def check(kind, value, allowed, eid):
        checked[kind] += 1
        if value not in allowed:
            errors.append(f'{eid}: unknown {kind} {value}')
    def organization(value, eid, political=False):
        checked['government' if political else 'organization'] += 1
        known = registry['governments'] if political else registry['organizations']
        if value in known:
            return
        creator = creates.get(value)
        if not creator:
            errors.append(f'{eid}: unknown organization {value}')
        elif creator[1] not in closures.get(eid, {}).get(creator[0], set()):
            errors.append(f'{eid}: organization {value} not guaranteed founded on this branch')
    for eid, e in events.items():
        for c in e['conditions']:
            kind = c['type']
            if kind == 'organization_active':
                organization(c['id'], eid)
            elif kind == 'person_alive':
                check('person', c['id'], registry['people'], eid)
            elif kind == 'controller':
                check('admin', c['admin'], registry['admins'], eid)
                if c.get('government') is not None:
                    organization(c['government'], eid, True)
        for o in e['options']:
            fx = o['effect']
            if fx['type'] == 'market_reserve':
                check('market', fx['unit'], registry['markets'], eid)
            elif fx['type'] == 'procurement':
                check('purchaser', fx['organization'], registry['merchants'], eid)
                check('good', fx['good'], registry['goods'], eid)
            elif fx['type'] == 'territory':
                change = fx['change']
                for admin in change.get('regions', []):
                    check('admin', admin, registry['admins'], eid)
                for key in ['from', 'to', 'into']:
                    if key in change:
                        organization(change[key], eid, True)
                if 'existing' in change.get('controller', {}):
                    organization(change['controller']['existing'], eid, True)
                if change.get('from') == change.get('to') and 'to' in change:
                    errors.append(f'{eid}: self territory transfer')
    for group, ids in manifest['groups'].items():
        for eid in ids:
            if eid not in events:
                errors.append(f'manifest {group}: unknown event {eid}')
    for path in manifest['required_paths']:
        for a, b in zip(path, path[1:]):
            if b not in children[a]:
                errors.append(f'required core edge missing: {a} -> {b}')
    linked = {p for e in events for p, _ in parents[e]} | {e for e in events if parents[e]}
    split_nodes = [e for e in events if len(children[e]) > 1]
    choice_forks = {e: sorted({opt for child in children[e] for p, opt in parents[child] if p == e}) for e in events}
    choice_forks = {e: opts for e, opts in choice_forks.items() if len(opts) > 1}
    components = []
    unseen = set(linked)
    while unseen:
        q = [min(unseen)]
        component = set()
        while q:
            i = q.pop()
            if i in component:
                continue
            component.add(i)
            q.extend(children[i] | {p for p, _ in parents[i]})
        unseen -= component
        components.append(sorted(component))
    by_year = Counter(e['first_day'][:4] for e in events.values())
    missing_years = [str(y) for y in range(1900, 1926) if not by_year[str(y)]]
    if missing_years:
        errors.append('empty years: ' + ', '.join(missing_years))
    # The old size ceiling is superseded by a stronger original-content check.
    try:
        check_originals(doc)
        if links is not None:
            context = checked_links(links, events, registry['markets'])
            checked['context_event'] = len(context)
            checked['context_polity'] = sum(map(len, context.values()))
    except ValueError as exc:
        errors.append(str(exc))
    fx_counts = Counter(o['effect']['type'] for e in events.values() for o in e['options'])
    return dict(errors=errors, schema_passed=True, events=len(events),
                added_events=len(events) - BASE_COUNT,
                options=sum(len(e['options']) for e in events.values()),
                chain_references=sum(len(p) for p in parents.values()),
                unique_edges=sum(len(c) for c in children.values()),
                linked_events=len(linked), chain_components=len(components),
                split_nodes=len(split_nodes), choice_forks=choice_forks,
                choices_with_followups=sum(len(v) for v in choice_forks.values()),
                longest_chain_nodes=max(depths.values(), default=0),
                effects=dict(fx_counts), linkage_effects={'territory': fx_counts['territory'],
                    'declaration_of_war': 0, 'reparations_payment': 0, 'person_mutation': 0},
                checked_references=dict(checked), founded_organizations=creates,
                years=dict(sorted(by_year.items())), missing_years=missing_years,
                default_schedule_reachable=len(default_reachable),
                default_schedule_only_note='Chosen/date eligibility, not a 26-year simulation or resource guarantee.',
                core_groups={k: len(v) for k, v in manifest['groups'].items()},
                graph={'edges': [[p, eid, opt] for eid in events for p, opt in parents[eid]],
                       'components': components, 'topological_order': order})


def plot(doc, report, manifest, output):
    import matplotlib
    matplotlib.use('Agg')
    import matplotlib.pyplot as plt
    from matplotlib import font_manager
    from matplotlib.colors import Normalize
    import numpy as np
    font = Path('/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc')
    if font.exists():
        font_manager.fontManager.addfont(str(font))
        plt.rcParams['font.family'] = font_manager.FontProperties(fname=font).get_name()
    plt.rcParams['axes.unicode_minus'] = False
    events = {e['id']: e for e in doc['events']}
    regions = ['亚洲', '欧洲', '非洲', '北美洲', '南美洲', '大洋洲', '海洋']
    # region is continent/area + middle dot + locality. Preserve exact regions in report.
    raw = Counter((int(e['first_day'][:4]), e['region']) for e in events.values())
    report['exact_region_year_counts'] = [{'year': y, 'region': r, 'count': n} for (y, r), n in sorted(raw.items())]
    report['region_aggregation'] = 'region.split("·", 1)[0]; first_day year; one catalogue definition = one count'
    data = np.zeros((len(regions), 26), dtype=int)
    for e in events.values():
        key = e['region'].split('·', 1)[0]
        if key not in regions:
            raise ValueError('Unmapped region: ' + e['region'])
        data[regions.index(key), int(e['first_day'][:4])-1900] += 1
    fig, ax = plt.subplots(figsize=(18, 6.8), layout='constrained')
    fig.set_facecolor('#f8fafc')
    im = ax.imshow(data, cmap='YlGnBu', norm=Normalize(0, int(data.max())), aspect='auto')
    ax.set_xticks(range(26), range(1900, 1926), rotation=45, ha='right')
    ax.set_yticks(range(len(regions)), regions)
    for y in range(len(regions)):
        for x in range(26):
            ax.text(x, y, str(data[y,x]), ha='center', va='center', fontsize=10,
                    color='white' if data[y,x] > data.max()*.53 else '#172b4d')
    ax.set_title(f'WWO · 1900–1925 历史事件密度\n{report["events"]} 条事件 · 每年有覆盖 · 零值保留以显示区域空白',loc='left',pad=18,fontsize=18)
    ax.set_xlabel('事件开启年份（first_day）；按 region 的大洲／海域前缀归组',labelpad=12)
    fig.colorbar(im,ax=ax,shrink=.76,label='事件定义数量')
    fig.savefig(output/'wave1_b_events_timeline_heatmap.png',dpi=240)
    plt.close(fig)
    # Entire core graph, partitioned into readable story panels; cross-panel
    # dependencies appear as labeled external nodes, never hidden as invented edges.
    keys = list(manifest['groups'])
    sizes = [max(5, len(manifest['groups'][key])*.30) for key in keys]
    fig, axes = plt.subplots(len(keys), 1, figsize=(24, sum(sizes)+3),
                             gridspec_kw={'height_ratios': sizes})
    palette = ['#2563eb','#0d9488','#7c3aed','#b45309','#be123c','#15803d','#0369a1','#a16207','#c2410c','#4338ca','#0f766e']
    for panel, (ax, group) in enumerate(zip(axes,keys)):
        ids = set(manifest['groups'][group])
        edges = [(a,b,o) for a,b,o in report['graph']['edges'] if b in ids]
        external = {a for a,b,o in edges if a not in ids}
        nodes = ids | external
        order = [x for x in report['graph']['topological_order'] if x in nodes]
        levels = {}
        for i in order:
            levels[i] = max([levels[a]+1 for a,b,o in edges if b == i]+[0])
        layers = defaultdict(list)
        for i in order:
            layers[levels[i]].append(i)
        positions = {}
        # Vertical layers with at most five horizontal positions per layer.
        y=0
        for level, layer in sorted(layers.items()):
            layer.sort(key=lambda i:(events[i]['first_day'],i))
            for offset in range(0,len(layer),5):
                row=layer[offset:offset+5]
                for n,i in enumerate(row):
                    positions[i]=((n+.5)/len(row), -y)
                y+=1
        for a,b,opt in edges:
            x1,y1=positions[a];x2,y2=positions[b]
            ax.annotate('',xy=(x2,y2+.14),xytext=(x1,y1-.14),
                        arrowprops={'arrowstyle':'->','lw':.8,'color':'#8091a7','alpha':.7,
                                    'connectionstyle':f'arc3,rad={.07 if x1 != x2 else 0}'},zorder=1)
            if a in report['choice_forks']:
                ax.text(x1*.7+x2*.3, y1*.7+y2*.3, opt, fontsize=7,
                        color='#475569', ha='center', va='center', zorder=2,
                        bbox={'facecolor':'white','edgecolor':'none','alpha':.85,'pad':.5})
        for i,(x,ypos) in positions.items():
            e=events[i]
            territory = any(o['effect']['type']=='territory' for o in e['options'])
            fork = i in report['choice_forks']
            label=e['first_day']+'  '+e['title']
            # Keep labels short by wrapping long titles, without dropping any nodes.
            if len(label)>32:
                label=label[:11]+'\n'+label[11:]
            markers=('  ◆政区' if territory else '')+('  [分支]' if fork else '')
            ax.text(x,ypos,label+markers,ha='center',va='center',fontsize=8.5,zorder=3,
                    bbox={'boxstyle':'round,pad=.35','facecolor':'#edf2f7' if i in external else 'white',
                          'edgecolor':'#94a3b8' if i in external else palette[panel],
                          'linewidth':1.4 if territory else .8})
        ax.set_title(f'{panel+1:02d}  {GROUP_NAMES[group]} · {len(ids)} 节点 · {len(edges)} 条输入前置边（含跨组）',
                     loc='left',fontsize=15,color=palette[panel],pad=12)
        ax.set_xlim(-.05,1.05);ax.set_ylim(-y+.2,.8);ax.axis('off')
    fig.suptitle('WWO 核心历史事件链 DAG\n'
                 f'{report["unique_edges"]} 条前置边 · {report["split_nodes"]} 个分流节点 · {len(report["choice_forks"])} 个不同选项分支点\n'
                 f'真实效果选项：政区 {report["effects"]["territory"]} / 宣战 0 / 赔款 0 / 人物变更 0\n'
                 '灰框为跨组前置；箭头均来自 chosen；具体 option ID 与完整拓扑见同目录审计 JSON。',
                 fontsize=20,y=.998)
    fig.subplots_adjust(top=.965,bottom=.005,hspace=.32,left=.025,right=.975)
    fig.savefig(output/'wave1_b_event_chains_dag.png',dpi=180)
    plt.close(fig)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--plots',action='store_true')
    parser.add_argument('--output',type=Path,default=ROOT/OUT)
    args=parser.parse_args()
    doc=read(HIST/'events_1900.json')
    manifest=read('tools/world_data/wave1_b_chains.json')
    report=validate(doc, registries(), read(HIST/'events_1900.schema.json'), manifest,
                    links=read(HIST/'events_1900.polities.json'))
    report['parser_contract']=parser_contract()
    report['validation_scope']='Catalogue schema, IDs, DAG, option satisfiability and dates; Rust tests are separate.'
    args.output.mkdir(parents=True,exist_ok=True)
    if args.plots and not report['errors']:
        plot(doc,report,manifest,args.output)
    (args.output/'wave1_b_event_audit.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps({k:v for k,v in report.items() if k not in {'graph','exact_region_year_counts','parser_contract'}},ensure_ascii=False,indent=2))
    return bool(report['errors'])


if __name__=='__main__':
    raise SystemExit(main())

"""Data-only checks for the existing 1900 loaders; no simulation code is changed."""
import json
import re
from pathlib import Path

ECONOMY = 'data/alpha/historical_world_economy_1900/countries_compact.json'
META = 'data/world_map/historical/wave1_a_audit_metadata.json'
CONTINENTS = ['欧洲', '亚洲', '非洲', '北美洲', '南美洲', '大洋洲']
SECTORS = ['矿冶', '铁路', '航运', '军工', '纺织', '农产加工', '化工与机械']

def read(root, name):
    return json.loads((Path(root) / name).read_text(encoding='utf-8'))

def population_contract(root, economy=None):
    table = economy or read(root, ECONOMY)
    rows = (dict(zip(table['field_order'], row, strict=True)) for row in table['rows'])
    countries = {row['entity_id']: row for row in rows}
    units = read(root, 'data/world_map/historical/political_units_1900.json')['units']
    bindings = {p['id']: p['id'] for p in units if p['id'] in countries}
    roots = read(root, 'data/world_map/historical/major_economy_polity_crosswalk_1900.json')['census_roots']
    folder = Path(root) / 'data/historical_population_1900'
    manifest = read(folder, 'runtime-manifest.json')
    groups = {}
    def inherit(version):
        document = read(folder, manifest['versions'][str(version)]['opening'])
        if document.get('inherits'):
            inherit(document['inherits'])
        for group in document.get('groups', []):
            groups[group['unit_id']] = group
    inherit(manifest['current_version'])
    pools, places, totals = {}, {}, {p: r['population_value'] for p, r in countries.items()}
    for parent, group in groups.items():
        # Census roots describe source partitions only. A mapped partition
        # belongs to its opening polity and accounts for that polity's total.
        mapped = {leaf: polity for polity, leaf in roots.get(parent, {}).items() if leaf}
        # For a partitioned census, measure unassigned residents against its
        # own source total, before Rust apportions the opening population.
        if parent in countries and group.get('units'):
            totals[parent] = group['population_value']
        for unit in group.get('units', []):
            polity = mapped[unit['unit_id']] if mapped else parent
            if polity not in bindings:
                raise ValueError(f"Unbound census partition {unit['unit_id']} for {polity}")
            pools[unit['unit_id']] = (polity, totals[polity] if mapped else unit['population_value'])
            for place in unit.get('place_ids', []):
                places[place] = unit['unit_id']
    residual = {p: n - sum(v for parent, v in pools.values() if parent == p) for p, n in totals.items()}
    return countries, bindings, pools, places, residual

def capital_nodes(root, bindings):
    source = (Path(root) / 'rust/strategic-host/src/transport/historical.rs').read_text(encoding='utf-8')
    if 'format!("hub:{scope}:{slug}")' not in source:
        raise ValueError('Capital registration contract changed')
    aliases = {'saint_petersburg_petrograd': 'st_petersburg', 'saint_petersburg': 'st_petersburg',
               'constantinople': 'istanbul', 'calcutta': 'kolkata', 'canton': 'guangzhou',
               'nanking': 'nanjing', 'hankow': 'hankou', 'christiania': 'oslo', 'saint_louis': 'st_louis'}
    def key(s):
        slug = '_'.join(re.findall(r'[^\W_]+', s.lower()))
        return aliases.get(slug, slug)
    # WorldSources uses these prototype-to-historical mappings, not country IDs
    # as a polity whitelist. Dated map identities are used only by later routing.
    parent_aliases = {'british_empire': 'british_isles_1900', 'japanese_empire': 'empire_of_japan',
                      'united_states': 'united_states_1900', 'argentine_republic': 'argentina_1900',
                      'country_bel': 'kingdom_of_belgium', 'austro_hungarian_empire': 'austria_hungary'}
    cities = {}
    for city in read(root, 'data/world_map/cities.json')['cities']:
        parent = parent_aliases.get(city['parent_country_id'], city['parent_country_id'])
        if city['id'] == 'kolkata':
            parent = 'cshapes_gw_750'
        if city['id'] == 'alexandria':
            parent = 'khedivate_of_egypt'
        if parent in bindings:
            cities[(bindings[parent], key(city['id']))] = 'place:' + city['id']
    result = {}
    for polity in read(root, 'data/world_map/historical/political_units_1900.json')['units']:
        if polity.get('capital'):
            scope = bindings.get(polity['id'], polity['id'])
            slug = key(polity['capital']['name'])
            result[polity['id']] = cities.get((scope, slug), f'hub:{scope}:{slug}')
    return result

def schema_errors(roster, enterprises):
    errors = []
    def fields(value, required, optional, path):
        if not isinstance(value, dict):
            errors.append(f'{path}: expected object'); return False
        missing = set(required.split()) - value.keys()
        extra = value.keys() - set((required + ' ' + optional).split())
        for name in sorted(missing): errors.append(f'{path}: missing field {name}')
        for name in sorted(extra): errors.append(f'{path}: unexpected field {name}')
        return not missing
    def strings(value, names, path, chinese=()):
        for name in names.split():
            if name not in value: continue
            text = value[name]
            if not isinstance(text, str) or not text.strip():
                errors.append(f'{path}: invalid nonempty string {name}')
            elif name in chinese and (not re.search('[\u4e00-\u9fff]', text) or re.search('[A-Za-z]', text)):
                errors.append(f'{path}: non-Chinese display {name}')
    fields(roster, 'date location_basis governments', '', 'roster')
    fields(enterprises, 'date calibration sites', '', 'enterprises')
    if not isinstance(roster, dict) or not isinstance(enterprises, dict): return errors
    strings(roster, 'date location_basis', 'roster')
    strings(enterprises, 'date calibration', 'enterprises')
    for value, field in [(roster, 'governments'), (enterprises, 'sites')]:
        if not isinstance(value.get(field, []), list):
            errors.append(f'{field}: expected array')
    if errors: return errors
    for i, row in enumerate(roster.get('governments', [])):
        path = f'governments[{i}]'
        fields(row, 'polity organization organization_name seat district source members', 'residence_pool', path)
        if not isinstance(row, dict): continue
        strings(row, 'polity organization organization_name seat district source residence_pool', path, ['organization_name'])
        if not isinstance(row.get('members', []), list):
            errors.append(path + ': members expected array'); continue
        for j, member in enumerate(row.get('members', [])):
            path2 = f'{path}.members[{j}]'
            if fields(member, 'person name birth_year sex title', 'literacy', path2):
                strings(member, 'person name sex title', path2, ['name', 'title'])
                if type(member['birth_year']) is not int or not 1780 <= member['birth_year'] <= 1900:
                    errors.append(path2 + ': invalid birth_year')
                if member['sex'] not in ['male', 'female']: errors.append(path2 + ': invalid sex')
                literacy = member.get('literacy')
                if literacy is not None and fields(literacy, 'language source', '', path2 + '.literacy'):
                    strings(literacy, 'language source', path2 + '.literacy')
    for i, row in enumerate(enterprises.get('sites', [])):
        path = f'sites[{i}]'
        if fields(row, 'key name site_name polity district labor_pool recipe daily_capacity opening_stock_milli source', 'crew_from_unclassified crew_source', path):
            strings(row, 'key name site_name polity district labor_pool recipe source crew_source', path, ['name', 'site_name'])
            if type(row['daily_capacity']) is not int or not 1 <= row['daily_capacity'] <= 1000:
                errors.append(path + ': invalid daily_capacity')
            if not isinstance(row['key'], str) or not re.fullmatch('[a-z0-9_]+', row['key']):
                errors.append(path + ': invalid key')
            if not isinstance(row['opening_stock_milli'], dict):
                errors.append(path + ': opening_stock_milli expected object')
            crew = row.get('crew_from_unclassified', 0)
            if type(crew) is not int or not 0 <= crew <= 4_294_967_295:
                errors.append(path + ': invalid crew_from_unclassified')
            elif crew and not str(row.get('crew_source', '')).startswith('https://'):
                errors.append(path + ': missing crew source')
    return errors

def binding_errors(root, roster, enterprises, economy=None):
    countries, bindings, pools, places, residual = population_contract(root, economy)
    capitals = capital_nodes(root, bindings)
    dated_places = {r[0]: r[7] for r in read(root, 'data/alpha/historical_transport_network_1900/map_identities.json')['places']}
    errors = []
    for row in roster['governments']:
        p, seat = row['polity'], row['seat']
        if p not in bindings:
            errors.append(p + ': government has no opening population binding'); continue
        if seat != capitals[p] and dated_places.get(seat) != p:
            errors.append(p + ': seat is not registered capital node or dated place')
        pool = places.get(seat, row.get('residence_pool', bindings[p]))
        if pool == bindings[p]:
            if residual.get(pool, 0) < len(row['members']): errors.append(p + ': no unclassified residents')
        elif pool not in pools or pools[pool][0] != bindings[p]:
            errors.append(p + ': invalid government residence_pool')
    for row in enterprises['sites']:
        p, pool = row['polity'], row['labor_pool']
        if p not in countries: errors.append(row['key'] + ': no existing macro market binding')
        if pool != p and (pool not in pools or pools[pool][0] != p):
            errors.append(row['key'] + ': invalid labor_pool parent')
        if pool == p and residual.get(p, 0) <= 0:
            errors.append(row['key'] + ': national labor pool has no residual population')
    return errors

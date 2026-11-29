#!/usr/bin/env python3
"""Validate the formal civic opening; never reads prototype organizations.json.

python tools/validate_civic_organizations_1900.py --check schema
python tools/validate_civic_organizations_1900.py --check ids
"""
import argparse
from collections import Counter
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HISTORICAL = Path('data/world_map/historical')
MAJOR_SIX = ('british_isles_1900', 'country_fra', 'german_empire',
             'russian_empire', 'qing_empire', 'empire_of_japan')
GROUPS = {'PoliticalParty': '政党', 'LaborUnion': '工会',
          'Conglomerate': '财团/商会', 'Syndicate': '财团/商会',
          'ParliamentaryFaction': '政治派系', 'SecretSociety': '秘密/地下', 'Underground': '秘密/地下'}
TRACKS = ('party_leader', 'industrialist', 'revolutionary')


def read(root, name):
    return json.loads((root / HISTORICAL / name).read_text(encoding='utf-8'))


def validate_schema(data, root=ROOT):
    import jsonschema
    schema = read(root, 'civic_organizations_1900.schema.json')
    jsonschema.Draft202012Validator.check_schema(schema)
    errors = sorted(jsonschema.Draft202012Validator(
        schema, format_checker=jsonschema.FormatChecker()).iter_errors(data), key=lambda e: str(e.path))
    if errors:
        raise ValueError('\n'.join(f'{list(e.path)}: {e.message}' for e in errors))


def whitelists(root=ROOT):
    registry = read(root, 'admin_id_registry.json')
    units = {r['id']: r for r in read(root, 'political_units_1900.json')['units']}
    profiles = {r['entity_id']: r for r in read(root, 'major_state_profiles_1900.json')['profiles']}
    governments = read(root, 'government_offices_1900.json')['governments']
    people = {m['person'] for g in governments for m in g['members']}
    seats = {g['seat']: (g['polity'], g['district']) for g in governments}
    # Profiles are a priority cohort, not a substitute sovereignty denominator.
    # Legacy profile labels (Australia aggregate, kingdom_of_luxembourg) do not
    # authorize new polity IDs; only the dated political-unit registry does.
    if not set(MAJOR_SIX).issubset(profiles):
        raise ValueError('major-state profiles omit a required opening power')
    return registry, units, profiles, people, seats


def validate_ids(data, root=ROOT):
    registry, units, profiles, people, seats = whitelists(root)
    date = data['snapshot_date']
    if date != '1900-01-01':
        raise ValueError('civic opening must be 1900-01-01')
    active = {k for k, r in units.items() if r['valid_from'] <= date <= r['valid_to']}
    sovereigns = {k for k in active if units[k]['status'] == 'sovereign'
                  and units[k]['relationship'] == 'independent_state'}
    errors, seen, names = [], set(), set()
    rows = data['organizations']
    for r in rows:
        oid, polity, district = r['id'], r['polity'], r['district']
        def fail(msg):
            errors.append(f'{oid}: {msg}')
        if oid in seen:
            fail('duplicate organization ID')
        seen.add(oid)
        name_key = (polity, r['name_zh'])
        if name_key in names:
            fail('duplicate polity/name')
        names.add(name_key)
        if polity not in active:
            fail('polity is not an active formal political-unit ID')
        if district not in registry:
            fail('district is not in the formal admin registry')
        if district.startswith('political_unit_fallback:'):
            expected = 'political_unit_fallback:' + ('political_map_region:oman'
                if polity == 'sultanate_of_muscat_oman' else polity)
            if district != expected or r['district_basis'] != 'registered_polity_fallback':
                fail('fallback district/jurisdiction mismatch')
        elif r['district_basis'] != 'registered_administrative_region':
            fail('administrative district incorrectly labelled')
        if r['seat'] is not None and seats.get(r['seat']) != (polity, district):
            fail('seat must match an existing official capital and district')
        if r['leader_person_id'] is not None and r['leader_person_id'] not in people:
            fail('leader is not in government_offices_1900 person whitelist')
        if (r['leader_person_id'] is not None) != (r['leader_binding'] == 'existing_historical_person'):
            fail('leader binding status disagrees with ID')
        if r['location']['basis'] == 'capital_district_anchor' and polity in units:
            cap = units[polity]['capital']
            if (r['location']['longitude'], r['location']['latitude']) != (cap['lon'], cap['lat']):
                fail('capital coordinates disagree with official political units')
        if not set(r['career_track']).issubset(TRACKS) or not r['career_track']:
            fail('invalid/empty career track')
    covered = {r['polity'] for r in rows}
    if len(sovereigns) != 53:
        errors.append(f'official sovereignty baseline changed: {len(sovereigns)} (expected 53)')
    if sovereigns - covered:
        errors.append(f'uncovered sovereigns: {sorted(sovereigns - covered)}')
    if {r['continent'] for r in rows} != {'Europe', 'Asia', 'Africa', 'North America', 'South America', 'Oceania'}:
        errors.append('six-continent coverage incomplete')
    for polity in MAJOR_SIX:
        local = [r for r in rows if r['polity'] == polity]
        kinds = {r['organization_kind'] for r in local}
        for required in [{'PoliticalParty', 'ParliamentaryFaction'}, {'LaborUnion', 'Conglomerate', 'Syndicate'}, {'SecretSociety', 'Underground'}]:
            if not kinds & required:
                errors.append(f'{polity}: missing category {sorted(required)}')
        if {t for r in local for t in r['career_track']} != set(TRACKS):
            errors.append(f'{polity}: not all three career carriers available')
    if errors:
        raise ValueError('\n'.join(errors))
    return {'organizations': len(rows), 'sovereigns_covered': len(sovereigns & covered),
            'sovereigns_total': len(sovereigns), 'supplementary_jurisdictions': len(covered - sovereigns),
            'bound_historical_people': len({r['leader_person_id'] for r in rows if r['leader_person_id']}),
            'by_kind': dict(Counter(r['organization_kind'] for r in rows)),
            'by_visual_group': dict(Counter(GROUPS[r['organization_kind']] for r in rows)),
            'career_carriers': {t: sum(t in r['career_track'] for r in rows) for t in TRACKS},
            'career_sovereigns': {t: len({r['polity'] for r in rows if r['polity'] in sovereigns and t in r['career_track']}) for t in TRACKS},
            'major_profile_coverage': len(covered & set(profiles))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', choices=['schema', 'ids', 'all'], default='all')
    parser.add_argument('--data', type=Path, default=ROOT / HISTORICAL / 'civic_organizations_1900.json')
    args = parser.parse_args()
    data = json.loads(args.data.read_text(encoding='utf-8'))
    if args.check in ('schema', 'all'):
        validate_schema(data)
        print('JSON schema: PASS')
    if args.check in ('ids', 'all'):
        print(json.dumps(validate_ids(data), ensure_ascii=False, indent=2))
        print('Formal IDs, dates, 53 sovereigns, six continents and six major career carriers: PASS')


if __name__ == '__main__':
    main()

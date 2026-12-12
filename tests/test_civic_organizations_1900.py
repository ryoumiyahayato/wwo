"""Reject malformed formal opening data instead of silently dropping organizations."""
import copy
import importlib.util
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location('civic_validator', ROOT / 'tools/validate_civic_organizations_1900.py')
V = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(V)


class CivicOpeningTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = V.read(ROOT, 'civic_organizations_1900.json')
        cls.supplement = V.read(ROOT, V.SUPPLEMENT)
        cls.units = V.read(ROOT, 'political_units_1900.json')['units']

    def altered(self):
        return copy.deepcopy(self.data)

    def test_schema_and_formal_references(self):
        V.validate_schema(self.data)
        self.assertEqual(V.validate_ids(self.data)['sovereigns_covered'], 53)

    def test_complete_opening_and_dated_registry_coverage(self):
        opening = self.data['snapshot_date']
        effective = self.supplement['effective_date']
        registry = {u['id'] for u in self.units}
        active = {u['id'] for u in self.units if u['valid_from'] <= opening <= u['valid_to']}
        new = {u['id'] for u in self.units if u['valid_from'] == effective}
        covered = {r['polity'] for r in self.data['organizations']}
        later = {r['polity'] for r in self.supplement['organizations']}
        self.assertEqual((len(active), len(new), len(registry)), (148, 3, 151))
        self.assertEqual(covered, active)
        self.assertEqual(later, new)
        self.assertTrue(covered.isdisjoint(later))
        self.assertEqual(covered | later, registry)
        stats = V.validate_ids(self.data, supplement=self.supplement)
        self.assertGreaterEqual(stats['organizations'], 206 + 90)
        self.assertEqual(stats['polities_covered'], stats['polities_total'])
        self.assertEqual(stats['uncovered_polities'], [])
        self.assertEqual(stats['combined']['polities_covered'], 151)
        self.assertEqual(stats['combined']['uncovered_polities'], [])
        self.assertEqual(stats['combined']['orphan_polity_ids'], [])

    def test_missing_dependency_or_supplement_fails(self):
        data = self.altered()
        dependency = next(u['id'] for u in self.units if u['status'] == 'dependency'
                          and u['valid_from'] <= data['snapshot_date'] <= u['valid_to'])
        data['organizations'] = [r for r in data['organizations'] if r['polity'] != dependency]
        with self.assertRaisesRegex(ValueError, 'uncovered opening polities'):
            V.validate_ids(data)
        supplement = copy.deepcopy(self.supplement)
        missing = supplement['organizations'][0]['polity']
        supplement['organizations'] = [r for r in supplement['organizations'] if r['polity'] != missing]
        with self.assertRaisesRegex(ValueError, 'uncovered registered polities'):
            V.validate_ids(self.data, supplement=supplement)

    def test_dates_cannot_be_bypassed_by_combining_files(self):
        data = self.altered()
        supplement = copy.deepcopy(self.supplement)
        data['organizations'].append(supplement['organizations'].pop())
        with self.assertRaisesRegex(ValueError, 'not an active formal political-unit ID'):
            V.validate_ids(data, supplement=supplement)
        supplement = copy.deepcopy(self.supplement)
        supplement['organizations'].append(data['organizations'][0])
        with self.assertRaisesRegex(ValueError, 'requires newly effective polities'):
            V.validate_ids(self.data, supplement=supplement)
        supplement = copy.deepcopy(self.supplement)
        supplement['effective_date'] = '1900-01-28'
        for check in (V.validate_schema, V.validate_ids):
            with self.subTest(check=check.__name__), self.assertRaisesRegex(ValueError, '1900-01-29'):
                check(self.data, supplement=supplement)

    def test_supplement_shares_row_schema_and_formal_references(self):
        supplement = copy.deepcopy(self.supplement)
        supplement['organizations'][0]['source'] = []
        with self.assertRaisesRegex(ValueError, 'source'):
            V.validate_schema(self.data, supplement=supplement)
        for field, value, error in [
            ('id', self.data['organizations'][0]['id'], 'duplicate organization ID'),
            ('polity', 'unknown_dependency', 'orphan polity IDs'),
            ('district', self.data['organizations'][0]['district'], 'fallback district/jurisdiction mismatch'),
        ]:
            supplement = copy.deepcopy(self.supplement)
            supplement['organizations'][0][field] = value
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, error):
                V.validate_ids(self.data, supplement=supplement)

    def test_unknown_ids_and_wrong_jurisdiction_fail(self):
        for key, value in [('polity', 'made_up_country'), ('district', 'made_up_district'),
                           ('leader_person_id', 'person:historical_not_in_roster'),
                           ('seat', 'place:invented_capital')]:
            with self.subTest(key=key):
                data = self.altered()
                data['organizations'][0][key] = value
                with self.assertRaises(ValueError):
                    V.validate_ids(data)
        data = self.altered()
        data['organizations'][0]['district'] = 'political_unit_fallback:country_fra'
        with self.assertRaisesRegex(ValueError, 'fallback district/jurisdiction mismatch'):
            V.validate_ids(data)

    def test_duplicates_missing_country_and_late_snapshot_fail(self):
        data = self.altered()
        data['organizations'].append(data['organizations'][0])
        with self.assertRaisesRegex(ValueError, 'duplicate organization ID'):
            V.validate_ids(data)
        data = self.altered()
        data['organizations'] = [r for r in data['organizations'] if r['polity'] != 'kingdom_of_bhutan']
        with self.assertRaisesRegex(ValueError, 'uncovered sovereigns'):
            V.validate_ids(data)
        data['snapshot_date'] = '1900-09-01'
        with self.assertRaisesRegex(ValueError, '1900-01-01'):
            V.validate_ids(data)

    def test_major_routes_are_not_inferred_from_total_counts(self):
        data = self.altered()
        for row in data['organizations']:
            if row['polity'] == 'empire_of_japan':
                row['career_track'] = ['party_leader']
        with self.assertRaisesRegex(ValueError, 'not all three career carriers'):
            V.validate_ids(data)

    def test_schema_rejects_legacy_kind_bad_estimate_and_coordinates(self):
        for field, value in [('organization_kind', 'Government'), ('initial_members_estimate', -1),
                             ('career_track', ['industrialist', 'industrialist']),
                             ('location', {'name': 'test', 'longitude': 181, 'latitude': 0, 'basis': 'activity_city_anchor'})]:
            with self.subTest(field=field):
                data = self.altered()
                data['organizations'][0][field] = value
                with self.assertRaises(ValueError):
                    V.validate_schema(data)


if __name__ == '__main__':
    unittest.main()

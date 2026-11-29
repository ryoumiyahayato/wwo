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

    def altered(self):
        return copy.deepcopy(self.data)

    def test_schema_and_formal_references(self):
        V.validate_schema(self.data)
        self.assertEqual(V.validate_ids(self.data)['sovereigns_covered'], 53)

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

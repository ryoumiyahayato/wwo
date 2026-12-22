"""Negative fixtures for the data auditor; no game runtime changes."""
import copy
import unittest
from pathlib import Path

from audit_wave1_e_tech import ROOT, TECH_PATH, POLITY_PATH, PROFILE_PATH, audit, read_json


class TechAuditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = read_json(ROOT / TECH_PATH)
        cls.political = read_json(ROOT / POLITY_PATH)
        cls.profiles = read_json(ROOT / PROFILE_PATH)
        cls.rust = (ROOT / 'rust/strategic-host/src/formal_tech.rs').read_text(encoding='utf-8')

    def check(self, data):
        return audit(data, self.political, self.rust, self.profiles)

    def test_real_data_and_53_country_counts(self):
        result, order = self.check(self.data)
        self.assertEqual(result['sovereign_count'], 53)
        self.assertEqual(set(order), set(self.data['technologies']))
        self.assertEqual(sum(x['countries'] for x in result['tier_summary'].values()), 53)

    def test_rejects_missing_sovereign_and_unknown_government(self):
        data = copy.deepcopy(self.data)
        del data['opening']['organization:gov_kingdom_of_bhutan']
        with self.assertRaisesRegex(ValueError, 'roster mismatch'):
            self.check(data)
        data = copy.deepcopy(self.data)
        data['opening']['organization:gov_invented'] = {'unlocked': [], 'agenda': []}
        with self.assertRaisesRegex(ValueError, 'unknown government'):
            self.check(data)

    def test_rejects_unknown_enum_values(self):
        for field, value in [('category', 'society'), ('modifiers', {'tax_income': 100})]:
            data = copy.deepcopy(self.data)
            data['technologies']['ironworks'][field] = value
            with self.assertRaisesRegex(ValueError, 'invalid category|invalid modifier'):
                self.check(data)

    def test_rejects_even_well_formed_live_modifiers(self):
        for value in ({'population_health': 1}, {'population_health': -1},
                      {'population_health': 65536}, {'population_health': True}):
            data = copy.deepcopy(self.data)
            data['technologies']['meat_inspection']['modifiers'] = value
            with self.assertRaisesRegex(ValueError, 'invalid modifier|live technology modifiers are retired'):
                self.check(data)

    def test_rejects_cycle_and_unknown_prerequisite(self):
        data = copy.deepcopy(self.data)
        data['technologies']['electric_generators']['prerequisites'] = ['ac_distribution']
        with self.assertRaisesRegex(ValueError, 'cyclic prerequisites'):
            self.check(data)
        data['technologies']['electric_generators']['prerequisites'] = ['not_registered']
        with self.assertRaisesRegex(ValueError, 'unknown prerequisite'):
            self.check(data)

    def test_rejects_opening_missing_prerequisite_and_duplicates(self):
        owner = 'organization:gov_empire_of_japan'
        data = copy.deepcopy(self.data)
        data['opening'][owner]['unlocked'].remove('electric_generators')
        with self.assertRaisesRegex(ValueError, 'missing opening prerequisites'):
            self.check(data)
        data = copy.deepcopy(self.data)
        data['opening'][owner]['unlocked'].append('steam_railway')
        with self.assertRaisesRegex(ValueError, 'repeated opening'):
            self.check(data)

    def test_rejects_future_opening_and_backward_dates(self):
        data = copy.deepcopy(self.data)
        data['opening']['organization:gov_country_fra']['unlocked'].append('moving_assembly')
        with self.assertRaisesRegex(ValueError, 'future opening'):
            self.check(data)
        data = copy.deepcopy(self.data)
        data['technologies']['telephone_repeaters']['available_from'] = 1905
        with self.assertRaisesRegex(ValueError, 'dated after child'):
            self.check(data)

    def test_rejects_agenda_with_unsatisfied_prerequisite(self):
        data = copy.deepcopy(self.data)
        data['opening']['organization:gov_kingdom_of_bhutan']['agenda'] = ['ocean_diesel']
        with self.assertRaisesRegex(ValueError, 'agenda lacks prerequisites'):
            self.check(data)


if __name__ == '__main__':
    unittest.main()

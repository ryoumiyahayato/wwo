"""Regression tests for the opening-data audit contract (standard library only)."""
import copy
import json
import unittest

from audit_wave1_d_diplomacy import HISTORICAL, read_contract, validate


class OpeningAuditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.ties, cls.governments, _ = read_contract()
        cls.data = json.loads((HISTORICAL / 'diplomacy_1900.json').read_text(encoding='utf-8'))

    def rejected(self, mutate, message):
        changed = copy.deepcopy(self.data)
        mutate(changed)
        with self.assertRaisesRegex(ValueError, message):
            validate(changed, self.ties, self.governments)

    def test_real_opening_covers_53_states_and_two_belligerents(self):
        report = validate(self.data, self.ties, self.governments)
        self.assertEqual(report['covered_independent_states'], 53)
        self.assertEqual(report['covered_governments'], 55)
        self.assertEqual(report['connected_component_sizes'], [55])

    def test_reversed_duplicate_is_rejected(self):
        def mutate(data):
            duplicate = copy.deepcopy(data['relations'][0])
            duplicate['parties'].reverse()
            data['relations'].append(duplicate)
        self.rejected(mutate, 'duplicate unordered pair')

    def test_self_loop_is_rejected(self):
        self.rejected(lambda d: d['relations'][0]['parties'].__setitem__(1, d['relations'][0]['parties'][0]), 'self loop')

    def test_unregistered_organization_is_rejected(self):
        self.rejected(lambda d: d['relations'][0]['parties'].__setitem__(0, 'organization:invalid'), 'unregistered government')

    def test_treaty_kind_outside_opening_enum_is_rejected(self):
        self.rejected(lambda d: d['relations'][0].__setitem__('tie', 'non_aggression'), 'illegal OpeningTie')

    def test_bad_scores_are_rejected(self):
        for score in (101, -101, 2.5, True):
            with self.subTest(score=score):
                self.rejected(lambda d: d['relations'][0].__setitem__('score', score), 'score must be an integer')

    def test_removing_a_country_is_rejected(self):
        state = self.data['relations'][0]['parties'][0]
        self.rejected(lambda d: d.__setitem__('relations', [r for r in d['relations'] if state not in r['parties']]), 'isolated governments')


if __name__ == '__main__':
    unittest.main()

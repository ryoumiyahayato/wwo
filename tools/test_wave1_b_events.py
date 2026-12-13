"""Mutation tests for the event audit, not copies of the event catalogue."""
import copy
import unittest
if __package__:
    from .audit_wave1_b import HIST, BASE_COUNT, read, registries, validate, parser_contract
else:
    from audit_wave1_b import HIST, BASE_COUNT, read, registries, validate, parser_contract


class EventAuditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.original = read(HIST / 'events_1900.json')
        cls.schema = read(HIST / 'events_1900.schema.json')
        cls.context = read(HIST / 'events_1900.polities.json')
        cls.registry = registries()
        cls.manifest = read('tools/world_data/wave1_b_chains.json')

    def setUp(self):
        self.doc = copy.deepcopy(self.original)
        self.events = {e['id']: e for e in self.doc['events']}
        self.links = copy.deepcopy(self.context)

    def errors(self):
        return validate(self.doc, self.registry, self.schema, self.manifest, links=self.links)['errors']

    def test_catalogue_and_parser_contract(self):
        self.assertEqual(self.errors(), [])
        self.assertEqual(set(parser_contract()['Effect']), {'record','territory','procurement','market_reserve'})

    def test_original_content_not_just_id_count_is_immutable(self):
        self.doc['events'][0]['title'] += 'Changed'
        self.assertTrue(any('original 300' in e for e in self.errors()))

    def test_1900_additions_are_sourced_and_have_safe_defaults(self):
        added = self.doc['events'][BASE_COUNT:]
        self.assertGreater(len(added), 0)
        self.assertEqual(len({e['title'] for e in added}), len(added))
        self.assertEqual(len({e['background'] for e in added}), len(added))
        for e in added:
            with self.subTest(event=e['id']):
                self.assertRegex(e['source'], r'^https://[^/\s]+/\S+$')
                self.assertTrue('1900-01-01' <= e['first_day'] <= e['last_day'] <= '1900-12-31')
                effects = {o['id']: o['effect'] for o in e['options']}
                self.assertEqual(effects[e['default_option']], {'type': 'record'})
                self.assertGreaterEqual(len(effects), 2)
                self.assertTrue(any(c['type'] == 'organization_active' for c in e['conditions'])
                                or any(fx['type'] == 'market_reserve' for fx in effects.values()))

    def test_market_and_context_orphans_are_both_rejected(self):
        self.links['links'][0]['polity_ids'][0] = 'unknown_polity'
        fx = next(o['effect'] for e in self.doc['events'][BASE_COUNT:] for o in e['options']
                  if o['effect']['type'] == 'market_reserve')
        fx['unit'] = 'absent_market'
        errors = self.errors()
        self.assertTrue(any('unknown market' in e for e in errors))
        self.assertTrue(any('unknown context polity' in e for e in errors))

    def test_unknown_effect_and_extra_field(self):
        fx = self.events['bloody_sunday']['options'][0]['effect']
        fx['type'] = 'declare_war'
        self.assertTrue(any('schema' in e for e in self.errors()))
        fx['type'] = 'record'
        fx['person_death'] = 'person:historical_nicholas_ii'
        self.assertTrue(any('schema' in e for e in self.errors()))

    def test_all_reference_categories(self):
        mutations = [
            ('organization', lambda: self.events['boxer_escalation']['conditions'].append({'type':'organization_active','id':'organization:gov_missing'})),
            ('person', lambda: self.events['bloody_sunday']['conditions'].append({'type':'person_alive','id':'person:missing','alive':True})),
            ('admin', lambda: self.events['boxer_escalation']['conditions'].append({'type':'controller','admin':65535,'government':None})),
            ('prerequisite', lambda: self.events['boxer_escalation']['conditions'].append({'type':'chosen','event':'missing','option':'proceed'})),
        ]
        for kind, mutate in mutations:
            with self.subTest(kind=kind):
                self.setUp()
                mutate()
                self.assertTrue(any('unknown '+kind in e for e in self.errors()), self.errors())

    def test_cycle_is_rejected_even_when_no_root_reaches_it(self):
        self.events['boxer_escalation']['conditions'].append({'type':'chosen','event':'boxer_court_flight','option':'proceed'})
        self.assertTrue(any('cycle' in e for e in self.errors()))

    def test_incompatible_ancestor_options(self):
        self.events['hundred_days']['conditions'].append({'type':'chosen','event':'july_ultimatum','option':'mediate'})
        self.assertTrue(any('mutually exclusive' in e for e in self.errors()))

    def test_founded_organization_requires_its_creation_branch(self):
        self.events['cuba_second_occupation']['conditions'][1]['option'] = 'defer'
        self.assertTrue(any('not guaranteed founded' in e for e in self.errors()))

    def test_future_prerequisite_and_missing_core_edge(self):
        self.events['rj_yalu']['conditions'][0]['event'] = 'bank_mexico'
        self.events['rj_yalu']['conditions'][0]['option'] = 'proceed'
        self.assertTrue(any('after descendant closes' in e for e in self.errors()))
        self.assertTrue(any('required core edge' in e for e in self.errors()))

    def test_invalid_calendar_date_and_duplicate_option(self):
        self.events['rj_yalu']['first_day'] = '1904-02-30'
        self.assertTrue(any('schema' in e for e in self.errors()))
        self.events['rj_yalu']['first_day'] = '1904-05-01'
        self.events['rj_yalu']['options'][1]['id'] = 'proceed'
        self.assertTrue(any('duplicate option' in e for e in self.errors()))


if __name__ == '__main__':
    unittest.main()

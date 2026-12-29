"""Check that Wave 1-A preflight rejects dangling and misleading ID references."""
import copy
import importlib.util
import unittest
import tempfile
from decimal import Decimal
from unittest.mock import patch
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("audit_wave1_a", ROOT / "tools/audit_wave1_a.py")
audit = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(audit)


class Wave1AIds(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.registry = audit.registries(ROOT)
        cls.roster = audit.read_json(ROOT, audit.HISTORICAL + "government_offices_1900.json")
        cls.enterprises = audit.read_json(ROOT, audit.HISTORICAL + "industrial_enterprises_1900.json")

    def test_current_references_resolve(self):
        errors, counts = audit.validate_ids(self.roster, self.enterprises, self.registry)
        self.assertEqual(errors, [])
        self.assertGreater(counts["commodity"], 0)
        # Keep the originally prepaid freight coal reserve separate from its
        # later operating rate. All other inputs cover 14 operating days,
        # including separately paid spot steel and jute, not free opening lots.
        for site in self.enterprises["sites"]:
            with self.subTest(site=site["key"]):
                recipe = self.registry["recipes"][site["recipe"]]
                batches = 14 * site["daily_capacity"]
                supply = dict(site["opening_stock_milli"])
                need = {
                    item["commodity_id"]: Decimal(str(item["units"])) * 1000 * batches
                    for item in recipe["inputs"]
                }
                if site["recipe"] == "freight_network":
                    self.assertEqual(supply.pop("coal"), 2000 * batches)
                    self.assertEqual(need.pop("coal"), 489 * batches)
                    for good, milli in (("steel", 24), ("jute", 60)):
                        self.assertNotIn(good, supply)
                        supply[good] = batches * milli
                self.assertEqual(supply, need)
        countries, bindings, pools, _, residual = audit.population_contract(ROOT)
        self.assertEqual(countries.keys(), self.registry["polities"].keys())
        self.assertEqual(residual.keys(), countries.keys())
        self.assertEqual(bindings, {polity: polity for polity in countries})
        self.assertTrue(all(parent in countries for parent, _ in pools.values()))

    def test_freight_operating_purchases_are_not_opening_inventory(self):
        freight = [row for row in self.enterprises["sites"] if row["recipe"] == "freight_network"]
        self.assertEqual(len(freight), 14)
        # Four previously prepaid lots, including infrastructure equipment.
        for row in freight:
            self.assertEqual(set(row["opening_stock_milli"]), {"coal", "lumber", "cement", "railway_equipment"})
        batches = 14 * sum(row["daily_capacity"] for row in freight)
        self.assertEqual((24 * batches, 60 * batches), (5040, 12600))
        for good in ("steel", "jute", "coal", "lumber", "cement", "railway_equipment"):
            with self.subTest(good=good):
                sites = copy.deepcopy(self.enterprises)
                site = next(s for s in sites["sites"] if s["recipe"] == "freight_network")
                lots = site["opening_stock_milli"]
                if good in lots:
                    lots[good] -= 1
                else:
                    lots[good] = 1  # even a single free milli-unit is not paid stock
                errors, _ = audit.validate_ids(self.roster, sites, self.registry)
                self.assertTrue(any("opening input stock" in e for e in errors), errors)

    def test_opening_coal_cannot_be_rebased_to_later_operating_rate(self):
        sites = copy.deepcopy(self.enterprises)
        site = next(s for s in sites["sites"] if s["recipe"] == "freight_network")
        site["opening_stock_milli"]["coal"] = 489 * 14 * site["daily_capacity"]
        errors, _ = audit.validate_ids(self.roster, sites, self.registry)
        self.assertTrue(any("opening input stock" in e for e in errors), errors)

    def test_operating_coal_cannot_revert_to_prepaid_rate(self):
        registry = copy.deepcopy(self.registry)
        recipe = registry["recipes"]["freight_network"]
        next(row for row in recipe["inputs"] if row["commodity_id"] == "coal")["units"] = 2
        errors, _ = audit.validate_ids(self.roster, self.enterprises, registry)
        self.assertTrue(any("operating coal coefficient" in e for e in errors), errors)

    def test_operating_material_cannot_be_dropped_from_freight_recipe(self):
        for good in ("steel", "jute"):
            with self.subTest(good=good):
                registry = copy.deepcopy(self.registry)
                recipe = registry["recipes"]["freight_network"]
                recipe["inputs"] = [item for item in recipe["inputs"] if item["commodity_id"] != good]
                errors, _ = audit.validate_ids(self.roster, self.enterprises, registry)
                self.assertTrue(any("operating purchase" in e for e in errors), errors)

    def test_each_external_id_namespace_rejects_unknown_ids(self):
        for field in ["polity", "organization", "district", "recipe", "commodity"]:
            with self.subTest(field=field):
                roster, sites = copy.deepcopy(self.roster), copy.deepcopy(self.enterprises)
                if field in {"polity", "organization", "district"}:
                    roster["governments"][0][field] = "wave1_nonexistent_id"
                elif field == "recipe":
                    sites["sites"][0][field] = "wave1_nonexistent_id"
                else:
                    sites["sites"][0]["opening_stock_milli"]["wave1_nonexistent_id"] = 1000
                errors, _ = audit.validate_ids(roster, sites, self.registry)
                self.assertTrue(any("unknown " + field in error for error in errors), errors)

    def test_registered_organization_for_wrong_country_is_rejected(self):
        roster = copy.deepcopy(self.roster)
        roster["governments"][0]["organization"] = roster["governments"][1]["organization"]
        errors, _ = audit.validate_ids(roster, self.enterprises, self.registry)
        self.assertTrue(any("different polity" in error for error in errors))

    def test_registered_good_must_be_an_input_of_selected_recipe(self):
        sites = copy.deepcopy(self.enterprises)
        sites["sites"][0]["opening_stock_milli"]["bread"] = 1000
        errors, _ = audit.validate_ids(self.roster, sites, self.registry)
        self.assertTrue(any("not an input" in error for error in errors))

    def test_legacy_embedded_person_cannot_be_duplicated_in_json(self):
        roster = copy.deepcopy(self.roster)
        roster["governments"][0]["members"][0]["person"] = self.registry["legacy"][0]["person"]
        errors, _ = audit.validate_ids(roster, self.enterprises, self.registry)
        self.assertTrue(any("duplicate person" in error for error in errors))

    def test_modern_prototype_country_cannot_authorize_a_polity(self):
        modern = {row["id"] for row in self.registry["countries"]["countries"]}
        prototype_only = sorted(modern - self.registry["polities"].keys())
        self.assertTrue(prototype_only)
        roster = copy.deepcopy(self.roster)
        roster["governments"][0]["polity"] = prototype_only[0]
        errors, _ = audit.validate_ids(roster, self.enterprises, self.registry)
        self.assertTrue(any("unknown polity" in error for error in errors))

    def test_all_53_sovereigns_are_counted_separately_from_belligerents(self):
        report = audit.audit(ROOT)
        coverage = report["coverage"]
        self.assertEqual(coverage["sovereign_polities"], 53)
        self.assertIn("south_african_republic", coverage["non_sovereign_roster_polities"])
        self.assertEqual(coverage["covered_sovereign_polities"] + len(coverage["missing_sovereign_polities"]), 53)
        self.assertEqual(coverage["total_figures"], coverage["json_figures"] + coverage["embedded_figures"])

    def test_acceptance_targets_and_chart_metadata(self):
        report = audit.audit(ROOT)
        self.assertTrue(report['numeric_targets_met'])
        self.assertEqual(report['id_validation']['errors'], [])
        self.assertEqual(report['registry_counts']['polity'], 151)
        self.assertEqual(report['coverage']['government_polities'], 54)
        self.assertEqual(report['coverage']['covered_sovereign_polities'], 53)
        self.assertEqual(report['coverage']['total_figures'], 159)
        # Only historical sites are serialized here. Rust seeds additional plants at opening.
        self.assertEqual(report['coverage']['enterprises'], 66 + 6)
        self.assertEqual(report['coverage']['wave1_a_chart_enterprises'], 66)
        self.assertEqual(set(report['coverage']['upstream_enterprises']), audit.UPSTREAM_SITES)
        self.assertEqual(len(report['coverage']['enterprises_by_continent']), 6)
        self.assertEqual(len(report['coverage']['enterprises_by_sector']), 7)

    def test_every_required_field_is_checked_before_id_lookup(self):
        for collection, objects in [('governments', self.roster['governments']), ('sites', self.enterprises['sites'])]:
            for field in objects[0]:
                if field in {'residence_pool', 'crew_from_unclassified', 'crew_source'}: continue
                with self.subTest(collection=collection, field=field):
                    roster, enterprises = copy.deepcopy(self.roster), copy.deepcopy(self.enterprises)
                    target = roster if collection == 'governments' else enterprises
                    del target[collection][0][field]
                    errors, _ = audit.validate_ids(roster, enterprises, self.registry)
                    self.assertTrue(any('missing field ' + field in e for e in errors), errors)
        for field in self.roster['governments'][0]['members'][0]:
            if field == 'literacy': continue
            roster = copy.deepcopy(self.roster)
            del roster['governments'][0]['members'][0][field]
            errors, _ = audit.validate_ids(roster, self.enterprises, self.registry)
            self.assertTrue(any('missing field ' + field in e for e in errors))

    def test_primary_extraction_accepts_no_inputs_but_requires_outputs(self):
        sites = copy.deepcopy(self.enterprises)
        sites['sites'][0]['recipe'] = 'coal_mine'
        sites['sites'][0]['opening_stock_milli'] = {}
        errors, _ = audit.validate_ids(self.roster, sites, self.registry)
        self.assertEqual(errors, [])
        registry = copy.deepcopy(self.registry)
        registry['recipes']['coal_mine']['outputs'] = []
        errors, _ = audit.validate_ids(self.roster, sites, registry)
        self.assertTrue(any('empty output recipe' in e for e in errors))

    def test_wrong_parent_labor_pool_and_unregistered_seat_rejected(self):
        sites = copy.deepcopy(self.enterprises)
        sites['sites'][0]['labor_pool'] = 'jp_otsu_pref_osaka'
        errors = audit.binding_errors(ROOT, self.roster, sites)
        self.assertTrue(any('labor_pool parent' in e for e in errors))
        roster = copy.deepcopy(self.roster)
        roster['governments'][0]['seat'] = 'hub:unregistered:capital'
        errors = audit.binding_errors(ROOT, roster, self.enterprises)
        self.assertTrue(any('registered capital' in e for e in errors))

    def test_missing_small_country_population_binding_rejected(self):
        economy = audit.read_json(ROOT, audit.ECONOMY)
        economy['rows'] = [r for r in economy['rows'] if r[1] != 'kingdom_of_bhutan']
        errors = audit.binding_errors(ROOT, self.roster, self.enterprises, economy)
        self.assertIn('kingdom_of_bhutan: government has no opening population binding', errors)

    def test_chart_industry_cannot_silently_become_banking(self):
        metadata = audit.read_json(ROOT, audit.META)
        metadata['sites'][self.enterprises['sites'][0]['key']]['sector'] = '银行'
        errors = audit.validate_metadata(self.roster, self.enterprises, self.registry, metadata)
        self.assertTrue(any('classification' in e for e in errors))

    def test_missing_coordinates_and_wrong_cutoff_fail_acceptance(self):
        metadata = audit.read_json(ROOT, audit.META)
        site = metadata['sites'][self.enterprises['sites'][0]['key']]
        site['lon'] = 181
        site['operating_by_year'] = 1901
        errors = audit.validate_metadata(self.roster, self.enterprises, self.registry, metadata)
        self.assertTrue(any('coordinates' in e for e in errors))
        self.assertTrue(any('cutoff' in e for e in errors))

    def test_duplicate_json_keys_cannot_hide_an_invalid_reference(self):
        with tempfile.TemporaryDirectory() as folder:
            p = Path(folder) / 'duplicate.json'
            p.write_text('{"polity":"unknown","polity":"country_fra"}')
            with self.assertRaisesRegex(ValueError, 'Duplicate JSON key'):
                audit.read_json(Path(folder), p.name)

    def test_display_names_and_dates_are_validated(self):
        roster = copy.deepcopy(self.roster)
        member = roster['governments'][0]['members'][0]
        member.update(name='Untranslated Person', birth_year=1901, sex='unknown')
        errors, _ = audit.validate_ids(roster, self.enterprises, self.registry)
        for expected in ['non-Chinese display', 'birth_year', 'sex']:
            self.assertTrue(any(expected in e for e in errors))

    def test_optional_literacy_requires_registered_language_and_source(self):
        roster = copy.deepcopy(self.roster)
        member = next(m for g in roster["governments"] for m in g["members"] if m.get("literacy"))
        literacy = member.pop("literacy")
        self.assertEqual(audit.validate_ids(roster, self.enterprises, self.registry)[0], [])
        for value, message in [
            ({"language": literacy["language"]}, "missing field source"),
            (dict(literacy, source=" "), "invalid nonempty string source"),
            (dict(literacy, language="unknown"), "unknown language"),
        ]:
            with self.subTest(value=value):
                member["literacy"] = value
                errors, _ = audit.validate_ids(roster, self.enterprises, self.registry)
                self.assertTrue(any(message in e for e in errors), errors)

    def test_bad_container_and_id_types_fail_before_lookup(self):
        for collection, field, value in [('governments', 'polity', []),
                ('governments', 'members', None), ('governments', 'organization_name', ''),
                ('sites', 'opening_stock_milli', []), ('sites', 'recipe', None)]:
            with self.subTest(collection=collection, field=field):
                roster, sites = copy.deepcopy(self.roster), copy.deepcopy(self.enterprises)
                (roster if collection == 'governments' else sites)[collection][0][field] = value
                errors, counts = audit.validate_ids(roster, sites, self.registry)
                self.assertTrue(errors)
                self.assertFalse(counts)

    def test_full_audit_reports_missing_top_level_field_without_crashing(self):
        roster = copy.deepcopy(self.roster)
        del roster['date']
        original_read = audit.read_json
        def read(root, path):
            if str(path).endswith('government_offices_1900.json'): return roster
            return original_read(root, path)
        with patch.object(audit, 'read_json', side_effect=read):
            report = audit.audit(ROOT)
        self.assertFalse(report['id_validation']['passed'])
        self.assertEqual(report['id_validation']['missing_field_count'], 1)
        self.assertFalse(report['numeric_targets_met'])


if __name__ == "__main__":
    unittest.main()

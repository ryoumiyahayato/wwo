"""Check that Wave 1-A preflight rejects dangling and misleading ID references."""
import copy
import importlib.util
import unittest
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


if __name__ == "__main__":
    unittest.main()

"""Run directly or with unittest discovery. All mutations stay in memory."""

import json
import sys
import unittest
from collections import Counter
from copy import deepcopy
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import audit_diplomacy_tech_civic as audit


class CoverageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.inputs = audit.load_inputs()
        cls.report = audit.audit(cls.inputs)
        cls.ids = {u["id"] for u in cls.inputs["political_units_1900"]["units"]}

    def test_roster_and_coverage_partitions(self):
        report = self.report
        self.assertEqual(report["schema_version"], 1)
        self.assertEqual(len(self.ids), 151)
        self.assertEqual(report["roster"]["count"], 151)
        self.assertEqual(set(report["polities"]), self.ids)
        self.assertEqual(report["roster"]["active_count"], 148)
        self.assertEqual(report["roster"]["government_count"], 55)
        self.assertEqual(report["roster"]["sovereign_count"], 53)
        common = self.ids.copy()
        for name, field in (("diplomacy", "diplomacy_records"),
                            ("technology", "tech_unlocked"), ("civic", "civic_organizations")):
            with self.subTest(section=name):
                section = report[name]
                blank_value = None if name == "technology" else 0
                blanks = {p for p, row in report["polities"].items() if row[field] == blank_value}
                common &= blanks
                self.assertEqual(section["blank_ids"], sorted(blanks))
                self.assertEqual(section["blank_count"], len(blanks))
                self.assertEqual(section["covered_count"], 151 - len(blanks))
                self.assertEqual(section["coverage_pct"], round(100 * (151 - len(blanks)) / 151, 2))
                self.assertEqual(section["orphan_count"], len(section["orphan_entries"]))
                self.assertEqual(section["invalid_count"], len(section["invalid_entries"]))
                self.assertEqual(section["orphan_entries"], [])
                self.assertEqual(section["invalid_entries"], [])
                self.assertEqual(section["record_count"], section["valid_count"]
                                 + section["orphan_count"] + section["invalid_count"])
        self.assertEqual(report["all_three_blank_ids"], sorted(common))

    def test_reports_include_every_id(self):
        output = audit.ROOT / "docs" / audit.REPORT
        saved = json.loads(output.with_suffix(".json").read_text(encoding="utf-8"))
        self.assertEqual(saved, self.report)
        markdown = output.with_suffix(".md").read_text(encoding="utf-8")
        self.assertEqual(markdown, audit.markdown(self.report))
        ids = [line.split("|")[1].strip() for line in markdown.splitlines() if line.startswith("| ")]
        self.assertEqual([p for p in ids if p in self.ids], sorted(self.ids))

    def test_government_coverage_and_territorial_control_are_separate(self):
        dip = self.report["diplomacy"]
        control = dip["territorial_control"]
        self.assertEqual(sum(row["diplomacy_records"] for row in self.report["polities"].values()),
                         2 * dip["valid_count"])
        self.assertEqual(dip["covered_count"], 55)
        self.assertEqual(dip["treaties_or_suzerainty"]["covered_count"], 49)
        self.assertEqual(dip["orphan_reference_count"], 0)
        self.assertEqual(control["record_count"], 93)
        self.assertEqual(control["neither_active_ids"], [])
        self.assertEqual(control["with_any_relation"]["covered_count"], self.report["roster"]["active_count"])

        # The 1894 convention granted protection. Local administration continued
        # after the South African Republic withdrew its officials in October 1899.
        swazi = self.report["polities"]["cshapes_gw_572"]
        self.assertEqual(swazi["relationship"], "protected_territory")
        self.assertEqual(swazi["controller_id"], "south_african_republic")
        self.assertEqual(swazi["diplomacy_records"], 0)

    def test_all_registered_governments_have_research_seeds(self):
        tech = self.report["technology"]
        self.assertEqual(tech["valid_count"], self.report["roster"]["government_count"])
        self.assertEqual(tech["missing_government_seed_ids"], [])
        self.assertEqual(tech["default_research_ids"], [])
        self.assertEqual(tech["empty_unlocked_ids"], ["kingdom_of_bhutan"])

        tree = self.inputs["tech_tree_1900"]
        orange = tree["opening"]["organization:gov_orange_free_state"]
        self.assertCountEqual(orange["unlocked"], ["civil_telegraph", "field_hospital", "steam_railway"])
        self.assertIn("electric_generators", orange["agenda"])
        first = tree["technologies"][orange["agenda"][0]]
        self.assertLessEqual(first["available_from"], 1900)
        self.assertTrue(set(first["prerequisites"]) <= set(orange["unlocked"]))

    def test_rejects_short_duplicate_and_misdeclared_roster(self):
        source = self.inputs["political_units_1900"]
        for change in ("count", "short", "duplicate"):
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, "151"):
                copy = deepcopy(source)
                if change == "count":
                    copy["unit_count"] = 61
                elif change == "short":
                    copy["units"] = copy["units"][:50]
                else:
                    copy["units"][0]["id"] = copy["units"][1]["id"]
                audit.roster(copy)

    def test_diplomacy_counts_both_endpoints_and_preserves_direction(self):
        inputs = deepcopy(self.inputs)
        a, b, c = ("organization:gov_" + p for p in ("qing_empire", "kingdom_of_nepal", "country_fra"))
        inputs["diplomacy_1900"]["relations"] = [
            {"tie": "suzerainty", "parties": [a, b]},
            {"tie": "alliance", "parties": [b, a]},
            {"tie": "war", "parties": [b, c]},
            {"tie": "trade_agreement", "parties": [c, c]},
            {"tie": "alliance", "parties": ["organization:gov_british_empire", "state:country_fra"]},
            {"tie": "rivalry", "parties": [a, "organization:gov_dominion_of_canada"]},
        ]
        dip = audit.audit(inputs)["diplomacy"]
        self.assertEqual(dip["covered_count"], 3)
        self.assertEqual(dip["treaties_or_suzerainty"]["covered_count"], 2)
        self.assertEqual(dip["rivalry_or_war_only_ids"], ["country_fra"])
        self.assertEqual(dip["suzerainty_pairs"], [{"suzerain": "qing_empire", "subject": "kingdom_of_nepal"}])
        self.assertEqual(dip["invalid_count"], 2)
        self.assertEqual(dip["orphan_count"], 2)
        self.assertEqual(dip["orphan_reference_count"], 3)
        self.assertEqual([r["index"] for r in dip["orphan_entries"]], [4, 5])
        self.assertIn("dominion_of_canada", dip["blank_ids"])

    def test_explicit_empty_seed_missing_government_and_unknown_owner(self):
        inputs = deepcopy(self.inputs)
        empty = {"unlocked": [], "agenda": []}
        inputs["tech_tree_1900"]["opening"] = {
            "organization:gov_kingdom_of_bhutan": empty,
            "organization:gov_british_empire": empty,
            "organization:gov_south_african_republic": {"unlocked": ["absent_tech"], "agenda": []},
        }
        result = audit.audit(inputs)
        tech = result["technology"]
        self.assertEqual(tech["covered_count"], 1)
        self.assertEqual(tech["empty_unlocked_ids"], ["kingdom_of_bhutan"])
        self.assertEqual(result["polities"]["kingdom_of_bhutan"]["tech_unlocked"], 0)
        self.assertEqual(tech["default_research_ids"], ["orange_free_state"])
        self.assertIn("country_fra", tech["missing_sovereign_seed_ids"])
        self.assertNotIn("dominion_of_canada", tech["missing_government_seed_ids"])
        self.assertEqual(tech["invalid_count"], 1)
        self.assertEqual(tech["orphan_entries"][0]["owner"], "organization:gov_british_empire")

    def test_civic_distribution_includes_zero(self):
        counts = Counter(row["polity"] for row in self.inputs["civic_organizations_1900"]["organizations"])
        distribution = Counter(counts[p] for p in self.ids)
        civic = self.report["civic"]
        self.assertEqual(civic["distribution"], {str(n): total for n, total in distribution.items()})
        self.assertEqual(sum(distribution.values()), 151)
        self.assertEqual(sum(n * total for n, total in distribution.items()), civic["valid_count"])
        self.assertEqual(distribution[0], civic["blank_count"])
        self.assertTrue(civic["mapping_consistent"])

    def test_civic_orphan_duplicate_inactive_and_conflicting_seat(self):
        inputs = deepcopy(self.inputs)
        source = inputs["civic_organizations_1900"]
        seated = next(row for row in source["organizations"] if row["seat"] and row["polity"] != "country_fra")
        source["organizations"] = [
            seated, seated, dict(seated, polity="british_empire"),
            dict(seated, id="organization:civic_other", polity="country_fra"),
            dict(seated, id="organization:civic_inactive", polity="cshapes_gw_552"),
        ]
        civic = audit.audit(inputs)["civic"]
        self.assertFalse(civic["mapping_consistent"])
        self.assertEqual(civic["orphan_count"], 1)
        self.assertEqual(civic["orphan_entries"][0]["polity"], "british_empire")
        self.assertEqual([e["reason"] for e in civic["invalid_entries"]],
                         ["duplicate_organization", "seat_polity_mismatch", "inactive_polity"])
        self.assertEqual(civic["distribution"], {"0": 150, "1": 1})

    def test_trucial_district_cannot_be_reassigned_to_oman(self):
        inputs = deepcopy(self.inputs)
        source = inputs["civic_organizations_1900"]
        dubai = next(r for r in source["organizations"] if r["id"] == "organization:civic_dubai_al_bu_falasah")
        source["organizations"] = [dubai, dict(dubai, id="organization:civic_copy", polity="sultanate_of_muscat_oman")]
        civic = audit.audit(inputs)["civic"]
        self.assertEqual(civic["valid_count"], 1)
        self.assertEqual([e["reason"] for e in civic["invalid_entries"]], ["district_polity_mismatch"])
        self.assertEqual(civic["invalid_entries"][0]["polity"], "sultanate_of_muscat_oman")

    def test_oman_fallback_district_is_specific_to_oman(self):
        inputs = deepcopy(self.inputs)
        source = inputs["civic_organizations_1900"]
        oman = next(row for row in source["organizations"] if row["polity"] == "sultanate_of_muscat_oman")
        source["organizations"] = [oman, dict(oman, id="organization:civic_copy", polity="country_fra")]
        civic = audit.audit(inputs)["civic"]
        self.assertEqual(civic["valid_count"], 1)
        self.assertEqual(civic["invalid_entries"][0]["reason"], "district_polity_mismatch")
        self.assertEqual(civic["invalid_entries"][0]["polity"], "country_fra")


if __name__ == "__main__":
    unittest.main()

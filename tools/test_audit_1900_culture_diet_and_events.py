"""Run with python -B tools/test_audit_1900_culture_diet_and_events.py."""
import copy
from datetime import date, timedelta
import unittest

if __package__:
    from . import audit_1900_culture_diet_and_events as audit
else:
    import audit_1900_culture_diet_and_events as audit


class CultureAuditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report = audit.audit()
        cls.units = cls.report["polities"]
        cls.diet = cls.report["diet"]
        cls.events = cls.report["wave1_b_events"]
        cls.ideology = cls.report["wave2_b_ideology"]
        cls.registry, cls.owners = audit.district_owners()

    def test_deterministic_json_and_markdown(self):
        first = audit.render(self.report)
        self.assertEqual(first, audit.render(audit.audit()))
        for ext, text in first.items():
            self.assertEqual(text, audit.REPORT.with_suffix(ext).read_text(encoding="utf-8"))

    def test_roster_matches_both_sources_including_later_units(self):
        political = audit.read(audit.HIST / "political_units_1900.json")["units"]
        economics = audit.read(audit.ECONOMY)
        fields = economics["field_order"]
        population = {r[fields.index("entity_id")]: r[fields.index("population_value")] for r in economics["rows"]}
        self.assertEqual(len(self.units), 151)
        self.assertEqual(set(self.units), {p["id"] for p in political})
        self.assertEqual({k: u["population"] for k, u in self.units.items()}, population)
        self.assertEqual(sum(population.values()), 1_595_074_246)
        self.assertEqual(self.report["roster"]["inactive_ids"],
                         ["cshapes_gw_5518", "cshapes_gw_5519", "cshapes_gw_552"])

    def test_other_exact_membership_and_population(self):
        rows = self.diet["proposals"]
        expected = {k for k, u in self.units.items() if "Other" in u["profiles"]}
        self.assertEqual(len(expected), 95)
        self.assertCountEqual([r["polity_id"] for r in rows], expected)
        self.assertEqual(sum(r["population"] for r in rows), 175_090_309)
        self.assertEqual(self.units["qing_empire"]["profiles"], ["NorthChina", "SouthChina"])
        self.assertEqual(self.units["russian_empire"]["profiles"], ["Continental"])
        self.assertEqual(self.units["ottoman_empire"]["profiles"], ["NorthAfrica"])

    def test_reuse_and_new_profiles_are_disjoint_and_sourced(self):
        existing = set(self.diet["existing_profiles"])
        self.assertEqual(len(existing), 13)
        for row in self.diet["proposals"]:
            self.assertNotEqual(row["proposed_profile"], "Other")
            self.assertEqual(row["action"], "reuse" if row["proposed_profile"] in existing else "new")
            self.assertTrue(row["area"] and row["zone"] and row["rationale"])
            self.assertTrue(set(row["source_ids"]) and set(row["source_ids"]) <= self.diet["sources"].keys())
        for summary in (self.diet["areas"], self.diet["actions"].values(), self.diet["profile_totals"].values()):
            self.assertEqual(sum(r["count"] for r in summary), 95)
            self.assertEqual(sum(r["population"] for r in summary), 175_090_309)
        self.assertEqual(self.diet["actions"]["reuse"]["count"], 21)
        self.assertEqual(len(self.diet["actions"]["new"]["profiles"]), 25)

    def test_missing_or_duplicate_proposals_rejected(self):
        for groups in (audit.GROUPS[:-1], audit.GROUPS + audit.GROUPS[:1]):
            with self.assertRaises(ValueError):
                audit.proposals(self.units, self.diet["existing_profiles"], groups)

    def test_prior_comparison_detects_per_unit_region_drift(self):
        old = {"base": "98b6d2bb", "date": audit.DAY, "polities": {}}
        for key, row in self.units.items():
            mix = {p + ".rural": 1 for p in row["profiles"]}
            mix[next(iter(mix))] += row["population"] - len(mix)
            old["polities"][key] = {"residents": row["population"], "region_counts": mix}
        audit.compare_prior(self.units, old)
        haiti = old["polities"]["haiti_1900"]
        haiti["region_counts"] = {"LatinAmerica.rural": haiti["residents"]}
        with self.assertRaisesRegex(ValueError, "haiti_1900"):
            audit.compare_prior(self.units, old)

    def test_coverage_partitions_and_joint_gaps(self):
        for result, n in ((self.events["baseline"], 39), (self.events["direct"], 151),
                          (self.events["native"], 151), (self.events, 151), (self.ideology, 151)):
            self.assertEqual((result["covered"], result["denominator"]), (n, 151))
            self.assertEqual(result["percent"], round(100 * n / 151, 2))
            self.assertCountEqual(result["covered_ids"] + result["missing_ids"], self.units.keys())
        gaps = self.report["gaps"]
        self.assertEqual(gaps["both_missing_ids"], [])
        self.assertEqual(gaps["other_missing_ideology"], [])
        joint = {k for k, u in self.units.items() if u["profiles"] == ["Other"]
                 and not u["event_count"] and not u["ideology_default"]}
        self.assertEqual(sorted(joint), gaps["other_and_both_missing_ids"])
        self.assertEqual(joint, set())
        self.assertEqual(gaps["other_and_both_missing_population"], 0)
        self.assertNotIn("按人口降序", audit.markdown(self.report))

    def test_events_resolve_admin_and_separate_new_governments(self):
        self.assertEqual(self.events["baseline"]["event_count"], 300)
        self.assertEqual(self.events["event_count"], 300 + self.events["added_count"])
        self.assertEqual(self.events["orphan_ids"], {})
        self.assertEqual(self.events["indirect_only_ids"], [])
        self.assertIn("cuban_inauguration", self.events["by_polity"]["cuba_occupation_1900"]["district"])
        self.assertEqual(len(self.events["founded_organizations"]), 10)
        self.assertIn("organization:gov_panama_republic_1903", self.events["founded_organizations"])
        self.assertIn("haiti_occupation", self.events["events_without_native_link"])
        self.assertIn("haiti_occupation", self.events["by_polity"]["haiti_1900"]["context"])
        self.assertIn("maji_maji", self.events["by_polity"]["sultanate_of_zanzibar"]["market"])
        self.assertIn("maji_maji", self.events["by_polity"]["cshapes_gw_510"]["context"])
        self.assertNotIn("maji_maji", self.events["by_polity"]["cshapes_gw_510"]["market"])

    def test_original_gaps_closed_independently_of_context(self):
        e = self.events
        self.assertEqual(len(e["baseline"]["missing_ids"]), 112)
        self.assertEqual(len(e["baseline"]["events_without_opening_link"]), 189)
        self.assertEqual(e["events_without_native_link"], e["baseline"]["events_without_opening_link"])
        self.assertEqual(e["events_without_opening_link"], [])
        self.assertEqual(e["backfilled_count"], 189)
        self.assertEqual(e["context_only_ids"], [])
        self.assertEqual((e["active_native"]["covered"], e["active_native"]["denominator"]), (148, 148))
        rows = audit.read(audit.HIST / "events_1900.json")["events"]
        added = audit.event_audit(self.units, rows[audit.BASE_COUNT:], self.registry, self.owners)
        self.assertTrue(set(e["baseline"]["missing_ids"]) <= set(added["direct"]["covered_ids"]))
        self.assertEqual(added["events_without_opening_link"], [])
        self.assertEqual(added["orphan_ids"], {})

    def test_added_hold_windows_fit_the_entire_market_validity_period(self):
        roster = audit.index(audit.read(audit.HIST / "political_units_1900.json")["units"], "id")
        rows = audit.read(audit.HIST / "events_1900.json")["events"][audit.BASE_COUNT:]
        for row in rows:
            for option in row["options"]:
                unit = option["effect"].get("unit")
                if unit is not None:
                    self.assertLessEqual(roster[unit]["valid_from"], row["first_day"], row["id"])
                    release = date.fromisoformat(row["last_day"]) + timedelta(days=option["effect"]["days"])
                    self.assertLessEqual(release.isoformat(), roster[unit]["valid_to"], row["id"])

    def test_sidecar_cannot_create_orphans_duplicate_links_or_effects(self):
        row = {"event_id": "event", "polity_ids": ["haiti_1900"]}
        for invalid in ([{**row, "event_id": "missing"}], [{**row, "polity_ids": ["missing"]}],
                        [row, row], [{**row, "polity_ids": ["haiti_1900"] * 2}],
                        [{**row, "polity_ids": []}], [{**row, "effect": {"type": "record"}}],
                        [{**row, "supporting_url": "unsupported"}]):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                audit.checked_links({"scope": "test", "links": invalid}, {"event"}, self.units)

    def test_orphan_references_do_not_create_event_coverage(self):
        event = {"id": "unknown", "first_day": audit.DAY, "last_day": audit.DAY,
                 "conditions": [{"type": "organization_active", "id": "organization:gov_missing"},
                                {"type": "controller", "admin": 65535, "government": None},
                                {"type": "chosen", "event": "missing_event", "option": "missing"}],
                 "options": [{"id": "hold", "effect": {"type": "market_reserve", "unit": "missing_market"}}]}
        chains = {"groups": {"sample": ["absent"]}, "required_paths": [["unknown", "absent"]]}
        result = audit.event_audit(self.units, [event], self.registry, self.owners, chains)
        self.assertEqual(result["covered"], 0)
        self.assertEqual(set(result["orphan_ids"]), {"organization", "market", "admin", "event", "chain_event"})
        self.assertEqual(result["orphan_ids"]["chain_event"]["absent"], ["required_paths[0]", "sample"])
        self.assertEqual(result["orphan_ids"]["market"]["missing_market"], ["unknown"])

    def test_ideology_default_required_and_overrides_not_double_counted(self):
        self.assertEqual(self.ideology["orphan_ids"], {})
        self.assertEqual(self.ideology["sovereign_missing_ids"], [])
        self.assertEqual(self.ideology["sovereign_count"], 53)
        self.assertEqual(self.ideology["default_rows"], 151)
        self.assertEqual(self.ideology["missing_ids"], [])
        others = {k for k, u in self.units.items() if u["relationship"] != "independent_state"}
        self.assertEqual(len(others), 98)
        self.assertEqual(self.ideology["outside_sovereign_scope"], sorted(others))
        self.assertEqual(self.ideology["active_covered"], 148)
        self.assertEqual(self.ideology["active_count"], 148)
        self.assertEqual(self.ideology["inactive_default_ids"], self.report["roster"]["inactive_ids"])
        self.assertEqual(len(self.ideology["overrides_by_polity"]), 9)
        self.assertEqual(sum(u["district_overrides"] for u in self.units.values()), 64)
        self.assertTrue(all(u["ideology_default"] for u in self.units.values()))

    def test_missing_default_cannot_be_replaced_by_district_or_controller(self):
        data = audit.read(audit.HIST / "ideologies_1900.json")
        missing = {"country_fra", "dominion_of_canada"}
        data["polity_defaults"] = [r for r in data["polity_defaults"] if r["polity_id"] not in missing]
        result = audit.ideology_audit(self.units, data, self.registry, self.owners)
        self.assertEqual(result["covered"], 149)
        self.assertEqual(result["missing_ids"], sorted(missing))
        self.assertEqual(result["sovereign_missing_ids"], ["country_fra"])
        self.assertEqual(result["orphan_ids"]["override_without_default"], ["country_fra"])
        self.assertNotIn("country_fra", result["overrides_by_polity"])

    def test_unknown_ideology_polity_district_and_wrong_owner(self):
        data = audit.read(audit.HIST / "ideologies_1900.json")
        invalid = copy.deepcopy(data["polity_defaults"][0])
        invalid["polity_id"] = "unknown"
        invalid["source_ids"] = ["missing_source"]
        data["polity_defaults"].append(invalid)
        data["district_overrides"][0]["district_id"] = "not_registered"
        data["district_overrides"][1]["polity_id"] = "haiti_1900"
        data["district_overrides"][2]["polity_id"] = "cshapes_gw_750"
        result = audit.ideology_audit(self.units, data, self.registry, self.owners)
        self.assertEqual(result["covered"], 151)
        self.assertEqual(result["orphan_ids"]["polity"], ["unknown"])
        self.assertEqual(result["orphan_ids"]["source"], ["missing_source"])
        self.assertNotIn("unknown", result["outside_sovereign_scope"])
        self.assertEqual(result["orphan_ids"]["district"], ["not_registered"])
        self.assertNotIn("override_without_default", result["orphan_ids"])
        self.assertIn(data["district_overrides"][2]["district_id"], result["orphan_ids"]["district_owner_mismatch"])
        self.assertIn(data["district_overrides"][1]["district_id"], result["orphan_ids"]["district_owner_mismatch"])


if __name__ == "__main__":
    unittest.main()

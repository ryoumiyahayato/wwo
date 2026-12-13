"""Focused tests for the 79742ce8 demand audit. No Rust host or file writes."""
import json
import math
import unittest
from collections import Counter

if __package__:
    from . import audit_1900_household_and_org_demand as audit
else:
    import audit_1900_household_and_org_demand as audit


class DemandAuditTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.audit = audit.build()
        cls.rules = audit.Rules()
        catalogue = audit.read(audit.ALPHA / "commodity_market_1900.json")
        cls.goods = {g["commodity_id"]: g for g in catalogue["commodities"]}

    def test_rebuild_is_deterministic_and_current(self):
        first = audit.reports(self.audit)
        self.assertEqual(first, audit.reports(audit.build()))
        self.assertEqual(json.loads(first[0]), self.audit)
        for suffix, content in zip((".json", ".md"), first):
            path = audit.REPORT.with_suffix(suffix)
            self.assertEqual(content, path.read_text(encoding="utf-8"), suffix)

    def test_67_goods_match_catalogue_and_demand_table(self):
        rows = self.audit["goods"]
        self.assertEqual(len(rows), 67)
        self.assertEqual(set(self.goods), set(rows))
        self.assertEqual(Counter(r["entry"] for r in rows.values()),
                         {"direct": 38, "substitution": 2, "none": 27})
        self.assertEqual({k for k, v in rows.items() if v["entry"] == "substitution"}, {"timber", "wheat"})
        self.assertEqual({k: v["tier"] for k, v in rows.items() if v["entry"] != "none"}, self.rules.tiers)
        for key, row in rows.items():
            self.assertEqual(row["base_price"], self.goods[key]["base_price_centimes"])
            self.assertEqual(row["entry"] == "direct", row["positive_profiles"] > 0)
        self.assertEqual(rows["rice"]["catalogue_daily_per_million"], 0)
        self.assertEqual(rows["rice"]["positive_profiles"], 26)
        self.assertEqual(rows["leather_goods"]["tier"], "ordinary")
        self.assertEqual(rows["silk_goods"]["tier"], "affluent")
        self.assertEqual(rows["clothing"]["tier"], "survival")

    def test_151_ids_and_population_are_conserved(self):
        source = audit.read(audit.HIST / "political_units_1900.json")["units"]
        table = audit.read(audit.ALPHA / "historical_world_economy_1900/countries_compact.json")
        expected = {r[table["field_order"].index("entity_id")]: r[table["field_order"].index("population_value")]
                    for r in table["rows"]}
        rows = self.audit["polities"]
        self.assertEqual(len(rows), 151)
        self.assertEqual(set(rows), {r["id"] for r in source})
        self.assertEqual({k: u["residents"] for k, u in rows.items()}, expected)
        self.assertEqual(sum(u["active"] for u in rows.values()), 148)
        self.assertEqual(sum(u["political_government"] for u in rows.values()), 55)
        for key, unit in rows.items():
            self.assertEqual(sum(unit["region_counts"].values()), expected[key], key)
            self.assertEqual(set(unit["classes"]), set(audit.LABELS))
            self.assertEqual(sum(c["residents"] for c in unit["classes"].values()), expected[key], key)
            self.assertIsNone(unit["classes"]["unclassified"]["basic_bill"])
            self.assertAlmostEqual(sum(unit["parts"].values()), unit["basic_per_person"], places=8)
            self.assertGreater(unit["basic_per_person"], 0)
            for account in unit["classes"].values():
                if account["residents"]:
                    self.assertTrue(account["covers_unrounded"], key)
                    self.assertAlmostEqual(account["basic_per_person"],
                                           account["basic_bill"] / account["residents"], places=8)
        self.assertEqual(self.audit["coverage"]["residents"], 1_595_074_246)

    def test_named_and_background_food_are_separate(self):
        goods = self.audit["goods"]
        self.assertEqual({k for k, v in goods.items() if v["named_food"]},
                         {"bread", "potatoes", "rice", "maize", "pulses", "rye", "preserved_food"})
        self.assertFalse(goods["flour"]["named_food"])
        self.assertEqual(goods["flour"]["tier"], "survival")
        self.assertEqual(goods["preserved_food"]["tier"], "ordinary")

    def test_region_and_cohort_rules(self):
        self.assertEqual(len(self.audit["regional_profiles"]), 26)
        self.assertEqual(self.rules.region("qing_empire", "qing_hist_henan"), "NorthChina")
        self.assertEqual(self.rules.region("qing_empire", "qing_hist_hunan"), "SouthChina")
        self.assertEqual(set(self.audit["polities"]["qing_empire"]["region_counts"]),
                         {"NorthChina.rural", "SouthChina.rural"})
        self.assertEqual(self.rules.region("empire_of_japan", "pool"), "EastAsia")
        self.assertEqual(self.rules.region("cshapes_gw_610", "pool"), "Other")
        self.assertEqual(self.rules.analogues["EastAsia", True], "jp_otsu_pref_tokyo")
        self.assertEqual(audit.apportion(5, [1, 1, 1]), [2, 2, 1])
        self.assertEqual(audit.age_factor({}, self.rules.age_weights), .89)
        self.assertAlmostEqual(audit.age_factor({"age_min": 3, "age_max": 6}, self.rules.age_weights),
                               (.49 + .68) / 2)
        self.assertEqual(self.rules.market_classes(10000, True), [6200, 1500, 1900, 400, 0])
        observed = {"counts": {"Hacendados": 50, "Salaried employees": 50}, "unknown": 0}
        self.assertEqual(self.rules.market_classes(10, False, observed), [0, 0, 5, 5, 0])

    def test_staple_energy_and_annual_conversions(self):
        for region in self.rules.staples:
            for urban in (True, False):
                basket = self.rules.basket(self.goods, region, urban)
                kcal = sum(basket[k]*self.rules.kcal[k]*self.goods[k]["unit_mass_kg"] for k in audit.STAPLES)
                self.assertAlmostEqual(kcal, 1480, places=8)
                self.assertEqual(set(basket), set(self.rules.tiers) - {"wheat", "timber"})
        rural = self.rules.basket(self.goods, "Atlantic", False)
        city = self.rules.basket(self.goods, "Atlantic", True)
        self.assertAlmostEqual(rural["bread"]/city["bread"], .85)
        self.assertAlmostEqual(city["clothing"]*365*1000, 1.55 + .55*1.28)
        self.assertAlmostEqual(city["coal"]*1000, (.24 + 1.28*.42) * (.62*1.25))
        self.assertEqual(rural["electricity_service"], 0)
        self.assertAlmostEqual(city["electricity_service"], .002/365)
        # The only survival-tier price change was vegetable oil, 440 -> 530.
        oil = self.goods["vegetable_oil"]
        self.assertEqual(oil["base_price_centimes"], 530)
        prior = dict(self.goods, vegetable_oil=dict(oil, base_price_centimes=440))
        old_cost = sum(audit.basic_parts(city, prior, self.rules.tiers).values())
        cost = sum(audit.basic_parts(city, self.goods, self.rules.tiers).values())
        self.assertAlmostEqual(old_cost, .206418, places=6)
        self.assertAlmostEqual(cost, .20819219819, places=11)
        self.assertAlmostEqual(cost - old_cost, 90 * city["vegetable_oil"], places=12)
        self.assertEqual(self.rules.basket(self.goods, "SouthChina", False)["rye"], 0)

    def test_preference_budget_reserve_and_price(self):
        scale = self.rules.scale_bp
        for i, (ordinary, affluent) in enumerate(zip([16200, 18000, 24000, 30400, 20000],
                                                    [4860, 6300, 9600, 12920, 7000])):
            self.assertEqual(scale(i, "survival", 0, 0, 10000), 10000)
            self.assertEqual(scale(i, "ordinary", 10000, 10000, 10000), 0)
            self.assertEqual(scale(i, "ordinary", 50000, 15000, 10000), ordinary)
            self.assertEqual(scale(i, "affluent", 50000, 15000, 10000), affluent)
            self.assertEqual(scale(i, "affluent", 30000, 30000, 10000), 0)
            self.assertEqual(scale(i, "ordinary", 50000, 15000, 10000, 2, 1), ordinary*10000//16500)
        self.assertEqual(scale(0, "affluent", 38000, 0, 10000), 0)  # means == threshold
        self.assertGreater(scale(0, "affluent", 38100, 0, 10000), 0)

    def test_quantization_and_wallet_do_not_mask_missing_goods(self):
        self.assertEqual(audit.invoice(1, 55), 1)
        self.assertEqual(audit.invoice(1000, 850), 850)
        milli, bill = audit.rounded_bill({"clothing": .000999, "salt": .001, "milk": 20},
                                         1, self.goods, self.rules)
        self.assertEqual(milli["clothing"], 0)
        self.assertEqual(bill, 1)
        unit = self.audit["polities"]["cshapes_gw_610"]["classes"]["proprietor"]
        self.assertEqual(unit["residents"], 111)
        self.assertGreater(unit["opening_wallet"], unit["basic_bill"])
        self.assertLessEqual({"salt", "rye", "clothing"}, set(unit["lost_to_milli"]))
        for name, row in self.audit["classes"].items():
            if name == "unclassified":
                self.assertIsNone(row["basic_per_person"])
            else:
                self.assertTrue(math.isfinite(row["basic_per_person"]))
                self.assertEqual(row["short_units"], 0)

    def test_firms_and_civic_units_match_recorded_demand_sources(self):
        goods = self.audit["goods"]
        self.assertEqual(self.audit["upkeep"], {"coal": 50, "steel": 10, "pig_iron": 10, "lumber": 20})
        self.assertIn("freight_network", goods["coal"]["input_to"])
        self.assertIn("railway_works", goods["machinery"]["input_to"])
        self.assertEqual(self.audit["service_days"], 28)
        self.assertEqual(goods["cement"]["input_to"], ["thermal_power", "freight_network"])
        self.assertEqual(goods["railway_equipment"]["input_to"], ["freight_network"])
        self.assertEqual(goods["natural_rubber"]["input_to"], ["machine_works"])
        self.assertEqual(goods["jute"]["input_to"], ["cement_works"])
        self.assertEqual(goods["paper"]["event_choices"], 19)
        rows = self.audit["polities"].values()
        self.assertEqual(sum(r["listed_sites"] for r in rows), 72)
        self.assertEqual(sum(sum(r["civic_counts"].values()) for r in rows), 296)
        self.assertEqual(sum(bool(r["civic_counts"]) for r in rows), 148)
        self.assertEqual(self.audit["coverage"]["civic_by_kind"]["LaborUnion"], 32)
        for unit in rows:
            self.assertEqual(bool(unit["civic_counts"]), unit["active"])


if __name__ == "__main__":
    unittest.main()

"""Run from any directory with python -B tests/test_goods_recipe_margins.py."""
import json
import sys
import unittest
from decimal import Decimal
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import audit_goods_recipe_margins as audit


class CatalogueAudit(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report = audit.audit()
        cls.recipes = cls.report["recipes"]
        cls.graph = cls.report["goods"]
        cls.gaps = cls.report["gaps"]

    def test_repeatable_and_matches_published_reports(self):
        first = audit.render(self.report)
        self.assertEqual(first, audit.render(audit.audit()))
        self.assertEqual(json.loads(first[0]), self.report)
        for text, suffix in zip(first, (".json", ".md")):
            self.assertEqual(text, audit.REPORT.with_suffix(suffix).read_text(encoding="utf-8"))

    def test_exact_costs_and_all_edges(self):
        # Recompute independently in catalogue units with decimal prices.
        raw = audit.read(audit.DATA / "alpha/commodity_market_1900.json", parse_float=Decimal)
        prices = {g["commodity_id"]: g["base_price_centimes"] for g in raw["commodities"]}
        self.assertEqual(len(self.graph), 67)
        self.assertEqual(self.graph.keys(), prices.keys())
        self.assertEqual(len(self.recipes), 48)
        for recipe in raw["recipes"]:
            key = recipe["recipe_id"]
            row = self.recipes[key]
            for side, edge, field in [("inputs", "required_by", "input_centimes"),
                                      ("outputs", "produced_by", "output_centimes")]:
                total = sum(Decimal(x["units"]) * prices[x["commodity_id"]] for x in recipe[side])
                self.assertEqual(Decimal(str(row[field])), total, key)
                self.assertEqual({x["commodity_id"] for x in recipe[side]},
                                 {g for g, r in self.graph.items() if key in r[edge]})
            self.assertAlmostEqual(row["output_centimes"] - row["input_centimes"], row["gross_centimes"])
            self.assertAlmostEqual(row["gross_margin_pct"], 100 * row["gross_centimes"] / row["output_centimes"], 6)
        self.assertEqual(self.recipes["oil_refinery"]["output_centimes"], 1952)
        self.assertEqual(self.recipes["farm_livestock"]["output_centimes"], 1598)
        self.assertEqual(self.graph["hides"]["produced_by"], ["farm_livestock", "meat_processing"])

    def test_margin_risks_and_wage_floor(self):
        risk = self.report["risk"]
        self.assertEqual(risk["negative"], ["cigar_rolling", "oil_press", "preserving", "pulp_mill", "soap_works"])
        self.assertEqual(risk["thin"], ["blast_furnace"])
        self.assertEqual(self.recipes["blast_furnace"]["after_wage_centimes"], -4.24)
        self.assertEqual(self.recipes["oil_press"]["gross_centimes"], -57.5)
        for row in self.recipes.values():
            minimum = row["min_output_price_for_positive_after_wage_centimes"]
            if len(row["outputs_milli"]) > 1:
                self.assertIsNone(minimum)
                continue
            quantity = Decimal(next(iter(row["outputs_milli"].values()))) / 1000
            for price in (minimum - 1, minimum):
                sale = quantity * price
                profit = sale - Decimal(str(row["input_centimes"]))
                wage = Decimal("0.72") * max(profit, sale / 10)
                self.assertEqual(profit > wage, price == minimum, row["name_zh"])

    def test_price_feedback_is_not_an_independent_price_list(self):
        effects = self.report["price_effects"]
        self.assertEqual(effects["oil_press"]["scenario_price"], 494)
        soap = effects["oil_press"]["downstream"]["soap_works"]
        self.assertEqual(soap["extra_cost_centimes"], 162)
        self.assertEqual(soap["gross_centimes"], -175)
        self.assertEqual(soap["min_output_price_for_positive_after_wage_centimes"], 620)
        self.assertEqual(self.recipes["soap_works"]["gross_centimes"], -13)
        self.assertEqual(effects["pulp_mill"]["downstream"]["paper_mill"]["extra_cost_centimes"], 400)

    def test_facility_scopes(self):
        sites = self.report["production_sites"]
        self.assertEqual(len(sites), 49)
        self.assertEqual(len({s["recipe_id"] for s in sites.values()}), 29)
        self.assertEqual(len({firm for r in self.recipes.values() for firm in r["historical_firms"]}), 72)
        for key, site in sites.items():
            row = self.recipes[site["recipe_id"]]
            self.assertIn(key, row["catalogue_sites"])
            self.assertEqual(site["gross_centimes_per_batch"], row["gross_centimes"])
        self.assertEqual({k for k, r in sites.items() if r["risk"] == "negative"},
                         {"dawnbay_preserving", "dawnbay_soap"})
        comparison = self.report["stop_comparison"]
        self.assertIsNone(comparison["observed"])
        self.assertEqual(comparison["exposed_seed_recipes"], ["oil_press"])
        self.assertEqual(comparison["base_only_hypothesis"]["minimum_seed_losses_required"], 32)
        self.assertEqual(comparison["exposed_historical_firms"],
                         {"firm:hanyang_iron_works": "blast_furnace", "firm:lever_brothers": "soap_works"})

    def test_direct_gaps_and_upstream_propagation(self):
        self.assertEqual(self.report["counts"]["recipe_inputs"], 37)
        self.assertEqual(len(self.gaps["inputs_without_catalogue_opening_line"]), 20)
        self.assertEqual(self.gaps["inputs_without_catalogue_line_or_district"],
                         ["copper", "industrial_chemicals", "meat", "paper_pulp", "silk_goods", "vegetable_oil"])
        self.assertEqual(self.gaps["inputs_without_any_listed_site_or_district"],
                         ["paper_pulp", "silk_goods", "vegetable_oil"])
        self.assertEqual(self.gaps["unreachable_inputs"], [])
        self.assertEqual(self.gaps["inputs_blocked_at_base_prices"], ["paper_pulp", "vegetable_oil"])
        self.assertEqual(self.gaps["all_goods_blocked_at_base_prices"],
                         ["butter", "candles_matches", "cigars", "paper", "paper_pulp", "perfume_cosmetics",
                          "preserved_food", "soap", "vegetable_oil"])
        self.assertTrue(self.graph["silk_goods"]["reachable_at_positive_gross"])
        self.assertTrue(self.graph["raw_silk"]["smallholder_fallback"])

    def test_household_and_catalogue_definitions(self):
        self.assertEqual(self.gaps["orphan_recipe_outputs"],
                         ["ammunition", "cement", "freight_service", "railway_equipment", "small_arms"])
        self.assertEqual(self.gaps["orphan_resource_only_goods"], ["jute", "natural_rubber"])
        self.assertNotIn("freight_service", self.gaps["orphan_outputs_by_catalogue_demand"])
        self.assertIn("rye", self.gaps["orphan_outputs_by_catalogue_demand"])

    def test_five_unassigned_markets_and_recipients(self):
        rows = {r["market_id"]: r for r in self.report["markets_without_districts"]}
        self.assertEqual({k: r["population"] for k, r in rows.items()}, {
            "market:center:hub:argentina_1900:rosario": 1078542,
            "market:center:hub:cshapes_gw_750:benares": 891144,
            "market:center:hub:united_states_1900:omaha": 102527,
            "market:legacy_aggregate:kingdom_of_belgium": 1642142,
            "market:legacy_aggregate:sultanate_of_zanzibar": 49701,
        })
        self.assertEqual(self.report["counts"]["population_without_districts"], 3764056)
        for r in rows.values():
            self.assertEqual(r["district_count"], 0)
            self.assertEqual(sum(r["resident_pools"].values()), r["population"])
            self.assertEqual(sum(r["recipient_counts"].values()), r["polity_districts"])
            self.assertNotIn(r["market_id"], r["recipient_counts"])
        for suffix, district, winner in [
            ("argentina_1900:rosario", 1509, "market:center:place:buenos_aires"),
            ("cshapes_gw_750:benares", 4438, "market:center:hub:cshapes_gw_750:allahabad"),
        ]:
            candidate, = rows["market:center:hub:" + suffix]["within_two_degrees"]
            self.assertEqual((candidate["admin_id"], candidate["assigned_to"]), (district, winner))
            self.assertLess(candidate["winner_distance_deg"], candidate["distance_deg"])
        omaha = rows["market:center:hub:united_states_1900:omaha"]
        self.assertEqual(omaha["within_two_degrees"], [])
        self.assertGreater(omaha["nearest_district"]["distance_deg"], 2)
        for k, n in (("kingdom_of_belgium", 28), ("sultanate_of_zanzibar", 10)):
            self.assertEqual(rows[audit.domestic(k)]["assignment_counts"], {"nearest": n})

    def test_only_primary_negative_stops_count(self):
        market = "market:center:hub:argentina_1900:rosario"
        loss = {"reason": "NegativeMargin", "day": 30, "assessment": {"replacement_margin": -1}}
        stops = {
            "firm:lever_brothers": loss,
            "firm:market_opening_market_center_hub_argentina_1900_rosario_oil_press": loss,
            "firm:hanyang_iron_works": dict(loss, reason="Strike"),
            "firm:unknown": loss,
        }
        comparison = audit.audit(stops)["stop_comparison"]["observed"]
        self.assertEqual(comparison["negative_margin"], 3)
        self.assertEqual(comparison["by_recipe"], {"soap_works": 1, "oil_press": 1})
        self.assertEqual(comparison["unknown_firms"], 1)
        stops["firm:unknown"] = dict(loss, day=29)
        with self.assertRaisesRegex(ValueError, "single settlement"):
            audit.match_stops(stops, {}, {market}, self.recipes)


class Invariants(unittest.TestCase):
    def test_bad_quantities_and_references(self):
        item = {"commodity_id": "x", "units": 1}
        recipe = {"recipe_id": "test", "name_zh": "测试", "inputs": [], "outputs": [item], "workers_per_batch": 1}
        for outputs in ([], [item, item], [dict(item, commodity_id="unknown")],
                        [dict(item, units=0)], [dict(item, units=0.0001)]):
            with self.subTest(outputs=outputs), self.assertRaises(ValueError):
                audit.recipe_values(dict(recipe, outputs=outputs), {"x": 1})
        with self.assertRaisesRegex(ValueError, "duplicate"):
            audit.index([recipe, recipe], "recipe_id")

    def test_risk_boundaries(self):
        recipe = {"recipe_id": "test", "name_zh": "测试", "workers_per_batch": 1,
                  "inputs": [{"commodity_id": "a", "units": 1}], "outputs": [{"commodity_id": "b", "units": 1}]}
        for cost, risk in [(101, "negative"), (100, "thin"), (91, "thin"), (90, "positive")]:
            self.assertEqual(audit.recipe_values(recipe, {"a": cost, "b": 100})["risk"], risk)

    def test_resource_override_deduplication_and_geography(self):
        district = [5, "unit", 0, 0, 0, 0, 0, 0]
        data = {"site_daily_limits": {"coal": 9}, "sites": [[5, "coal", "a"], [5, "coal", "b"]],
                "strategic_calibration": {"minerals": [], "renewables": [], "market_aliases": {}}}
        self.assertEqual(audit.capacities(data, {5: district}, {"coal"})["coal"], {5: 9000})
        mineral = {"admin_id": 5, "market_polity": "unit", "commodity_id": "coal", "capacity_ceiling_milli": 20,
                   "opening_output_milli": 0, "available_1900_bp": 0}
        data["strategic_calibration"]["minerals"].append(mineral)
        self.assertFalse(audit.capacities(data, {5: district}, {"coal"})["coal"])
        mineral["market_polity"] = "foreign"
        with self.assertRaisesRegex(ValueError, "Mineral"):
            audit.capacities(data, {5: district}, {"coal"})
        area = [5, "unit", 100, 12, 1, 1, 0, 0]
        self.assertEqual(dict(audit.renewable(area, {}))["raw_cotton"], 9)
        self.assertNotIn("natural_rubber", dict(audit.renewable(area, {})))
        self.assertEqual(dict(audit.renewable(area, {(5, "natural_rubber"): (10000, 5000)}))["natural_rubber"], 2)

    def test_all_inputs_required_and_cycles_do_not_self_supply(self):
        def process(inputs, outputs):
            return {"inputs_milli": dict.fromkeys(inputs, 1), "outputs_milli": dict.fromkeys(outputs, 1),
                    "resource_key": None if inputs else outputs[0]}

        rows = {"mill": process("ab", "c"), "joint": process("", "ad"),
                "second": process("d", "e"), "cycle1": process("x", "y"), "cycle2": process("y", "x")}
        self.assertEqual(audit.reachable(rows, {"a": {1}}, rows), set("ade"))
        self.assertEqual(audit.reachable(rows, {"a": {1}, "b": {2}}, rows), set("abcde"))
        self.assertEqual(audit.reachable(rows, {}, rows), set())


if __name__ == "__main__":
    unittest.main()


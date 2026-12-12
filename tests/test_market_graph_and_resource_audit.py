"""Run from the repository root with
python -m unittest discover -s tests -p test_market_graph_and_resource_audit.py
"""
import sys
import unittest
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from scripts import audit_market_graph_and_resources as audit


class GraphTests(unittest.TestCase):
    def test_transit_stops_are_not_markets_and_parallel_links_count_once(self):
        markets = {k: ("unit", k) for k in "ABCD"}
        edges = [("road", "A", "port"), ("rail", "port", "A"), ("sea", "port", "B"),
                 ("river", "B", "landing"), ("transfer", "landing", "C"), ("rail", "D", "yard")]
        graph, physical = audit.market_graph(markets, edges)
        self.assertEqual(audit.station_eccentricity(physical, markets), {"A": 4, "B": 2, "C": 4, "D": 0})
        self.assertEqual(graph, {"A": {"B"}, "B": {"A", "C"}, "C": {"B"}, "D": set()})
        result, hops = audit.graph_summary(graph)
        self.assertEqual(result["isolated"], ["D"])
        self.assertEqual(result["dead_ends"], {"A": "B", "C": "B"})
        self.assertEqual(result["high_hop"], {"A": 2, "C": 2})
        self.assertEqual(result["articulation_markets"], ["B"])
        self.assertEqual(hops["A"], {"A": 0, "B": 1, "C": 2})

    def test_no_routes(self):
        result, _ = audit.graph_summary({"A": set(), "B": set()})
        self.assertEqual(result["component_count"], 2)
        self.assertIsNone(result["high_hop_threshold"])
        self.assertFalse(result["high_hop"])

    def test_domestic_link_uses_capital_once_per_land_component(self):
        net = audit.Network()
        a, b, c = (net.city("u", name) for name in ("a", "b", "c"))
        net.link("rail", a, b)
        net.domestic({"u": ["u", 0, 0, 0, 0, 10, 0, "national_dense"]}, {b}, [])
        self.assertIn(("domestic", "area:u", b), net.edges)
        self.assertIn(("domestic", "area:u", c), net.edges)
        self.assertNotIn(("domestic", "area:u", a), net.edges)

    def test_unnavigable_and_unlocated_reaches(self):
        network = audit.Network()
        network.rivers([
            ["river:congo", ["u"], ["Stanley Pool", "Matadi", "Boma"], 48, 0],
            ["river:test", ["u"], ["Boma", "Unknown delta", "A"], 10, 0],
        ])
        rivers = {(a, b) for mode, a, b in network.edges if mode == "river"}
        self.assertEqual(rivers, {("landing:u:boma", "landing:u:matadi")})


class AllocationTests(unittest.TestCase):
    def test_population_ties_follow_input_order(self):
        self.assertEqual(audit.apportion(5, [1, 1, 1, 0]), [2, 2, 1, 0])

    def test_census_precedes_distance_and_cities_cannot_cross_polities(self):
        districts = {1: [1, "u", 0, 0], 2: [2, "u", 1, 0], 3: [3, "u", 3, 0],
                     4: [4, "v", 0, 0], 5: [5, "u", 0, 0]}
        data = {"census_districts": {"pool": 1}, "census_regions": {"parent": [5]}}
        markets = {"U": ("u", "area:u"), "V": ("v", "area:v"), "X": ("u", "city")}
        result = audit.bind_districts(data, districts, {}, markets, {"pool": "U", "parent": "U"},
                                     {"u": {"X": [0, 0]}, "v": {}}, {"u": "U", "v": "V"})
        self.assertEqual(result, {1: "U", 2: "X", 3: "U", 4: "V", 5: "U"})

    def test_cotton_default_profile_and_integer_thresholds(self):
        self.assertEqual(audit.renewable("raw_cotton", 30000, 100, 0, 0, None), 9)
        self.assertEqual(audit.renewable("raw_cotton", 30000, 100, 0, 0, (16000, 5000)), 72)
        self.assertEqual(audit.renewable("raw_cotton", 40000, 100, 0, 0, (16000, 10000)), 0)
        self.assertEqual(audit.renewable("raw_cotton", 39999, 11, 0, 0, None), 0)
        self.assertEqual(audit.renewable("natural_rubber", 0, 0, 10000, 0, None), 0)

    def test_concentration_uses_capacity_and_handles_absent_supply(self):
        result = audit.concentration("ABC", {"A": 3, "B": 1})
        self.assertEqual(result["hhi_10000"], 6250)
        self.assertEqual(result["blank_ids"], ["C"])
        self.assertIsNone(audit.concentration("ABC", {})["hhi_10000"])


class SchemaTests(unittest.TestCase):
    def setUp(self):
        self.inputs = [
            audit.read("alpha/historical_world_economy_1900/countries_compact.json"),
            audit.read(audit.POPULATION + "world_accounts.json"),
            audit.read(audit.HISTORY + "political_units_1900.json"),
            audit.read("alpha/commodity_market_1900.json"),
            audit.read(audit.HISTORY + "district_resources_1900.json"),
            audit.read(audit.HISTORY + "admin_id_registry.json"),
        ]

    def test_population_shift_preserving_global_total_fails(self):
        rows = self.inputs[0]["rows"]
        rows[0][3] += 1
        rows[1][3] -= 1
        with self.assertRaisesRegex(ValueError, "allocations"):
            audit.validate(*self.inputs)

    def test_missing_or_unregistered_polity_fails(self):
        for value in ("", "unknown", None):
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "market_polity"):
                self.inputs[4]["districts"][0][1] = value
                audit.validate(*self.inputs)

    def test_duplicate_district_and_schema_drift_fail(self):
        rows = self.inputs[4]["districts"]
        rows[1][0] = rows[0][0]
        with self.assertRaisesRegex(ValueError, "duplicate district"):
            audit.validate(*self.inputs)
        self.inputs[0]["field_order"].reverse()
        with self.assertRaisesRegex(ValueError, "country schema"):
            audit.validate(*self.inputs)

    def test_mixed_commodity_fields_fail(self):
        self.inputs[3]["commodities"][-1].pop("unit_mass_kg")
        with self.assertRaisesRegex(ValueError, "Commodity fields"):
            audit.validate(*self.inputs)


class OpeningTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report = audit.audit()

    def test_full_market_roster_and_population_by_polity(self):
        markets = self.report["markets"]
        self.assertEqual(len(markets), 230)
        self.assertEqual(sum(m.startswith("market:center:") for m in markets), 79)
        counted = Counter()
        for row in markets.values():
            counted[row["polity"]] += row["population"]
        rows = audit.read("alpha/historical_world_economy_1900/countries_compact.json")["rows"]
        self.assertEqual(dict(counted), {r[1]: r[3] for r in rows})
        self.assertEqual((len(counted), sum(counted.values())), (151, 1_595_074_246))
        self.assertEqual(sum(r["district_count"] for r in markets.values()), 8722)
        self.assertEqual(self.report["invariants"]["empty_districts"], 0)
        self.assertEqual(self.report["invariants"]["markets_without_districts"],
                         sorted(m for m, row in markets.items() if row["population"] and not row["district_count"]))
        self.assertEqual(self.report["invariants"]["commodities"], 67)

    def test_station_bindings_and_component_partition(self):
        graph = self.report["network"]
        markets = self.report["markets"]
        members = [key for component in graph["components"] for key in component]
        self.assertCountEqual(members, markets.keys())
        self.assertEqual(graph["component_sizes"], {230: 1})
        self.assertEqual(graph["dead_end_count"], 28)
        self.assertEqual(graph["high_hop_threshold"], 7)
        self.assertEqual(graph["high_hop_count"], 65)
        self.assertEqual(graph["isolated_with_local_links"], [])
        self.assertEqual(graph["isolated"], [])
        for market in ("market:legacy_aggregate:bolivia_1900", "market:center:hub:cshapes_gw_590:port_louis"):
            self.assertGreater(markets[market]["degree"], 0)
        self.assertIn("market:center:hub:empire_of_japan:yokohama", markets)
        self.assertIn("market:center:place:dover", markets)
        self.assertNotIn("market:center:place:london", markets)

    def test_supply_and_reachability_partition(self):
        for good, item in self.report["resources"].items():
            with self.subTest(good=good):
                for level, roster in (("polities", {r["polity"] for r in self.report["markets"].values()}),
                                      ("markets", set(self.report["markets"]))):
                    data = item[level]
                    supplies = data["capacity_milli_per_day"]
                    self.assertEqual(sum(supplies.values()), item["capacity_milli_per_day"])
                    self.assertEqual(sorted(roster - supplies.keys()), data["blank_ids"])
                    self.assertEqual(len(roster), data["blank_count"] + data["covered_count"])
                if good in audit.GOODS:
                    for market, row in self.report["markets"].items():
                        hops = row["nearest_supply_hops"][good]
                        self.assertEqual(hops is None, market in item["unreachable_markets"])
                        self.assertEqual(hops == 0, market not in item["markets"]["blank_ids"])

    def test_four_minerals_unreachable_and_isolated_suppliers(self):
        joint = self.report["four_minerals"]
        markets = self.report["markets"]
        missing = sorted(key for key, row in markets.items()
                         if all(row["nearest_supply_hops"][g] is None for g in audit.MINERALS))
        self.assertEqual(joint["none_reachable_markets"], missing)
        self.assertEqual(joint["none_reachable_count"], len(missing))
        self.assertEqual(joint["none_reachable_population"], sum(markets[m]["population"] for m in missing))
        self.assertEqual(joint["isolated_suppliers"], {good: [] for good in audit.MINERALS})
        self.assertEqual(markets["market:legacy_aggregate:cshapes_gw_850"]["nearest_supply_hops"]["crude_petroleum"], 0)
        for good in audit.MINERALS:
            self.assertEqual(self.report["resources"][good]["unreachable_markets"], [])

    def test_mineral_duplicates_closed_sites_and_partial_extraction(self):
        slots = {(r["commodity"], r["admin_id"]): r for r in self.report["four_minerals"]["slots"]}
        self.assertEqual(slots["iron_ore", 8022]["capacity_milli_per_day"], 30_000_000)
        self.assertEqual(slots["copper_ore", 2404]["capacity_milli_per_day"], 0)
        self.assertEqual(slots["copper_ore", 9636]["capacity_milli_per_day"], 0)
        self.assertEqual(slots["crude_petroleum", 6645]["capacity_milli_per_day"], 180_000)
        self.assertEqual(slots["coal", 580]["market"], "market:center:place:berlin")
        self.assertEqual(slots["coal", 9675]["market"], "market:center:hub:united_states_1900:baltimore")
        for good, count in zip(audit.GOODS, (64, 31, 25, 26, 4430), strict=True):
            self.assertEqual(self.report["resources"][good]["covered_districts"], count)


if __name__ == "__main__":
    unittest.main()

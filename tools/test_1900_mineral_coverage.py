"""Opening mineral coverage, following ResourceOpening::load in formal_macro/resources.rs."""
import json
import unittest
from pathlib import Path

DATA = Path(__file__).resolve().parents[1] / "data"
HISTORY = DATA / "world_map" / "historical"

# Minimum working districts and distinct district markets, excluding dormant deposits.
COVERAGE = {
    "coal": (64, 23),
    "iron_ore": (31, 16),
    "copper_ore": (25, 16),
    "crude_petroleum": (26, 11),
}


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def working_limits(data):
    # Several references can describe one deposit. An explicit zero also overrides a site.
    limits = {
        (district, good): data["site_daily_limits"][good] * 1000
        for district, good, _ in data["sites"]
        if good in COVERAGE
    }
    for row in data["strategic_calibration"]["minerals"]:
        good = row["commodity_id"]
        if good in COVERAGE:
            capacity = row["capacity_ceiling_milli"] * row["available_1900_bp"] // 10_000
            limits[row["admin_id"], good] = capacity
    return limits


class MineralCoverageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = read(HISTORY / "district_resources_1900.json")
        cls.markets = {district: polity for district, polity, *_ in cls.data["districts"]}
        cls.limits = working_limits(cls.data)

    def test_opening_geography_and_population(self):
        self.assertEqual(self.data["date"], "1900-01-01")
        self.assertEqual(len(self.data["districts"]), 8722)
        self.assertEqual(len(self.markets), 8722)
        registry = read(HISTORY / "admin_id_registry.json")
        self.assertLessEqual(self.markets.keys(), set(registry.values()))
        # Markets use the complete ID set returned by load_polities, including
        # units whose dated map features start after the first day of January.
        roster = read(HISTORY / "political_units_1900.json")
        polities = {unit["id"] for unit in roster["units"]}
        self.assertEqual(len(polities), len(roster["units"]))
        self.assertEqual(len(polities), 151)
        self.assertTrue(all(self.markets.values()))
        self.assertEqual(set(self.markets.values()), polities)
        accounts = read(DATA / "historical_population_1900" / "world_accounts.json")
        population = sum(row["population_value"] for row in accounts["research_units"])
        self.assertEqual(population, 1_595_074_246)
        countries = read(DATA / "alpha" / "historical_world_economy_1900" / "countries_compact.json")
        fields = countries["field_order"]
        unit, people = fields.index("entity_id"), fields.index("population_value")
        self.assertEqual(len(countries["rows"]), len(polities))
        self.assertEqual({row[unit] for row in countries["rows"]}, polities)
        self.assertEqual(sum(row[people] for row in countries["rows"]), population)

    def test_mineral_bindings_and_daily_units(self):
        catalogue = read(DATA / "alpha" / "commodity_market_1900.json")
        masses = {row["commodity_id"]: row["unit_mass_kg"] for row in catalogue["commodities"]}
        for good in COVERAGE:
            self.assertEqual(masses[good], 1000, good)
        for district, good, source in self.data["sites"]:
            if good in COVERAGE:
                self.assertIn(district, self.markets)
                self.assertTrue(source)
        seen = set()
        for row in self.data["strategic_calibration"]["minerals"]:
            district, good = row["admin_id"], row["commodity_id"]
            with self.subTest(district=district, good=good):
                self.assertNotIn((district, good), seen)
                seen.add((district, good))
                self.assertEqual(row["market_polity"], self.markets[district])
                self.assertTrue(row["name"] and row["note"] and row["source"].startswith("https://"))
                self.assertLessEqual(abs(row["longitude_milli"]), 180_000)
                self.assertLessEqual(abs(row["latitude_milli"]), 90_000)
                ceiling, share = row["capacity_ceiling_milli"], row["available_1900_bp"]
                self.assertIs(type(ceiling), int)
                self.assertIs(type(share), int)
                self.assertGreater(ceiling, 0)
                if good in COVERAGE:
                    self.assertEqual(ceiling, self.data["site_daily_limits"][good] * 1000)
                self.assertTrue(0 <= share <= 10_000)
                self.assertEqual(row["opening_output_milli"], 0)
                if (row["first_commercial_year"] or 0) > 1900:
                    self.assertEqual(share, 0)

    def test_working_districts_and_markets(self):
        for good, (min_districts, min_markets) in COVERAGE.items():
            districts = {i for (i, g), limit in self.limits.items() if g == good and limit > 0}
            markets = {self.markets[i] for i in districts}
            with self.subTest(good=good):
                self.assertGreaterEqual(len(districts), min_districts)
                self.assertGreaterEqual(len(markets), min_markets)

    def test_historical_fields(self):
        # District anchors prevent unrelated additions from masking a lost field.
        fields = {
            # Rhondda, Ruhr, Donbas, Jharia, Pingxiang, Natal, Yubari, Newcastle, Illinois
            "coal": (486, 584, 867, 4444, 2481, 9304, 9532, 9579, 9650),
            # Briey, Hayange, Differdange, Grangesberg, Bilbao, Urals, Daye, Mesabi
            "iron_ore": (216, 3470, 5461, 8007, 3247, 1078, 2463, 9660),
            # Atacama, Rio Tinto, Mansfeld, Gadabay, Besshi, Mount Lyell, Bisbee, Butte
            "copper_ore": (2407, 3199, 581, 951, 9569, 9584, 9639, 9663),
            # Baku, Grozny, Boryslav, Prahova, Borneo, Yenangyaung, Niitsu, Ohio
            "crude_petroleum": (956, 982, 8820, 7282, 4337, 6033, 9546, 9672),
        }
        for good, districts in fields.items():
            for district in districts:
                self.assertGreater(self.limits[district, good], 0, (district, good))

    def test_shared_slots_and_later_deposits(self):
        # Saar and Chikuho share pre-existing district slots with Essen and Miike.
        for district in (580, 9571):
            self.assertEqual(self.limits[district, "coal"], 90_000_000)
        self.assertEqual(self.limits[956, "crude_petroleum"], 18_000_000)  # Two Baku sites
        self.assertEqual(self.limits[9680, "crude_petroleum"], 1_800_000)  # Corsicana
        for good, districts in {
            "coal": (9705,),  # Fushun
            "iron_ore": (4444, 4419, 9604),  # Noamundi, Gorumahisani, Ipanema
            "copper_ore": (2404, 9636),  # Chuquicamata and Kennecott override legacy sites
            "crude_petroleum": (4545, 7453, 1922),  # Later Gulf fields
        }.items():
            for district in districts:
                self.assertEqual(self.limits[district, good], 0, (district, good))


if __name__ == "__main__":
    unittest.main()

"""Working district slots in ResourceOpening::load and endowments::renewable_limits."""
import json
import unittest
from pathlib import Path

DATA = Path(__file__).resolve().parents[1] / "data"
HISTORY = DATA / "world_map" / "historical"

MINERALS = {"sulfur", "limestone", "salt", "nitrates", "phosphate_guano"}
# Distinct districts and their market polities, after integer rounding.
MIN_COVERAGE = {
    "natural_rubber": (376, 27),
    "sulfur": (19, 8),
    "limestone": (22, 15),
    "salt": (1996, 121),
    "raw_silk": (1246, 35),
    "wool": (5943, 137),
    "timber": (3922, 124),
    "nitrates": (3, 2),
    "phosphate_guano": (20, 11),
    "raw_cotton": (4430, 134),
    "jute": (1005, 25),
}


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def land_limits(row, profiles):
    district, _, lon, lat, *areas = row
    # The table stores coordinates to millidegrees and areas to hundredths.
    x, y = round(lon * 1000), round(abs(lat) * 1000)
    crops, forest, pasture, coast = (round(value * 100) for value in areas)
    yields = {
        "timber": forest * 220,
        "wool": pasture * 45,
        "salt": coast * 3000 if y < 45000 else 0,
        "natural_rubber": forest * 4 if y < 16000 else 0,
        "raw_silk": crops * 12 if y < 42000 and 65000 <= x < 145000 else 0,
        "raw_cotton": crops * 90 if y < 40000 else 0,
        "jute": crops * 75 if y < 32000 and 60000 <= x < 130000 else 0,
    }
    defaults = {"natural_rubber": 0, "raw_cotton": 1000}
    for good, amount in yields.items():
        profile = profiles.get((district, good))
        factor = profile["capacity_bp"] if profile else defaults.get(good, 10000)
        share = profile["available_1900_bp"] if profile else 10000
        # Each of the three integer divisions truncates separately.
        available = amount // 100 * factor // 10000 * share // 10000
        if available:
            yield good, available


def working_limits(data):
    calibration = data["strategic_calibration"]
    profiles = {}
    for row in calibration["renewables"]:
        for district in row["districts"]:
            profiles.setdefault((district, row["commodity_id"]), row)
    # Repeated site references share a slot. Calibration replaces its daily
    # limit, including explicit closure. Land and coastal capacity then add.
    limits = {
        (district, good): round(data["site_daily_limits"][good] * 1000)
        for district, good, _ in data["sites"]
    }
    for row in calibration["minerals"]:
        limits[row["admin_id"], row["commodity_id"]] = (
            row["capacity_ceiling_milli"] * row["available_1900_bp"] // 10000
        )
    for row in data["districts"]:
        for good, available in land_limits(row, profiles):
            key = (row[0], good)
            limits[key] = limits.get(key, 0) + available
    return limits


def coverage(data, limits):
    aliases = data["strategic_calibration"]["market_aliases"]
    markets = {i: aliases.get(polity, polity) for i, polity, *_ in data["districts"]}
    active = {}
    for (district, good), limit in limits.items():
        if limit > 0:
            active.setdefault(good, set()).add(district)
    return {
        good: (len(ids), len({markets[i] for i in ids}))
        for good, ids in active.items()
    }


class IndustrialRawMaterialTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = read(HISTORY / "district_resources_1900.json")
        cls.districts = {row[0]: row for row in cls.data["districts"]}
        cls.calibration = cls.data["strategic_calibration"]
        cls.limits = working_limits(cls.data)

    def test_catalogue_and_active_coverage(self):
        catalogue = read(DATA / "alpha" / "commodity_market_1900.json")
        masses = {r["commodity_id"]: r["unit_mass_kg"] for r in catalogue["commodities"]}
        counts = coverage(self.data, self.limits)
        for good, (districts, markets) in MIN_COVERAGE.items():
            with self.subTest(good=good):
                self.assertEqual(masses[good], 1000)
                self.assertGreaterEqual(counts[good][0], districts)
                self.assertGreaterEqual(counts[good][1], markets)

    def test_historical_districts(self):
        fields = {
            # Amazonas, Pará, Congo, Perak, Kalutara, West Java, San Juan, Kilwa, Sarawak
            "natural_rubber": (9586, 9595, 2563, 6283, 5414, 4339, 6464, 8634, 6325),
            # Sicily, Romagna, Milos, Esan, Kuju, Datun, Popocatépetl
            "sulfur": (4753, 4755, 4745, 4664, 4071, 9532, 9575, 8578, 9624),
            # Buxton, Wülfrath, Putilovo, Khasi Hills, Daye, Bedford, Sterkfontein, Geelong
            "limestone": (474, 580, 608, 4434, 2463, 9651, 9290, 9582),
            # Cheshire, Stassfurt, Bakhmut, Zigong, Changlu, Sambhar, Khewra, Saginaw
            "salt": (468, 581, 867, 9712, 9715, 4436, 6703, 9659),
            # Gunma, Nagano, Zhejiang, Como, Cuneo, Alès, Bursa, Mount Lebanon, Rasht
            "raw_silk": (9541, 9551, 2487, 4813, 4794, 107, 8457, 5252, 4570),
            "wool": (1477, 6650, 9579, 9581, 9583),
            "timber": (8024, 9580, 9582, 9583, 9660, 9701),
            "nitrates": (2396, 2404, 4450),
            "phosphate_guano": (324, 1724, 4474, 8415, 9677),
            "jute": (1848,),
        }
        for good, districts in fields.items():
            for district in districts:
                self.assertGreater(self.limits.get((district, good), 0), 0, (district, good))

    def test_mineral_slots_leave_existing_sites_and_coastal_salt_intact(self):
        sites = {(i, good) for i, good, _ in self.data["sites"]}
        daily = self.data["site_daily_limits"]
        for row in self.calibration["minerals"]:
            i, good = row["admin_id"], row["commodity_id"]
            if good not in MINERALS:
                continue
            with self.subTest(district=i, good=good):
                self.assertNotIn((i, good), sites)
                self.assertEqual(row["capacity_ceiling_milli"], daily[good] * 1000)
                self.assertEqual(row["market_polity"], self.districts[i][1])
                self.assertEqual(row["opening_output_milli"], 0)
                self.assertTrue(0 < row["available_1900_bp"] <= 10000)
                expected = row["capacity_ceiling_milli"] * row["available_1900_bp"] // 10000
                self.assertEqual(self.limits[i, good], expected)
        # The original daily ceilings also apply when several records share a site.
        for i, good, limit in (
            (476, "limestone", 20_000_000), (7089, "salt", 8_500_000),
            (2396, "nitrates", 4_500_000), (8415, "phosphate_guano", 3_500_000),
            (3199, "sulfur", 1_800_000), (9655, "sulfur", 1_800_000),
            (9680, "sulfur", 1_800_000),
            (3165, "salt", 75_030), (4740, "salt", 71_610), (9601, "salt", 115_440),
        ):
            self.assertEqual(self.limits[i, good], limit, (i, good))

    def test_explicit_fibre_and_timber_sites_only_fill_gaps(self):
        seen = set()
        site_milli = {"raw_silk": 125, "wool": 40_000, "timber": 100_000}
        for i, good, source in self.data["sites"]:
            if good not in site_milli:
                continue
            with self.subTest(district=i, good=good):
                self.assertNotIn((i, good), seen)
                seen.add((i, good))
                self.assertTrue(source.startswith("https://"))
                self.assertNotIn(good, dict(land_limits(self.districts[i], {})))
                self.assertEqual(self.limits[i, good], site_milli[good])

    def test_rubber_profiles_and_forest_constraints(self):
        seen = set()
        for row in self.calibration["renewables"]:
            if row["commodity_id"] != "natural_rubber":
                continue
            self.assertEqual(
                set(row),
                {"name", "districts", "commodity_id", "source", "capacity_bp", "available_1900_bp"},
            )
            self.assertTrue(row["name"] and row["districts"] and row["source"].startswith("https://"))
            self.assertTrue(0 < row["capacity_bp"] <= 20000)
            self.assertTrue(0 < row["available_1900_bp"] <= 10000)
            for i in row["districts"]:
                self.assertIn(i, self.districts)
                self.assertNotIn(i, seen)
                seen.add(i)
        for i, district in self.districts.items():
            if self.limits.get((i, "natural_rubber"), 0):
                self.assertIn(i, seen)
                self.assertLess(abs(district[3]), 16)
                self.assertGreater(district[5], 0)
        # No forest in this Perak fragment. Early plantations retain partial availability.
        self.assertNotIn((6284, "natural_rubber"), self.limits)
        for i, amount in ((6283, 2772), (5414, 203), (4339, 2031), (6325, 2532)):
            self.assertEqual(self.limits[i, "natural_rubber"], amount)


if __name__ == "__main__":
    unittest.main()

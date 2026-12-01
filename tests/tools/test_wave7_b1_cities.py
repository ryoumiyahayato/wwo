"""Metadata fixtures verify exact restoration, never supply simulation inputs."""
import copy
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch
import urllib.error
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/world_data"))
import prepare_wave7_b1_cities as cities


def reserve(capacity=0):
    return {"type": "reserved_industrial", "parcel_id": [1, -2],
            "availability": "unallocated", "capacity_m2": capacity, "point": [1.2, 3.4]}


def archive(row, extra=None):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as output:
        output.writestr(cities.CATALOGUE, json.dumps({"cities": [row]}))
        for name, content in (extra or {}).items():
            output.writestr(name, content)
    return zipfile.ZipFile(data)


class CityMetadata(unittest.TestCase):
    def test_exact_published_zero_capacity_is_retained(self):
        row = {"id": "city_a", "plan": "city_a-r14.geojson", "reserves": [reserve()]}
        with archive(row) as source:
            _, plans, origins = cities.collect(source, {"city_a"})
        self.assertEqual(plans[row["plan"]], {"city_id": "city_a", "reserves": row["reserves"]})
        self.assertEqual(origins["city_a"]["member"], cities.CATALOGUE)

    def test_missing_catalogue_reserves_use_only_the_exact_original_plan(self):
        row = {"id": "city_a", "plan": "city_a-r14.geojson"}
        value = {"city_id": "city_a", "reserves": [reserve(4000)]}
        plan = '{"type":"FeatureCollection","wwo":' + json.dumps(value) + ',"features":[]}'
        with archive(row, {"city-models/" + row["plan"]: plan}) as source:
            _, plans, origins = cities.collect(source, {"city_a"})
        self.assertEqual(plans[row["plan"]], value)
        self.assertEqual(origins["city_a"]["field"], "wwo")
        with archive(row) as source, self.assertRaisesRegex(ValueError, "missing"):
            cities.collect(source, {"city_a"})

    def test_missing_city_bad_capacity_and_unsafe_paths_fail(self):
        row = {"id": "city_a", "plan": "city_a.geojson", "reserves": [reserve()]}
        with archive(row) as source, self.assertRaisesRegex(ValueError, "roster"):
            cities.collect(source, {"city_a", "city_b"})
        for capacity in (-1, 2**32, True):
            bad = copy.deepcopy(row)
            bad["reserves"][0]["capacity_m2"] = capacity
            with archive(bad) as source, self.assertRaisesRegex(ValueError, "reserve fields"):
                cities.collect(source, {"city_a"})
        for name in ("../plan.json", "a\\b.json", "C:plan.json"):
            with self.assertRaises(ValueError):
                cities.plan_name(name)

    def test_published_data_prefix_is_accepted_but_alias_duplicates_are_not(self):
        row = {"id": "city_a", "plan": "a.geojson", "reserves": [reserve()]}
        payload = io.BytesIO()
        with zipfile.ZipFile(payload, "w") as output:
            output.writestr("data/" + cities.CATALOGUE, json.dumps({"cities": [row]}))
        with zipfile.ZipFile(payload) as source:
            _, _, origins = cities.collect(source, {"city_a"})
            self.assertEqual(origins["city_a"]["member"], "data/" + cities.CATALOGUE)
        with archive(row, {"data/" + cities.CATALOGUE: json.dumps({"cities": [row]})}) as source:
            with self.assertRaisesRegex(ValueError, "duplicate"):
                cities.collect(source, {"city_a"})

    def test_existing_geometry_and_unrelated_files_are_preserved(self):
        value = {"city_id": "city_a", "reserves": [reserve()]}
        content = json.dumps({"cities": [{"id": "city_a", "plan": "a.geojson"}]}).encode()
        with tempfile.TemporaryDirectory() as directory:
            data = Path(directory)
            target = data / "city-models"
            target.mkdir()
            full = '{"type":"FeatureCollection","wwo":' + json.dumps(value) + ',"features":[{"geometry":{}}]}'
            (target / "a.geojson").write_text(full, encoding="utf-8")
            (target / "other.wcb").write_bytes(b"untouched")
            cities.install(data, content, {"a.geojson": value})
            self.assertEqual((target / "a.geojson").read_text(), full)
            self.assertEqual((target / "other.wcb").read_bytes(), b"untouched")
            changed = copy.deepcopy(value)
            changed["reserves"][0]["capacity_m2"] = 999
            with self.assertRaisesRegex(ValueError, "refusing"):
                cities.install(data, content, {"a.geojson": changed})
            self.assertEqual((target / "a.geojson").read_text(), full)

    def test_download_bounds_and_token_do_not_cross_redirect(self):
        metadata = {"id": cities.ASSET_ID, "name": cities.ASSET_NAME, "size": 3, "state": "uploaded"}
        opener = Mock()
        redirect = urllib.error.HTTPError(cities.ASSET_URL, 302, "Found",
                                          {"Location": "https://release-assets.githubusercontent.com/example?signed=yes"}, None)
        opener.open.side_effect = [io.BytesIO(json.dumps(metadata).encode()), redirect]
        with tempfile.TemporaryDirectory() as directory, patch.object(cities, "ASSET_SIZE", 3), \
                patch.object(cities.urllib.request, "build_opener", return_value=opener), \
                patch.object(cities.urllib.request, "urlopen", return_value=io.BytesIO(b"zip")) as public:
            target = Path(directory) / "asset.zip"
            self.assertEqual(cities.download("test-private-token", target), 3)
            self.assertEqual(target.read_bytes(), b"zip")
            self.assertIn("Authorization", opener.open.call_args_list[0].args[0].headers)
            self.assertNotIn("Authorization", public.call_args.args[0].headers)
        with self.assertRaisesRegex(ValueError, "size limit"):
            cities.limited_read(io.BytesIO(b"too long"), 3)


if __name__ == "__main__":
    unittest.main()

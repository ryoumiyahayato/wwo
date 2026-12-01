from __future__ import annotations

import copy
import json
import sys
import tempfile
from functools import lru_cache
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from tools import world_data_coverage_audit as audit  # noqa: E402


@lru_cache(maxsize=1)
def _repository_manifest_fixture() -> dict:
    # The module mutates copies of this real repository fixture, never source
    # files. The determinism test below still performs a fresh second build.
    return audit.build_manifest(ROOT)


def _repository_manifest() -> dict:
    return copy.deepcopy(_repository_manifest_fixture())


def test_full_world_map_coverage_is_valid_and_complete() -> None:
    manifest = _repository_manifest()
    data_root = ROOT / "data/world_map"
    source_paths = {path.relative_to(data_root).as_posix()
                    for path in data_root.rglob("*.json") if path.is_file()}
    assert manifest["validation"]["valid"], manifest["validation"]["errors"]
    assert manifest["file_count"] == len(source_paths)
    assert {row["path"] for row in manifest["files"]} == source_paths
    assert {"historical/political_units_1900.json", "historical/flags_1900.json",
            "historical/historical_admin1_1900.json"} <= source_paths
    assert manifest["total_file_size_bytes"] > 49_000_000
    assert len(manifest["runtime_loader_paths"]) == 16
    assert manifest["runtime_supporting_paths"] == [
        "country_flag_palettes.json",
        "strategic_military_overlay.json",
    ]
    assert manifest["categories"]["runtime_loader"]["file_count"] == 16
    assert manifest["categories"]["runtime_supporting"]["file_count"] == 2
    assert manifest["categories"]["city_detail_country_shard"]["file_count"] == 143
    assert manifest["categories"]["city_detail_region_shard"]["file_count"] == 13
    historical_paths = {path.relative_to(data_root).as_posix()
                        for path in (data_root / "historical").rglob("*.json") if path.is_file()}
    historical_paths.update({"historical_political_entities_1900.json", "world_admin1.json"})
    assert manifest["categories"]["historical"]["file_count"] == len(historical_paths)
    assert {row["path"] for row in manifest["files"] if row["category"] == "historical"} == historical_paths
    assert all(item["parse_status"] == "ok" for item in manifest["files"])
    # These two later transport/provenance inputs are inventoried but have no
    # dedicated category in the existing coverage tool. Do not hide new ones.
    assert {row["path"] for row in manifest["files"] if row["category"] == "uncategorized"} == {
        "shipping_geometry.json", "territory_source_registry.json",
    }


def test_manifest_serialization_and_report_are_deterministic() -> None:
    first = _repository_manifest()
    second = audit.build_manifest(ROOT)
    first_text = json.dumps(first, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    second_text = json.dumps(second, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    assert first_text == second_text
    assert audit.render_markdown(first) == audit.render_markdown(second)


def test_large_structure_inventory_and_categories_are_present() -> None:
    manifest = _repository_manifest()
    country_records = manifest["categories"]["city_detail_country_shard"]["record_count"]
    region_records = manifest["categories"]["city_detail_region_shard"]["record_count"]
    assert country_records > 40_000
    assert region_records > 30_000
    assert country_records + region_records > 80_000
    assert manifest["categories"]["historical"]["geometry_vertex_count"] > 100_000
    assert manifest["categories"]["runtime_loader"]["geometry_vertex_count"] > 80_000
    assert manifest["schema_families"]
    for summary in manifest["categories"].values():
        assert summary["largest_files"]
        assert summary["parse_error_count"] == 0


def test_manifest_rejects_missing_and_malformed_inputs() -> None:
    manifest = _repository_manifest()
    manifest["files"] = manifest["files"][:-1]
    errors = audit._validation(manifest, ROOT / "data" / "world_map")
    assert any(error.startswith("missing files:") for error in errors)
    assert "category file counts do not cover files" in errors

    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        malformed = root / "malformed.json"
        malformed.write_text("{not valid json", encoding="utf-8")
        profile = audit._profile_file(root, malformed)
        assert profile["parse_status"].startswith("error: JSONDecodeError")

def test_manifest_rejects_unexpected_source_inventory() -> None:
    manifest = _repository_manifest()
    manifest["files"].append({**manifest["files"][0], "path": "unexpected_added.json"})
    errors = audit._validation(manifest, ROOT / "data" / "world_map")
    assert any(error.startswith("extra files:") for error in errors)

if __name__ == "__main__":
    test_full_world_map_coverage_is_valid_and_complete()
    test_manifest_serialization_and_report_are_deterministic()
    test_large_structure_inventory_and_categories_are_present()
    test_manifest_rejects_missing_and_malformed_inputs()
    test_manifest_rejects_unexpected_source_inventory()
    print("World-data coverage audit tests: 5 passed")

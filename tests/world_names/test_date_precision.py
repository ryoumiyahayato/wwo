"""Validate historical date precision without inventing source month/day values."""
from __future__ import annotations

import copy
from datetime import date
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from tools.world_names import world_names as wn
from tools.world_names.review_candidates import _validate_candidate_dates


def alias_documents(valid_from, valid_to):
    record = {"id": "region:date_fixture", "name": "Historical name",
              "valid_from": valid_from, "valid_to": valid_to}
    envelope = wn.RecordEnvelope(record, "fixture.json", "$.units[0]", "region", "historical", "1900-snapshot")
    inventory = {"schema_version": wn.SCHEMA_VERSION, "normalizer_id": wn.NORMALIZER_ID,
                 "scope": {}, "source_coverage": {}, "entities": [{
                     "entity_id": record["id"], "entity_id_kind": "stable_id", "entity_type": "region",
                     "canonical_current_name": record["name"], "existing_display_names": [record["name"]],
                     "existing_aliases": [], "source_files": ["fixture.json"],
                     "historical_period": "1900-snapshot", "name_records": wn._name_observations(envelope),
                 }]}
    aliases = wn.build_alias_records(inventory)
    collisions = wn.build_collision_report(inventory, aliases)
    collisions["summary"]["id_name_disagreement_candidates"] = len(collisions["id_name_disagreement_candidates"])
    index = wn.build_search_index(aliases, inventory)
    return inventory, aliases, collisions, index


class DatePrecisionTests(unittest.TestCase):
    def test_valid_precisions_use_calendar_bounds(self):
        cases = {
            "1900": (date(1900, 1, 1), date(1900, 12, 31)),
            "1900-02": (date(1900, 2, 1), date(1900, 2, 28)),
            "2000-02": (date(2000, 2, 1), date(2000, 2, 29)),
            "2024-02-29": (date(2024, 2, 29), date(2024, 2, 29)),
            "0001": (date(1, 1, 1), date(1, 12, 31)),
            "9999-12": (date(9999, 12, 1), date(9999, 12, 31)),
        }
        for value, expected in cases.items():
            with self.subTest(value=value):
                actual = wn._parse_date(value)
                self.assertIsNotNone(actual)
                self.assertEqual((actual.earliest, actual.latest), expected)

    def test_malformed_and_impossible_dates_stay_invalid(self):
        invalid = ("", "190", "19000", "0000", "1900-0", "1900-00", "1900-13",
                   "1900-2", "1900-02-1", "1900-02-29", "2000-02-30", "1900-04-31",
                   "1900-01-00", "19000101", "1900-W01-1", "1900/01/01",
                   "1900-01-01T00:00:00", " 1900", "1900 ", "１９００", 1900, True, [], {})
        for value in invalid:
            with self.subTest(value=value):
                self.assertIsNone(wn._parse_date(value))
                errors = _validate_candidate_dates({"valid_from": value, "valid_to": None}, "fixture")
                self.assertTrue(any("invalid valid_from" in error for error in errors))

    def test_partial_endpoints_are_compared_at_their_actual_precision(self):
        intervals = (("1900", "1900-01-01"), ("1900-12-31", "1900"),
                     ("1900-02-15", "1900-02"), ("1900-02", "1900-02-01"),
                     ("1900", "1900"), ("1900-01-01", "1900-01-01"),
                     (None, "1900"), ("1900", None), (None, None))
        for start, end in intervals:
            with self.subTest(start=start, end=end):
                record = {"valid_from": start, "valid_to": end}
                self.assertEqual(_validate_candidate_dates(record, "fixture"), [])
                self.assertEqual(wn.validate_artifacts(*alias_documents(start, end)), [])

    def test_definitely_inverted_intervals_remain_rejected(self):
        intervals = (("1901", "1900"), ("1900-03", "1900-02"),
                     ("1900-02-01", "1900-01"), ("1900-06-12", "1900-06-11"),
                     ("1986", "1985-12-31"), ("1901-01", "1900"))
        for start, end in intervals:
            with self.subTest(start=start, end=end):
                errors = _validate_candidate_dates({"valid_from": start, "valid_to": end}, "fixture")
                self.assertTrue(any("inverted date range" in error for error in errors))
                errors = wn.validate_artifacts(*alias_documents(start, end))
                self.assertTrue(any("inverted date range" in error for error in errors))

    def test_existing_irish_year_precision_evidence_is_preserved(self):
        # These are the five source records behind the twelve reported invalid
        # fields (name/historical_name, with two year endpoints for Waterford).
        records = (
            ("Galway", "1899-03-25", "1986"),
            ("Kilkenny", "1899-03-25", "1955"),
            ("Waterford", "1896", "1944"),
            ("Irvinestown No. 2 Rural District", "1899-03-25", "1902"),
            ("Pembroke Urban District", "1899-03-25", "1930"),
        )
        for name, start, end in records:
            with self.subTest(name=name):
                candidate = {"name": name, "valid_from": start, "valid_to": end}
                before = copy.deepcopy(candidate)
                self.assertEqual(_validate_candidate_dates(candidate, name), [])
                self.assertEqual(candidate, before)
                documents = alias_documents(start, end)
                self.assertEqual(wn.validate_artifacts(*documents), [])
                alias = documents[1]["aliases"][0]
                self.assertEqual((alias["valid_from"], alias["valid_to"]), (start, end))

    def test_alias_validator_rejects_noncanonical_iso_and_invalid_calendar_days(self):
        for value in ("19000101", "1900-W01-1", "1900-02-29", "1900-13"):
            with self.subTest(value=value):
                errors = wn.validate_artifacts(*alias_documents(value, None))
                self.assertTrue(any("invalid valid_from" in error for error in errors))


if __name__ == "__main__":
    unittest.main()

"""Small fixtures exercise reporting integrity, never substitute for native runs."""
from __future__ import annotations

import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/world_data"))
import plot_wave7_b1 as plot
import run_wave7_b1 as runner


def fixture(days=30, requested=None, status="completed"):
    scope = {
        "output_constant_minor": 1200.0, "output_current_minor": 1300.0,
        "price_indices": {"staple": 100.0, "coal": 101.0,
                          "iron_steel": 102.0, "textiles": 103.0},
        "treasury_cash_minor": 200, "government_debt_minor": 0,
        "enterprises": {"total": 2, "operating": 1, "stopped": 1,
                        "bankrupt": 0, "unobserved": 0, "operating_rate": .5},
        "population": 1000, "nutrition_mean": .9, "nutrition_population_covered": 1000.0,
        "undernourished_population": 0.0, "famine_deaths_cumulative": 0,
        "unrest_mean_bp": 500.0, "unrest_peak_bp": 1000,
        "admin_regions": 3, "admin_regions_with_markets": 2, "admin_regions_without_markets": 1,
        "active_wars": 0, "active_crises": 0,
        "market_count": 1,
    }
    sample_days = sorted({0, *range(30, days + 1, 30), days})
    return {
        "schema_version": 1,
        "metadata": {"requested_days": days if requested is None else requested,
                     "completed_days": days, "status": status,
                     "elapsed_seconds": 10.0, "days_per_second": days / 10,
                     "start_date": "1900-01-01", "end_date": "fixture date",
                     "build_profile": "fixture_only"},
        "samples": [{"day": day, "date": "fixture date", "global": copy.deepcopy(scope),
                     "countries": {unit: copy.deepcopy(scope) for unit, _, _ in plot.COUNTRIES}}
                    for day in sample_days],
        "daily_ledger": [{"day": day, "daily_difference": 0,
                          "cumulative_difference": 0, "maximum_account_difference": 0,
                          "scopes": {name: {"accounts_checked": 2,
                                            "daily_account_difference": 0,
                                            "maximum_account_difference": 0,
                                            "absolute_account_difference": 0,
                                            "invalid_accounts": 0}
                                     for name in ["global", *(c[0] for c in plot.COUNTRIES),
                                                  "other_countries", "unattributed"]}}
                         for day in range(1, days + 1)],
        "first_breaches": [],
        "performance": {"domain_seconds": {"economy_population": 6.0, "livelihood": 1.0}},
    }


class BaselineReporting(unittest.TestCase):
    def test_complete_and_fallback_horizons_are_checked(self):
        full = fixture()
        self.assertIsNone(runner.acceptance_error(plot.validate_metrics(full), 30, 0, False))
        fallback = fixture(1095, 3650, "fallback_1095")
        self.assertIsNone(runner.acceptance_error(plot.validate_metrics(fallback), 3650, 0, False))
        for completed in (1094, 1096):
            with self.subTest(completed=completed), self.assertRaisesRegex(ValueError, "exactly 1,095"):
                plot.validate_metrics(fixture(completed, 3650, "fallback_1095"))
        with self.assertRaisesRegex(ValueError, "incomplete simulation horizon"):
            plot.validate_metrics(fixture(30, 3650))

    def test_a_success_exit_does_not_hide_an_incomplete_checkpoint(self):
        data = fixture(30, 3650, "running")
        self.assertIn("Incomplete", runner.acceptance_error(data, 3650, 0, False))
        self.assertIn("code 7", runner.acceptance_error(data, 3650, 7, False))
        self.assertIn("watchdog", runner.acceptance_error(data, 3650, 0, True))

    def test_nonfinite_tokens_and_overflowed_json_numbers_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "metrics.json"
            raw = json.dumps(fixture())
            for token in ("NaN", "Infinity", "-Infinity", "1e999"):
                with self.subTest(token=token):
                    path.write_text(raw.replace('"elapsed_seconds": 10.0',
                                                f'"elapsed_seconds": {token}'), encoding="utf-8")
                    with self.assertRaisesRegex(ValueError, "Non-finite"):
                        plot.load_metrics(path)

    def test_missing_country_is_not_fabricated_and_null_remains_a_gap(self):
        data = fixture()
        for sample in data["samples"]:
            sample["global"]["nutrition_mean"] = None
            sample["global"]["nutrition_population_covered"] = 0.0
        plot.validate_metrics(data)
        self.assertTrue(all(value != value for value in plot.series(data["samples"], "nutrition_mean")))
        del data["samples"][-1]["countries"]["qing_empire"]
        with self.assertRaisesRegex(ValueError, "qing_empire"):
            plot.validate_metrics(data)

    def test_missing_core_price_indices_cannot_pass_as_empty_curves(self):
        for unit in ["global", *(country[0] for country in plot.COUNTRIES)]:
            for group in ("staple", "coal", "iron_steel", "textiles"):
                with self.subTest(unit=unit, group=group):
                    data = fixture()
                    scope = (data["samples"][-1]["global"] if unit == "global" else
                             data["samples"][-1]["countries"][unit])
                    scope["price_indices"][group] = None
                    with self.assertRaisesRegex(ValueError, "missing a core price observation"):
                        plot.validate_metrics(data)

    def test_missing_daily_ledger_day_is_rejected(self):
        data = fixture()
        data["daily_ledger"].pop(18)
        with self.assertRaisesRegex(ValueError, "every completed native day"):
            plot.validate_metrics(data)

    def test_missing_country_ledger_and_uncovered_zero_are_rejected(self):
        data = fixture()
        del data["daily_ledger"][0]["scopes"]["qing_empire"]
        with self.assertRaisesRegex(ValueError, "ledger country coverage"):
            plot.validate_metrics(data)
        data = fixture()
        scope = data["daily_ledger"][0]["scopes"]["qing_empire"]
        scope["accounts_checked"] = 0
        with self.assertRaisesRegex(ValueError, "null differences"):
            plot.validate_metrics(data)
        for field in ("daily_account_difference", "maximum_account_difference", "absolute_account_difference"):
            scope[field] = None
        plot.validate_metrics(data)

    def test_unwired_administrative_coverage_cannot_be_reported_as_zero_unrest(self):
        data = fixture()
        scope = data["samples"][0]["countries"]["qing_empire"]
        scope["admin_regions_with_markets"] = 0
        scope["admin_regions_without_markets"] = scope["admin_regions"]
        with self.assertRaisesRegex(ValueError, "Unrest without native market coverage"):
            plot.validate_metrics(data)
        scope["unrest_mean_bp"] = scope["unrest_peak_bp"] = None
        plot.validate_metrics(data)

    def test_report_uses_daily_first_breach_not_monthly_sample_day(self):
        data = fixture()
        data["first_breaches"] = [
            {"severity": "high", "day": 19, "country": "qing_empire",
             "metric": "nutrition_mean", "value": .5, "threshold": .6,
             "detail": "Native daily observation; synthetic unit-test fixture only."},
            {"severity": "medium", "day": 12, "country": "qing_empire",
             "metric": "nutrition_mean", "value": .7, "threshold": .8,
             "detail": "A less severe crossing of the same country and metric."},
        ]
        self.assertEqual(plot.top_breaches(data)[0]["day"], 19)
        self.assertEqual(len(plot.top_breaches(data)), 1)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "report.md"
            plot.write_report(data, path)
            report = path.read_text(encoding="utf-8")
            self.assertIn("| 高 | 19 | 清 |", report)
            self.assertIn("不是 GDP", report)
            self.assertIn("0–10,000", report)
            self.assertIn("未观测", plot.number(None))

    def test_failed_current_run_cannot_reuse_old_success_outputs(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            for name in (runner.METRICS_NAME, runner.FIGURE_NAME, runner.REPORT_NAME,
                         "wave7_b1_baseline_metrics_1095.json"):
                (output / name).write_text("stale prior success", encoding="utf-8")
            preparation = output / "wave7_b1_preparation.json"
            preparation.write_text('{"actual_catalogue": true}', encoding="utf-8")
            with patch.object(runner, "current_commit", return_value="test-source"), \
                    patch.object(runner.subprocess, "Popen", side_effect=OSError("fixture launch failure")):
                self.assertEqual(runner.run(output / "missing", 30, 1, output), 1)
            for name in (runner.METRICS_NAME, runner.FIGURE_NAME, runner.REPORT_NAME):
                self.assertFalse((output / name).exists())
            self.assertTrue(preparation.exists())
            status = json.loads((output / runner.STATUS_NAME).read_text(encoding="utf-8"))
            self.assertEqual(status["status"], "failed")
            self.assertEqual(status["source_commit"], "test-source")


if __name__ == "__main__":
    unittest.main()

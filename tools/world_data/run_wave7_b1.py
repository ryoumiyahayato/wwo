#!/usr/bin/env python3
"""Run the native, unmodified opening world and retain a truthful Wave 7-B1 report.

This wrapper never builds Rust or changes a world. Release compilation belongs
to Main validation. The native sampler owns simulation time, checkpoint timing,
the 1,095-day fallback, and all reported economic observations.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import threading
import time

from plot_wave7_b1 import load_metrics, render, write_report

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_OUTPUT = ROOT / "local-artifacts/world-data-audit/wave7"
METRICS_NAME = "wave7_b1_baseline_metrics.json"
FIGURE_NAME = "wave7_b1_baseline_health_check.png"
REPORT_NAME = "wave7_b1_baseline_report.md"
STATUS_NAME = "wave7_b1_run_status.json"
LOG_NAME = "wave7_b1_native.log"


def write_json(path: Path, value: dict) -> None:
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(value, ensure_ascii=False, indent=2,
                                    allow_nan=False) + "\n", encoding="utf-8")
    temporary.replace(path)


def current_commit() -> str | None:
    result = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT,
                            capture_output=True, text=True, check=False)
    return result.stdout.strip() if result.returncode == 0 else None


def run_url(environment: dict[str, str]) -> str | None:
    server = environment.get("GITHUB_SERVER_URL", "https://github.com")
    repository, run_id = environment.get("GITHUB_REPOSITORY"), environment.get("GITHUB_RUN_ID")
    if repository and run_id:
        return f"{server}/{repository}/actions/runs/{run_id}"
    return None


def acceptance_error(data: dict, requested_days: int, exit_code: int,
                     timed_out: bool) -> str | None:
    """A successful subprocess must still have completed its declared horizon."""
    metadata = data["metadata"]
    completed = metadata["completed_days"]
    status = metadata["status"]
    if timed_out:
        return "The native sampler exceeded its wall-clock watchdog."
    if exit_code:
        return f"The native sampler exited with code {exit_code}."
    if metadata["requested_days"] != requested_days:
        return "The native result does not match the requested simulation horizon."
    if status == "completed" and completed == requested_days:
        return None
    if status == "fallback_1095" and requested_days > 1095 and completed == 1095:
        return None
    return f"Incomplete native baseline: status={status!r}, completed_days={completed}."


def copy_output(stream, log) -> None:
    """Keep CI's live native-day progress and the downloadable log identical."""
    for line in stream:
        log.write(line)
        log.flush()
        print(line, end="", flush=True)


def run(binary: Path, days: int, budget: float, output: Path,
        data_dir: Path | None = None) -> int:
    output.mkdir(parents=True, exist_ok=True)
    metrics_path, figure_path, report_path = (output / name for name in
                                              (METRICS_NAME, FIGURE_NAME, REPORT_NAME))
    # These are the known generated outputs of this command. In particular, a
    # failed current run must never upload an earlier checked-in success figure.
    for path in (metrics_path, figure_path, report_path,
                 output / "wave7_b1_baseline_metrics_1095.json"):
        path.unlink(missing_ok=True)

    environment = os.environ.copy()
    source_commit = current_commit()
    if source_commit:
        environment["WWO_BASELINE_SOURCE_COMMIT"] = source_commit
    command = [str(binary.resolve()), "sample-baseline", "--days", str(days),
               "--sample-every", "30", "--output", str(metrics_path.resolve()),
               "--max-seconds", str(budget)]
    if data_dir is not None:
        command += ["--data-dir", str(data_dir.resolve())]
    # The 20-minute budget decides whether ten years are feasible. It must not
    # kill the requested three-year fallback before day 1,095 is reached.
    watchdog = max(2 * budget, budget + 60)
    execution = {
        "source_commit": source_commit,
        "github_run_url": run_url(environment),
        "github_run_attempt": environment.get("GITHUB_RUN_ATTEMPT"),
        "requested_days": days,
        "ten_year_time_budget_seconds": budget,
        "watchdog_seconds": watchdog,
        "status": "running",
        "exit_code": None,
        "timed_out": False,
    }
    write_json(output / STATUS_NAME, execution)
    started = time.perf_counter()
    try:
        with (output / LOG_NAME).open("w", encoding="utf-8") as log:
            process = subprocess.Popen(command, cwd=ROOT, env=environment,
                                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                       text=True, encoding="utf-8", errors="replace", bufsize=1)
            reader = threading.Thread(target=copy_output, args=(process.stdout, log), daemon=True)
            reader.start()
            try:
                exit_code = process.wait(timeout=watchdog)
            except subprocess.TimeoutExpired:
                execution["timed_out"] = True
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=10)
                exit_code = process.returncode or 1
            finally:
                reader.join(timeout=10)
    except (OSError, subprocess.SubprocessError) as error:
        exit_code = 1
        execution["launch_error"] = str(error)

    execution["exit_code"] = exit_code
    execution["runner_wall_seconds"] = time.perf_counter() - started
    error_message = None
    data = None
    try:
        data = load_metrics(metrics_path)
        error_message = acceptance_error(data, days, exit_code, execution["timed_out"])
        execution["status"] = "failed" if error_message else "completed"
        if error_message:
            execution["error"] = error_message
        data["execution"] = dict(execution)
        data["runtime_inputs"] = {}
        for key, name in (("administration", "wave7_b1_preparation.json"),
                          ("city_parcels", "wave7_b1_city_resources.json")):
            source = output / name
            if source.is_file():
                data["runtime_inputs"][key] = json.loads(source.read_text(encoding="utf-8"))
        write_json(metrics_path, data)
        # Partial native checkpoints remain useful evidence. Their incomplete
        # status is printed prominently and never converted into a successful run.
        render(data, figure_path)
        write_report(data, report_path)
    except Exception as error:
        error_message = f"Could not validate/render the current native baseline: {error}"
        execution["status"] = "failed"
        execution["error"] = error_message
        if data is not None:
            data["execution"] = dict(execution)
            write_json(metrics_path, data)
    write_json(output / STATUS_NAME, execution)
    if error_message:
        print(error_message, file=sys.stderr)
        print(f"Current-run status and native log: {output}", file=sys.stderr)
        return 1
    metadata = data["metadata"]
    print(f"Wave 7-B1: {metadata['status']}; {metadata['completed_days']} days; "
          f"{metadata['elapsed_seconds']:.3f} s; {metadata['days_per_second']:.3f} days/s")
    print(f"Metrics: {metrics_path}\nFigure: {figure_path}\nReport: {report_path}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--days", type=int, default=3650)
    parser.add_argument("--time-budget-seconds", type=float, default=1200)
    parser.add_argument("--data-dir", type=Path)
    parser.add_argument("--output-dir", type=Path, default=DEFAULT_OUTPUT)
    args = parser.parse_args(argv)
    if args.days < 1:
        parser.error("--days must be positive")
    if not 0 < args.time_budget_seconds < float("inf"):
        parser.error("--time-budget-seconds must be positive and finite")
    return run(args.binary, args.days, args.time_budget_seconds,
               args.output_dir, args.data_dir)


if __name__ == "__main__":
    raise SystemExit(main())

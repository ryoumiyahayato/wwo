"""Launch the native WARP audit and preserve its diagnostics."""
from argparse import ArgumentParser
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    exe, data, output = args.exe.resolve(), args.data.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)

    with TemporaryDirectory(prefix="wwo-wave10-") as temp:
        local = Path(temp) / "localappdata"
        local.mkdir()
        env = {**os.environ, "LOCALAPPDATA": str(local), "WWO_RUST_PROFILE": "Wave10VisualAudit"}
        try:
            with (output / "render.log").open("wb") as log:
                result = subprocess.run(
                    [str(exe), "--play", "--background", "--visual-audit", str(output), "--data", str(data)],
                    cwd=exe.parent, env=env, stdout=log, stderr=subprocess.STDOUT,
                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0), timeout=2400,
                )
        finally:
            reports = local / "WWO-Rust-Candidate" / "reports"
            if reports.is_dir():
                shutil.copytree(reports, output / "diagnostics", dirs_exist_ok=True)

    summary = output / "audit-summary.txt"
    if summary.is_file():
        print(summary.read_text(encoding="utf-8"), end="", flush=True)
    if result.returncode or not summary.is_file():
        raise SystemExit(f"Native WARP audit failed (exit={result.returncode}); see the uploaded diagnostics")


if __name__ == "__main__":
    main()

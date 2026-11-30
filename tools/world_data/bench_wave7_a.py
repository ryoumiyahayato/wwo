"""Time the same warmed native AI review on a PR and its main parent."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[2]
MANIFEST = Path("rust/strategic-host/Cargo.toml")
TESTS = Path("rust/strategic-host/src/formal_ai/tests.rs")
TEST = "wave7_review_timing"
MARKER = '#[test]\n#[ignore = "manual matched four-week review timing"]'
METRIC = re.compile(r"total_us=(\d+) median_us=(\d+) p95_us=(\d+)")


def build(root, env):
    args = ["cargo", "test", "--locked", "--manifest-path", str(root / MANIFEST),
            "--lib", "--no-run", "--message-format=json"]
    if os.name != "nt":
        args += ["--features", "winit/x11"]
    output = subprocess.check_output(args, env=env, text=True)
    for line in output.splitlines():
        item = json.loads(line)
        if item.get("executable") and item["target"]["kind"] == ["lib"]:
            return item["executable"]
    raise RuntimeError("Cargo did not return the native library test executable")


def measure(executable, root, env):
    output = subprocess.check_output([executable, TEST, "--ignored", "--nocapture"],
                                     cwd=root / MANIFEST.parent, env=env, text=True)
    match = METRIC.search(output)
    if not match:
        raise RuntimeError(output)
    return dict(zip(("total_us", "median_us", "p95_us"), map(int, match.groups())))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="HEAD^1")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    base_sha = subprocess.check_output(["git", "rev-parse", args.base], cwd=ROOT, text=True).strip()
    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / MANIFEST.parent / "target"))
    # Share dependencies. Cargo may replace an executable during the second build,
    # so copy the first executable before compiling the other revision.
    with tempfile.TemporaryDirectory() as tmp:
        checkout = Path(tmp) / "base"
        subprocess.run(["git", "worktree", "add", "--detach", str(checkout), base_sha], cwd=ROOT, check=True)
        try:
            source = (ROOT / TESTS).read_text(encoding="utf-8")
            start = source.index(MARKER)
            method = source[start:source.index("\n}", start) + 2]
            baseline = (checkout / TESTS).read_text(encoding="utf-8")
            if MARKER in baseline:
                start = baseline.index(MARKER)
                baseline = baseline[:start] + method + baseline[baseline.index("\n}", start) + 2:]
            else:
                baseline += "\n" + method + "\n"
            (checkout / TESTS).write_text(baseline, encoding="utf-8")
            head_exe = Path(build(ROOT, env))
            current = Path(tmp) / head_exe.name
            shutil.copy2(head_exe, current)
            old = build(checkout, env)
            results = {"base_sha": base_sha, "base": [], "candidate": []}
            for sequence in (("base", "candidate"), ("candidate", "base"), ("base", "candidate")):
                for label in sequence:
                    exe, root = (old, checkout) if label == "base" else (current, ROOT)
                    results[label].append(measure(exe, root, env))
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(json.dumps(results, indent=2), encoding="utf-8")
            print(json.dumps(results))
        finally:
            subprocess.run(["git", "worktree", "remove", "--force", str(checkout)], cwd=ROOT, check=True)


if __name__ == "__main__":
    main()

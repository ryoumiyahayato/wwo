"""Disjoint Windows libtest scheduling. Cargo retains its normal execution environment."""
import argparse
import hashlib
import os
import subprocess
import sys

SHARDS = 6
# Keep the four existing acceptance exports on the runner that validates and uploads them.
EXPORT_TESTS = frozenset({
    "formal_bootstrap::dynamic_crises::tests::dynamic_crises_180_day_native_multiscenario",
    "formal_bootstrap::finance::credit_stress::private_credit_180_day_native_multicity_cross_continent_stress",
    "formal_bootstrap::navy::tests::wave5_b_120_day_blockade_and_amphibious_campaign",
    "formal_bootstrap::telegraph::tests::world_telegraph_120_native_days",
})
# Includes cargo, manifest path, switches, quotes and the program basename. Leave
# >10K UTF-16 code units for absolute executable paths and Cargo's libtest command.
CMD_LIMIT = 20_000


def listed(command, args=()):
    raw = subprocess.check_output([*command, "--list", "--format", "terse", *args],
                                  encoding="utf-8", errors="strict")
    names = set()
    for row in raw.splitlines():
        if row.endswith(": benchmark"):
            raise ValueError("benchmark entries require an explicit coverage decision")
        if not row.endswith(": test"):
            if row.strip():
                raise ValueError("unrecognized libtest list output: " + row)
            continue
        name = row[:-6]
        if not name or name in names or name.startswith("-"):
            raise ValueError("invalid or duplicate libtest name: " + name)
        names.add(name)
    return names


def partition(names):
    if not EXPORT_TESTS <= names:
        raise ValueError(f"existing acceptance producers are missing: {sorted(EXPORT_TESTS - names)}")
    shards = [set() for _ in range(SHARDS)]
    for n in names:
        key = hashlib.sha256(n.encode()).digest()[:8]
        i = 0 if n in EXPORT_TESTS else int.from_bytes(key, "big") % SHARDS
        shards[i].add(n)
    if any(not s for s in shards) or set.union(*shards) != names or sum(map(len, shards)) != len(names):
        raise ValueError("incomplete or overlapping library test coverage")
    return shards


def command_units(cmd):
    return len(subprocess.list2cmdline(cmd).encode("utf-16-le")) // 2 + 1


def batches(command, names):
    prefix = [*command, "--list", "--format", "terse", "--exact"]
    group = []
    for n in sorted(names):
        if command_units([*prefix, *group, n]) > CMD_LIMIT and group:
            yield group
            group = []
        if command_units([*prefix, n]) > CMD_LIMIT:
            raise ValueError(f"single case exceeds Windows command length: {n}")
        group.append(n)
    if group:
        yield group


def run(indices, command, plan):
    names = listed(command)
    shards = partition(names)
    print(f"All {len(names)} native libtest names, including original ignored entries; "
          f"disjoint shard sizes: {[len(s) for s in shards]}", flush=True)
    error = 0
    for index in indices:
        covered = set()
        for batch in batches(command, shards[index]):
            chosen = listed(command, ["--exact", *batch])
            if chosen != set(batch) or covered & chosen:
                raise ValueError("real libtest --exact selection mismatched the shard manifest")
            covered |= chosen
            if not plan:
                # No --ignored, --include-ignored, test-threads override, test skips
                # or filtering by previously reported outcome. Preserve failures.
                result = subprocess.run([*command, "--exact", *batch])
                if result.returncode != 0:
                    error = 1
        if covered != shards[index]:
            raise ValueError("not all planned cases were selected")
        print(f"Shard {index}: verified {len(covered)} selected names", flush=True)
        if not plan and error == 0 and os.environ.get("GITHUB_OUTPUT"):
            # Matrix outputs are combined by key; never overwrite a sibling's receipt.
            fingerprint = hashlib.sha256("\n".join(sorted(names)).encode()).hexdigest()
            with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as receipt:
                print(f"cover{index}={index}:{len(names)}:{len(covered)}:{fingerprint}", file=receipt)
    return error


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--shard", type=int, choices=range(SHARDS), help="one shard to execute")
    ap.add_argument("--plan-all", action="store_true", help="verify every real --exact selection without running tests")
    ap.add_argument("--test-exe", help="verify an already built libtest binary (plan only)")
    opts = ap.parse_args()
    if (opts.shard is None) != opts.plan_all or (opts.test_exe and not opts.plan_all):
        ap.error("choose --shard N or --plan-all; a prebuilt exe is permitted only with --plan-all")
    command = [os.path.abspath(opts.test_exe)] if opts.test_exe else [
        "cargo", "+stable", "test", "--locked", "--manifest-path",
        "rust/strategic-host/Cargo.toml", "--lib", "--",
    ]
    return run(range(SHARDS) if opts.plan_all else [opts.shard], command, opts.plan_all)


if __name__ == "__main__":
    sys.exit(main())

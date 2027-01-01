#!/bin/sh
# Execute only small independent Rust programs, not Cargo, world simulation or formal crate tests.
set -eu
cd "$(dirname "$0")"
repo=${1:?provide Git repository containing the three fixed revisions}
out=${2:-./market-source-component-results}
compiler=${RUSTC:-rustc}
mkdir -p "$out"
for mode in before shelf after; do
 case $mode in
 before) rev=ffbab151ee1a8bba598d98e2179426fe0956c435;;
 shelf)  rev=677261d2f618e3558e28bc3311c95edb9f3d3476;;
 after)  rev=c77d4f34dbe060bed17472eb8452d919b30c7279;;
 esac
 python3 source_component.py "$repo" "$rev" "$out/component_$mode.rs" > "$out/source_$mode.txt"
 "$compiler" --edition=2021 -C opt-level=0 -C debuginfo=0 "$out/component_$mode.rs" -o "$out/component_$mode" 2> "$out/compiler_$mode.log"
 rc=0
 "$out/component_$mode" > "$out/component_$mode.log" || rc=$?
 case $mode in
 before) test "$rc" = 1; test "$(grep -c '^FAIL[[:space:]]' "$out/component_$mode.log")" = 9; grep -q 'partial: commission' "$out/component_$mode.log"; grep -q 'direct: funded' "$out/component_$mode.log";;
 shelf) test "$rc" = 1; test "$(grep -c '^FAIL[[:space:]]' "$out/component_$mode.log")" = 5; ! grep -q '^FAIL.*commission' "$out/component_$mode.log"; ! grep -q '^FAIL.*domestic' "$out/component_$mode.log"; grep -q 'direct: funded' "$out/component_$mode.log";;
 after) test "$rc" = 0; grep -q '^FAILURES \[\]' "$out/component_$mode.log";;
 esac
 printf '%s: rc=%s\n' "$mode" "$rc"
 grep -c '^PASS[[:space:]]' "$out/component_$mode.log"
 grep '^FAILURES' "$out/component_$mode.log"
done

#!/bin/sh
set -eu
cd "$(dirname "$0")"
repo=${1:?provide local git repository containing both commits}
work=$(mktemp -d)
python3 quote_component.py "$repo" ffbab151ee1a8bba598d98e2179426fe0956c435 "$work/credit_before.rs"
python3 quote_component.py "$repo" dfbe019448b69a1784fb564f8b144e914db71fe9 "$work/credit_after.rs"
rustc --edition=2021 -C opt-level=0 -C debuginfo=0 "$work/credit_before.rs" -o "$work/before"
rustc --edition=2021 -C opt-level=0 -C debuginfo=0 "$work/credit_after.rs" -o "$work/after"
rc=0
"$work/before" > "$work/before.log" 2>&1 || rc=$?
cat "$work/before.log"
test "$rc" = 101
grep -q 'one fully affordable batch' "$work/before.log"
grep -q 'capped candidate: None' "$work/before.log"
"$work/after" > "$work/after.log" 2>&1
cat "$work/after.log"
grep -q 'capped candidate: Some((WorkingCapital, "coal", 1000, 1000))' "$work/after.log"
echo 'PASS: uncapped, one centime short, seven shifts already paid, capped full-lot; source-extracted component only'

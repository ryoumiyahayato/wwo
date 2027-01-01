# V164 late paid household income isolation fixture
This small fixture is not the complete game or its integration acceptance.
It uses the complete real ledger, official household price/stock calculation and embedded
goods/household data, extracted without edits from the pinned baseline; it compares disabling
versus enabling the candidate late-payroll hook. Only the local market container and
day-transition call are minimal adapters. The late-payroll module and revised ledger routines
are taken from the candidate. Run in a fresh output directory:

```
python3 prepare.py --base /path/to/ffbab151e-checkout --candidate /path/to/candidate-checkout --output /path/to/new-fixture
cd /path/to/new-fixture
cargo run -j1
```

Two equal total money supplies of 525 centimes and equal available wallet 220.
Original/candidate: earned 0/160; same 1000 milli bread; soap 170/680 milli;
official ledger retail payment 117/168; remaining cash 103/52. A 50-centime
teacher payment is carried once and only once. Earlier wages and non-wage receipts
are excluded from the late-payroll cursor. Strict real ledger snapshot restoration
matches the original, duplicate retail settlement is refused, and subsequent
earnings carry is zero. Local market fields also undergo a serde roundtrip; this
does not claim native-world save restoration.

The same-scope isolated component was executed with Rust 1.100.1. No current
V164 natural-game daily data were produced by this test; no claim is made regarding
1900 industrial stoppages or full-game compilation. Fixture follows the pinned
wage candidate 1286ce0f4e93fdd5890bf56aa949bd18c4483b70. If unrelated code changes
break extraction, use the original candidate source checked out separately.

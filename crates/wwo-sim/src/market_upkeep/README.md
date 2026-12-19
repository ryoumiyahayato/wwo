# Monthly market upkeep

This isolated module accounts for wear on factories, rail segments, ports and fleets. It is not connected to the host. Run its tests with `cargo test --manifest-path crates/wwo-sim/src/market_upkeep/Cargo.toml`, outside the workspace suite.

An asset's `fixed_asset_units` is its fixed installed replacement basis in the scenario's integer units. Multiply the basis by the asset's fixed monthly wear rate and by each input coefficient. Fractions carry into the next month, including across saves. No wear is rounded up into fictitious full-unit demand. `quote` has no side effects and returns zero whole-unit lines as absent.

| Asset | Wear per month (basis points) | Basket coefficients |
|---|---:|---|
| Factory | 100 | cement 1, machinery 2, steel 2 |
| Rail segment | 50 | lumber 3, steel 2 |
| Port | 50 | cement 3, lumber 2, steel 1 |
| Fleet | 125 | coal 1, lumber 1, machinery 2, steel 2 |

Supply comes from the asset's own market. One observed listing per good identifies its seller, whole on-hand units and centimes price. Asset and commodity IDs settle in lexical order, so scarce funds and supply never get allocated twice; the intentionally simple roster does not implement auction or preference ordering. Cash moves from the owner's spendable balance to the seller. Self-trades do not count. Goods move from market supply to the consumed ledger. No account, goods or credit are synthesized. Replacing an observed market snapshot belongs to the surrounding host; this module cannot certify external entries.

The fulfillment ratio is the mean of each due line's fraction paid and received, not the share of nominal shopping spend. Complete maintenance restores full efficiency. Partial or absent maintenance moves efficiency halfway toward the realized ratio each month, rounded toward the ratio; zero whole-unit demand leaves efficiency unchanged. This is condition-dependent operation, not a permanent output bonus.

Settle consecutive months only. Replaying the current month's settlement is an exact no-op, including after restore; older months and gaps are rejected. Numeric overflow rolls back the whole month. Save and load via `State::to_bytes` and `State::from_bytes`; write the state alongside its enclosing simulation observation, not independently after applying its receipt elsewhere.

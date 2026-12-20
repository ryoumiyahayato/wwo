# Chinese player view projections

The host builds these snapshots from its read-only, authorized records. Used as a pure Rust view layer, this directory has no rendering or host-loop dependency and does not settle money or stock, advance trials, or introduce a fog-of-war bypass.

- F6: pass the canonical catalogue and market inputs to `market`; shortage ordering uses real unsatisfied units, while prices carry their original currency and lot age is explicitly optional. `flow` presents observed merchant movement and `organization` sorts payable supply commitments without converting currency.
- F7: `population` optionally filters by a localized region, then ranks by population count.
- Banks: `bank` takes gold and note face value in a common minor-unit denomination. Undefined coverage is distinct from zero coverage; basis points describe coverage, not a gameplay bonus.
- Technology: supply only facts authorized for this viewer. Pass `Private` for an opaque fact: there is no placeholder or output for it. `chronicle` orders confirmed entries newest first.
- Render only typed output fields and locally authored headings. Every dynamic string must be a `ChineseText`; do not forward input IDs or raw copies of database records to the UI.

Isolated verification from this directory: compile `rustc --edition=2021 --test -D warnings mod.rs -o /tmp/wwo-ui-viewmodels-tests`, then run `/tmp/wwo-ui-viewmodels-tests --test-threads=1`. To mount later, export this module from the crate root in a separate wiring change.

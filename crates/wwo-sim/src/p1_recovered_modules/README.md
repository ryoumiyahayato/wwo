# Recovered P1 reference modules

Not linked into the host. The isolated entry point is `rustc --edition=2021 --test -D warnings crates/wwo-sim/src/p1_recovered_modules/mod.rs -o /tmp/wwo-p1-tests`.

- Diet: the 95 unique, supplemental food-only roots from `87055651d8a1221623b648a4619f14fc1f1c9c2a`; opening population profiles and pool rules are outside scope. Profile shares in basis points partition a single staple energy budget, not a gameplay bonus. Companion weights are inherited basket components.
- Housing: rural and urban annual material coefficients from `67e65eb3effd7ca9365f234b317f2748cd808663`, represented as integer grams. Callers convert annual demand to their settlement interval and catalogue lot units before placing a purchase.
- Public service: four-week service load and budget formulas from `cbc3cdba577244f06c304a5b37b684f9d74fe1d6`. Callers provide already attributed service loads, eligible receipts and reserved funds. The checkout only models one buyer and per-listing sellers, and consumes the paid lots, rather than accumulating strategic inventory. Identical seller accounts across multiple listings must be reconciled by any future host adapter.

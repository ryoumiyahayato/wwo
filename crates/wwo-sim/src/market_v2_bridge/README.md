# Market V2 bridge

The caller supplies disjoint prefunded books, authoritative service vouchers,
and signed supply contracts. The three single-currency modules must be
assigned their actual denominations; the organization module retains its
native per-organization multicurrency books. Do not initialize two modules
from the same balance or inventory. The bridge takes an opening anchor and
checks every committed day against it, by currency and standardized good.

Each day settles scheduled asset maintenance first and long contracts ahead
of discretionary orders. Scenario policy affects new voyage bookings the
same day. Previously committed cargo settles under its original contract;
a closure does not retroactively cancel an escrowed sailing. Port and ship
charges already paid inside the voyage are not also sent as fee vouchers.
Distinct completed freight/storage service vouchers go to the asset owner's
organization book. Funds and cargo in any one book are not silently pooled
with another. Day-number replays and skipped days are not accepted.

Industrial work orders refer to owned, delivered lots in the appropriate
book. A successful input draw is booked once against that lot, unavailable
for subsequent work, and stays in the physical consumption reconciliation.
No output or free goods are created. A caller cannot resell from the closed
portion: a committed day must still reconcile against all previous draws.
The work-order receipt signifies that inputs were consumed, not that the
formal host's production loop ran.

The 90-day fixture observes 60 steel units consumed for maintenance across
three months, 90 coke units delivered in three calls and consumed by 90
one-unit jobs, and 20 rubber units landed for 20 input draws, first on day
11. The freight account receives 12 silver units across three events. All
90 per-currency and per-commodity reconciliations are exact. Saving at day
45 and continuing on two instances produces identical serialized state
after each day through day 90. This is an isolated scenario fixture, not a
production-world estimate.

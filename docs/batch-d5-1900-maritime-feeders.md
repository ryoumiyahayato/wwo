# 1900 commercial steamship feeders

These legs are in the formal bidirectional freight/passenger network, not a
new cartographic polyline or a newly commissioned ship. Only the existence
and opening-era service of the connections is historical; the route profiles
reuse the compact network's existing capacity-index convention and
whole-day time bins.

| Formal leg | Opening basis |
|---|---|
| Wellington–Sydney | New Zealand General Post Office, *Ocean Mail-services*, correspondence dated 1899 in the [1900 AJHR report](https://paperspast.natlib.govt.nz/parliamentary/AJHR1900-I.2.2.4.7/1); regular Wellington–Sydney service. The [12 October 1899 Otago Witness](https://paperspast.natlib.govt.nz/newspapers/OW18991012.2.112) records Sydney departure September 30 and Wellington arrival October 4. Five whole days is the existing trans-Tasman scenario allowance. |
| Wellington–Lyttelton and Lyttelton–Dunedin | Union Steam Ship Company [18 November 1899 sailing advertisement](https://paperspast.natlib.govt.nz/newspapers/SOCR18991118.2.54.2) lists the sequential Dunedin–Lyttelton–Wellington calls. The city's existing Dunedin maritime market represents the associated Port Chalmers gateway; no independent inland shortcut is added. |
| Sydney–Brisbane | The [16 December 1899 Lyttelton Times carrier advertisement](https://paperspast.natlib.govt.nz/newspapers/LT18991216.2.3.2) lists Brisbane immediately after Sydney. Existing Queensland and New South Wales polity IDs are retained. |
| Recife–Salvador, Salvador–Rio de Janeiro | Existing dated repository South Atlantic edges in `data/transport_v2/maritime_corridors_1900.json` and their archived Royal Mail route evidence in `docs/v2_9pillars_provenance_archive.md`. |
| Coronel–Talcahuano, Talcahuano–Valparaíso | Existing dated repository Pacific coastal edges and Pacific Steam Navigation Company evidence in the same two files. |
| Nagasaki–Kobe | Existing dated repository Far East edge and [10 July 1899 NYK sailing advertisement](https://paperspast.natlib.govt.nz/newspapers/CHP18990710.2.3.2), which lists consecutive Nagasaki and Kobe calls. |

Wellington uses the existing New Zealand gateway label and the port-transfer
identifier built by the formal network, so its existing berth groups are
available to reservations. This does not invent a through Wellington–Auckland
nonstop passage, a maintained Wellington–Vancouver service at opening, a
Panama Canal passage, or any Philippines/Hong Kong administrative assignment
not bound by the pinned formal data. Existing loaded access and port-profile
allowances are frozen before redistributing the expanded pool so older
bookings keep their actual booked profiles.

## Daily-close and native-save scope

- Daily settlement records each work shift and captures the corresponding job
  in a single walk. Current-day action and rest aggregation borrows roster IDs;
  known zero treatment is represented once, distinct from unknown treatment.
  Death succession consults the set of same-day deaths instead of rescanning
  death notices for each successor candidate. Settlement order is unchanged.
- Keep the latest 60 completed land reports plus the current engagement and
  60 naval encounter reports. Keep persistent parcel state per affected
  physical parcel, count checkpoints for retained occupancy references,
  and beachhead facts only for unresolved withdrawal or detention.
- Native control checkpoints use the current administrative rows for control
  and occupation, and store one cumulative control counter per affected
  registered district. Civic government identities, ordered event IDs,
  succession, untouched districts, current authorities and future orders
  remain checked. They do not require retired combat rosters.
- Legacy readers first validate the complete recorded territorial and
  battle history under the old replay rules. A previously valid paid
  directional reservation can retain its bounded allowance only on its
  still-occupied legs; releasing those legs deletes the allowance. New
  native restores validate booked capacity, route profiles, windows and
  cargo accounts without replaying battles. The allowance never applies
  to a new freight quote.
- The number of historical notices and the size of district control state have
  structural bounds; no 1905 playthrough or measured latency is claimed.

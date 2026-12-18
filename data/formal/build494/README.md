# Build 494 static inputs

Source: [pinned Build 494 specification](https://github.com/ryoumiyahayato/wwo/blob/e67db95/docs/specs/build494_nodes_credit_factories_spec.md), baseline 10cde3182b7164f7645c8a3c731e530494b69b85.

- market.json, hubs.json: planning assignments; not stock moves or newly active routes. No physical anchor is inferred for missing data.
- station.json: 41 historical candidates awaiting operability evidence, plus the existing Córdoba alias. Build 494 retains the 41 legacy connectors. No candidate connector is enabled; replacement is deferred to Build 495 after local freight service is verified.
- coordinates.json: nine documented anchor/terminal checks. Istanbul's cartographic city point is corrected; its legacy simulation and freight anchor remain unchanged until the Build 495 connector replacement.
- credit.json: issuer regimes and expected opening fixtures; reserve columns are test evidence, never seeds for account balances.
- firms.json, wages.json: diagnosis and source-gated review lists only. Gap is own-cash pressure inferred in the audit, not authorized spending or a signed voucher.

The longest old offset was 197.2 km. The published maximum candidate offset rounds to 2.10 km; the available Fontainebleau/Avon coordinate pair yields approximately 2.100423 km, not a proof of the strict physical cut-off. Pending lines and funding cannot be promoted from diagnosis to available inventory or cash.

## Current to-be-verified runtime boundaries

- D/H first-lot inquiries use live available wholesale shelf stock (after senior orders), the ordinary dated/allowed physical route, whole-lot capacity, landed price and the legal operator's free balance. This is a shadow report. `QUOTED_NOT_RESERVED` does not imply stock is reserved, payment is accepted or the factory is ready. Existing factory consignment and payroll systems are not credited from this report.
- T group evidence: a rejoin of the recorded implementation baseline evidence (489 archive) found 23/51 T plants with 204 paid, same-destination and same-ingredient dispatches on/before first completion. 28 had no such match. The dispatch export lacks a firm beneficiary, arrival and quantity join; these are market provenance candidates, not 23 proven firm deliveries or opening stocks.
- 348 wages rows are still pressure observations, not legally committed vouchers. The 72 cash-zero rows include 63 D1 producers with other coverage; avoid allocating twice. No idle historical site or candidate supplier is replaced by invented data.

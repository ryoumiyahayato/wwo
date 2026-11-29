# WWO Wave 3-A: resources and household demand

Based on main after PR #362. The implementation changes resource ceilings and household demand only; no combat or diplomacy core changes.

## Resource interpretation

- The original 8,722 land/coastline rows and 75 mineral source rows are preserved. `strategic_calibration` adds 20 new district/commodity bindings and explicitly calibrates 23 records (three overlap old bindings).
- 13 renewable profiles cover 810 district/commodity bindings: Amazon, Congo and West African wild rubber; small early Malayan, East Indian and Ceylon rubber estates; US South, India, Egypt, China and Brazil cotton; US and Black Earth grain belts. No automatic rubber estate from latitude alone.
- Capacity ceilings are scenario limits in existing catalogue units, not historical output observations. Coordinates and exploitation status have per-record historical sources. Multipliers and development fractions are declared scenario assumptions, not measured 1900 production shares.
- `eligible_limits_milli` retains geology and crop suitability. The separate 1900 available limit can be zero or a small fraction. Every calibration grants zero opening inventory/output; extraction still needs labor, control and demand. Gulf oil, Ipanema's suspended works, Kennecott and Chuquicamata geological records do not become automatic working mines.
- Existing official admin IDs, commodity IDs and market crosswalks are used. The legacy geographic Oman name maps to its already registered sovereign population market. Colonial geography without an existing statistical market remains dormant; no metropolitan market or population is invented.
- Six-continent counts in `wave3_a_validation.json` are geographic coverage, not active production. Its country table covers all 53 independent states. The inherited 1,034 empty geographic polity rows remain unassigned; this task does not fabricate missing market identities.
- The 72-enterprise audit verifies registered inputs and reachability through formal resource/recipe chains. It does not claim that every factory has an available local stock, transport link or profitable operation.

| Resource | Eligible districts | Positive 1900 extraction ceiling |
|---|---:|---:|
| Coal | 14 | 14 |
| Iron ore | 9 | 8 |
| Copper ore | 9 | 7 |
| Petroleum | 12 | 9 |
| Natural rubber | 370 | 366 |
| Raw cotton | 4,430 | 4,430 |
| Wheat | 4,689 | 4,689 |
| Timber | 3,919 | 3,919 |
| Coastal fishery | 2,334 | 2,334 |

Positive available ceilings still require a registered market, control and funded labor; they are not output grants. Rubber capacity may round to zero at the smallest early estate slots.

## Household parameters

Amounts use centimes; quantities use catalogue milli-units; ratios use basis points (10,000 = 1). Integer products use u128 intermediates. Existing native market doubles remain at the compatibility boundary, preserving sub-centime and sub-milli residues. No save format version is changed. Per-person/per-good retail fractions are stored as optional basis-point remainders with their last accrual day; changing daily demand rates no longer discard previous fractions or accrue twice on the same day. Old saves retain existing integer shortfalls and initialize the previously unrecorded fraction to zero. The optional last survival quote is non-authoritative and rebuilt on the next daily settlement when an old save omits it.

Let B be the quoted daily survival basket, I actual income already credited to cash, and S = max(cash - I, 0). Daily spending capacity is min(cash, I + floor(S/30)). Disposable means M = max(capacity - B, 0) / B. Necessities are bought first, then everyday improvements, then affluent goods; an unmet necessity blocks discretionary purchases. Integer payments cannot exceed the account or tier budget.

| Existing class | Preference (bp) | Savings reserve (days of B) | Affluent disposable threshold (bp of B) |
|---|---:|---:|---:|
| Manual / workers | 8100 | 7 | 10000 |
| Smallholders / farmers | 9000 | 10 | 10000 |
| Salaried / clerks | 12000 | 14 | 7500 |
| Proprietors / landlords | 15200 | 21 | 5000 |
| Unclassified | 10000 | 10 | 10000 |

Survival quantities do not rise with wealth. Ordinary scale = preference × 4M/(1+M). Affluent scale is zero below both the savings and disposable thresholds, then preference × (M-threshold), capped at 16. Relative-price responsiveness uses 0 / 6500 / 12000 bp for survival / ordinary / affluent layers. These are transparent game scenarios, not estimated historical elasticities.

Regional rice, wheat, maize, bread, dairy, seafood, fuel and religious adjustments remain in the original basket. Named households still consume owned food first, then co-present household surplus, then affordable market staples. Furniture, care and cultural visits are non-market desired needs; they are not unregistered traded commodities or paid service transactions. Eggs and everyday alcohol have no separate registered commodity in this catalogue, so no new key is invented.

Vegetable oil remains eligible for survival-calorie substitution. Statistical aggregates resolve their own country market before applying class wealth; only the explicit world report uses global means. Dormant mineral ceilings are excluded from actual supplier eligibility.

## Figures and reproduction

- `wave3_a_global_strategic_resources_map.png`: 5400 × 3000, 300 dpi. Land-area exposure heatmap plus mineral/crop/fishery eligibility points. Hollow mineral symbols have zero automatic 1900 extraction. The physical coast backdrop does not redefine political boundaries. Fishery symbols indicate sizeable coast capacity, not newly created port facilities.
- `wave3_a_class_demand_curves.png`: 4500 × 3000, 300 dpi. Actual integer purchase-engine outputs for 724 standardized basket scenarios (four classes × 181 wealth levels), with ample stock and reference prices. Savings vary from 0 to 180 survival-basket days; income is 1 + wealth-days/60 baskets/day. Food expenditure includes staples and improvement foods. These scenarios test within-class Engel decline; they are not a fitted historical census or a guarantee under shortages/price shocks.

From the repository root (Linux adds `--features winit/x11`; Windows does not need it):

```sh
mkdir -p local-artifacts/world-data-audit/wave3
WWO_RESOURCE_AUDIT_PATH="$PWD/local-artifacts/world-data-audit/wave3/wave3_a_resource_capacities.json" \
WWO_DEMAND_AUDIT_PATH="$PWD/local-artifacts/world-data-audit/wave3/wave3_a_class_demand_samples.json" \
cargo test --manifest-path rust/strategic-host/Cargo.toml --lib --locked --features winit/x11 -- \
  resource_geography formal_population formal_household formal_macro formal_livelihood \
  district_resources household city_lookup autonomous_cycle_shutdown_famine_and_reopening \
  counter_manager_freight_debits_the_business_and_resumes_the_same_lot --test-threads=1
python tools/world_data/audit_wave3_a.py --plots
python tools/audit_1900_commodity_economy.py
python tools/audit_1900_economy_integration.py
python tools/audit_1900_world_economy_compact.py
cargo test --manifest-path rust/strategic-host/Cargo.toml --lib --locked --features winit/x11 -- \
  formal_bootstrap::freight::tests --test-threads=1
```

The resource capacity JSON and curve samples are generated by Rust domain tests, not a second Python implementation of the model. The Python script validates references and plots those outputs. Matplotlib and NumPy are only required for `--plots`. Large reproducible capacity/sample exports stay untracked; figures, this explanation and the compact validation result are committed.

This task explicitly requests the coverage statistics, data validation and matplotlib figures. The script supplies those deliverables; it does not introduce another CI gate or change the existing workflow.

## Local validation

33 related Rust library tests passed, zero failures and zero ignored. Includes resource geography, formal population, households, macroeconomy, livelihood, actual class-income bids, regional staples, physical extraction constraints, native-save compatibility and variable-rate fractional retail demand. The existing counter test now waits for the first accumulated whole lot and retains its positive shortfall, no-credit and resume assertions. The famine regression checks all nine existing substitute staples against registered base prices, retaining shutdown, shortage, death, migration and reopening assertions. The business freight regression makes the real customer payment after arrival so intermediate daily production cannot spend the receipt first; company/player cash, inventory and save/resume assertions remain.

The Wave 3-A validator plus the existing commodity, integrated-economy and compact-world-economy audits passed. These are domain/data checks; no full-game visual or performance claim is made. GitHub uses the existing Main validation workflow for broader regressions and the Windows build.

The six existing freight regressions also exercise arrival prices, transport interruptions, ownership, stock, cash and saves. The Australian wool test now explicitly funds its buyer from existing cash, as the existing Japanese tea test already does, and checks both unfunded rejection and conservation of buyer cash/reserves. Wealth-sensitive textile demand no longer implies an automatic reserve-funded purchase after a long voyage. No freight runtime rule is changed.

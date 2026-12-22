//! Installed-world regression. No probes in the matching, settlement or production paths.
use super::*;
use std::collections::BTreeSet;
#[path = "formal_p73_cash_audit.rs"]
mod cash_audit;
#[path = "formal_p493_year_tests.rs"]
mod year;

const CITIES: [&str; 7] = [
    "beijing", "tianjin", "shanghai", "nanking", "hankow", "canton", "berlin",
];
const AREAS: [&str; 4] = [
    "united_states_1900",
    "ottoman_empire",
    "russian_empire",
    "qing_empire",
];

fn installed() -> io::Result<(WorldBootstrap, InitialWorld)> {
    let root = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let bootstrap = WorldBootstrap::load_from(&root)?;
    let world = bootstrap.create("british_isles_1900")?;
    assert_eq!(world.administrative_opening.market_regions.len(), 9058);
    assert_eq!(
        world.macro_economy.local.len(),
        331,
        "retain all nodes, including legacy stock owners"
    );
    eprintln!(
        "P73 source=british_isles_1900 regions={} markets={} rayon={} factories={}",
        world.administrative_opening.market_regions.len(),
        world.macro_economy.local.len(),
        rayon::current_num_threads(),
        world.industrial_plants().count()
    );
    Ok((bootstrap, world))
}

// P70 household calorie series: demand and consumption both include meals in kind.
// Read the posted household rows; do not mistake smoothed nutrition for today's gap.
fn food(world: &InitialWorld, center: &str) -> (f64, f64) {
    let node = &world.macro_economy.local[center];
    let mut need = 0.;
    let mut gap = 0.;
    for (good, kcal) in [
        ("bread", 2570.),
        ("flour", 3640.),
        ("maize", 3640.),
        ("rice", 3560.),
        ("rye", 3380.),
        ("potatoes", 770.),
        ("vegetable_oil", 8840.),
        ("wheat", 3400.),
        ("pulses", 3400.),
    ] {
        let row = &node.goods[good];
        let scale = kcal
            * f64::from(
                world
                    .macro_economy
                    .household_catalogue_rate(good)
                    .unwrap()
                    .mass_kg,
            );
        need += row.demanded * scale;
        gap += (row.demanded - row.consumed) * scale;
    }
    (need, gap)
}

fn inspect(world: &InitialWorld, day: i64, hours: &BTreeMap<String, f64>) {
    let book = world.administrative_market_book().unwrap();
    let mut empty = [0; 3];
    let mut empty_covered = Vec::new();
    let mut unlocated = Vec::new();
    let mut stranded = Vec::new();
    let mut seen = BTreeSet::new();
    let mut placed = BTreeMap::new();
    for (id, node) in &book.nodes {
        let pop = &node.population;
        let count = node.resources.districts.len();
        let (crops, land) = node
            .resources
            .districts
            .iter()
            .map(|slot| crate::formal_bootstrap::administration::MarketBook::p73_land(slot.id))
            .fold((0., 0.), |(a, b), (c, d)| (a + c, b + d));
        let endpoint = id
            .strip_prefix("market:center:")
            .or_else(|| world.transport.network().area_node(&node.unit));
        let routed = endpoint.is_some_and(|p| {
            world.transport.freight_station(p).is_some()
                && world.transport.freight_unit(p) == Some(&node.unit)
        });
        for slot in &node.resources.districts {
            assert_eq!(
                world.sources.polity_population_bindings().get(&slot.polity),
                Some(&node.unit)
            );
            assert!(seen.insert(slot.id), "district {} counted twice", slot.id.index());
            assert_eq!(book.resource_centers.get(&slot.id), Some(id));
            if let Some((owner, _)) = book.districts.get(&slot.id) {
                assert_eq!(
                    owner,
                    id,
                    "resource and administrative scope differ for {}",
                    slot.id.index()
                );
            }
        }
        if pop.residents == 0 {
            empty[if id.starts_with("market:center:place:") {
                0
            } else if id.starts_with("market:center:hub:") {
                1
            } else {
                2
            }] += 1;
            if count > 0 {
                empty_covered.push(id);
            }
            eprintln!("P73 EMPTY day={day} id={id} physical={count} endpoint={endpoint:?} routed={routed}");
        } else {
            if count == 0 || land <= 0. {
                unlocated.push(id);
            }
            if !routed {
                stranded.push(id);
            }
            assert_eq!(pop.classes.iter().sum::<u64>(), pop.residents, "class drift {id}");
            assert!(pop.annual_civilian_labor_hours > 0, "no hours {id}");
            assert!(pop.district_hours.values().sum::<u64>() <= pop.annual_civilian_labor_hours);
        }
        *placed.entry(node.unit.as_str()).or_insert(0u64) += pop.residents;
        if CITIES
            .iter()
            .any(|city| id == &format!("market:center:place:{city}"))
            || AREAS
                .iter()
                .any(|unit| id == &format!("market:legacy_aggregate:{unit}"))
        {
            let (need, gap) = food(world, id);
            let available = hours.get(id).copied().unwrap_or_default();
            let worked = world.macro_economy.local[id].worked_hours;
            let util = (available > 0.).then(|| worked / available);
            let shortage = (need > 0.).then(|| gap / need);
            eprintln!("P73 DETAIL day={day} id={id} residents={} slots={count} crops_km2={crops:.2} land_equivalent={land:.2} annual_hours={} available={available} worked={worked} util={util:?} need_kcal={need} gap_kcal={gap} gap={shortage:?} endpoint={endpoint:?} routed={routed}", pop.residents, pop.annual_civilian_labor_hours);
        }
    }
    eprintln!("P73 SUMMARY day={day} zeros={} place_hub_domestic={empty:?} empty_covered={empty_covered:?} unlocated={unlocated:?} stranded={stranded:?} physical={}",
        empty.iter().sum::<usize>(), seen.len());
    let mut census = BTreeMap::new();
    let mut qing = 0;
    let mut persons = 0;
    let mut allocated_hours = BTreeMap::<&str, u64>::new();
    let clock = world.clock();
    for (pool, residents) in world.population.resident_pools() {
        let Some(unit) = world.market_unit_for_population(pool) else {
            continue;
        };
        let primary = &book.pool_markets[pool];
        assert_eq!(book.nodes[primary].unit, unit);
        *census.entry(unit).or_insert(0u64) += residents;
        if residents == 0 {
            continue;
        }
        let parts = book.portions(pool, primary, residents);
        assert_eq!(parts.iter().map(|(_, n)| n).sum::<u64>(), residents);
        for (id, n) in &parts {
            assert_eq!(book.nodes[*id].unit, unit);
            if *n != 0 {
                assert!(
                    !book.nodes[*id].resources.districts.is_empty(),
                    "unlocated pool {pool}"
                );
            }
        }
        if unit == "qing_empire" && pool != unit {
            qing += 1;
        }
        if pool == "administrative_region:germany_preussen" {
            let cities = parts
                .iter()
                .filter(|(id, n)| id.starts_with("market:center:") && *n > 0)
                .count();
            assert!(cities >= 2, "whole province assigned to only one city");
            let observed = book.local_rates(pool, primary, residents, |id| {
                if id == primary {
                    [1., 0., 1.]
                } else {
                    [0., 1., 1.]
                }
            });
            let home = parts.iter().find(|(id, _)| *id == primary).unwrap().1;
            assert!((observed[0] - home as f64 / residents as f64).abs() < 1e-12);
            assert!(observed[1] > 0. && (observed[2] - 1.).abs() < 1e-12);
            eprintln!("P73 PRUSSIA day={day} shares={parts:?}");
        }
        persons += residents;
        let (work, _) = world.population.market_household_inputs(
            pool,
            residents,
            clock,
            world.migration_reserved_at(pool),
            |cohort| {
                world.service.cohort_serving(pool, cohort)
                    + world.migration_reserved_cohort(pool, Some(cohort))
            },
            |id| world.macro_economy.household_catalogue_rate(id),
        );
        *allocated_hours.entry(unit).or_default() += work;
    }
    for (unit, n) in census {
        assert_eq!(placed[unit], n, "cross-border drift {unit}");
        let local = book
            .nodes
            .values()
            .filter(|node| node.unit == unit)
            .map(|node| node.population.annual_civilian_labor_hours)
            .sum::<u64>();
        assert_eq!(local, allocated_hours[unit], "lost or duplicated hours {unit}");
    }
    assert_eq!(qing, 89);
    // A documented census-parent link beats the alphabetically first of
    // several registered towns. The district's tally is not an urban count.
    let center = &book.pool_markets["raj_agra_benares"];
    assert_eq!(center, "market:center:place:benares");
    assert!(book.nodes[center]
        .resources
        .districts
        .iter()
        .any(|s| s.parent.as_deref() == Some("raj_agra_benares")));
    eprintln!(
        "P73 BENARES day={day} census={} market={}",
        world.population.resident_pool("raj_agra_benares").unwrap(),
        book.nodes[center].population.residents
    );
    eprintln!("P73 TOTAL day={day} persons={persons} qing_leaves={qing} exact_hours=true");
    assert_eq!(
        seen.len(),
        world
            .district_resources
            .districts
            .values()
            .filter(|r| world
                .sources
                .polity_population_bindings()
                .get(&r.polity)
                .is_some_and(|u| world.macro_economy.markets().contains_key(u)))
            .count()
    );
    for city in CITIES {
        let residents = book.nodes[&format!("market:center:place:{city}")]
            .population
            .residents;
        assert!(residents > 0, "empty {city}");
        if city == "berlin" {
            assert!(residents < 34_012_516, "Prussia has not been divided");
        }
    }
    assert!(
        empty_covered.is_empty(),
        "empty physical markets: {empty_covered:?}"
    );
    assert!(
        unlocated.is_empty(),
        "markets detached from physical resources: {unlocated:?}"
    );
    assert!(
        stranded.is_empty(),
        "residents without a freight terminal: {stranded:?}"
    );
}

#[test]
#[ignore = "requires the installed 1900 atlas"]
fn geography() -> io::Result<()> {
    let (_, world) = installed()?;
    inspect(&world, 0, &BTreeMap::new());
    Ok(())
}

fn physical_stocks(world: &InitialWorld) -> BTreeMap<String, f64> {
    let economy = world.macro_economy();
    let mut totals = BTreeMap::new();
    for good in economy.trade_catalogue() {
        if economy.commodity_info(good).unwrap().1 == "local_service" { continue; }
        let shelves: f64 = economy.local.values().map(|n| n.goods[good].inventory).sum();
        let domestic: f64 = economy.markets().values().map(|m| m.commodities[good].inventory).sum();
        assert!((shelves - domestic).abs() <= shelves.max(1.) * 1e-12, "{good} consolidated stock");
        let relief: f64 = economy.local.values().filter_map(|n| n.relief_food.get(good)).sum();
        let short_haul:f64=economy.local.values().map(|n|n.short_legs.off_shelf(good)).sum();
        totals.insert(good.to_owned(), shelves + relief + short_haul + economy.local.values().map(|n| n.seasonal.private(good)).sum::<f64>());
    }
    totals
}

fn advance(world: &mut InitialWorld, day: i64, path: &str) -> io::Result<f64> {
    advance_observed(world, day, path, None)
}

// Expose the existing per-good host oracle to the test-only split observer.
// Keep its cash, physical stock, and per-day clock assertions in one place.
impl InitialWorld {
    pub(crate) fn split_ledger_observed_day(&mut self, day: i64, label: &str) -> io::Result<(f64, f64)> {
        let mut book = year::YearBook::default();
        let raw = advance_observed(self, day, label, Some(&mut book))?;
        Ok((raw, book.max_relative))
    }
}

fn advance_observed(world: &mut InitialWorld, day: i64, path: &str, mut book: Option<&mut year::YearBook>) -> io::Result<f64> {
    use crate::formal_bootstrap::market_stability_soak;
    let opening = physical_stocks(world);
    market_stability_soak::begin_market_day(world, day);
    let start = std::time::Instant::now();
    for _ in 0..95 {
        world.advance_migrated_domains(15, &BTreeMap::new())?;
    }
    let first = start.elapsed();
    let sample = path == "continuous" && matches!(day, 1 | 90);
    let mut hours = BTreeMap::new();
    if sample {
        let managed = world.managed_residents(&BTreeMap::new())?;
        hours = world
            .local_economic_inputs(&managed)
            .into_iter()
            .map(|(id, row)| (id, row.hours))
            .collect();
    }
    let close = std::time::Instant::now();
    world.advance_migrated_domains(15, &BTreeMap::new())?;
    let elapsed = first + close.elapsed();
    eprintln!("P73 TIMING path={path} day={day} us={}", elapsed.as_micros());
    let (cash, budget) = world.ledger.cash_conservation();
    let deaths = world
        .macro_economy
        .local
        .values()
        .map(|n| n.famine_deaths)
        .sum::<u64>();
    eprintln!("P73 DAILY path={path} day={day} cash={cash} budget={budget} difference={} cumulative_famine={deaths}", cash - budget);
    assert_eq!(cash, budget, "{path} day={day}");
    let mut flows = market_stability_soak::take_stock_flows(|id, shipped, factory, workshop| {
        if let Some(book) = book.as_deref_mut() {
            book.record_sales(id, shipped, factory, workshop);
        }
    });
    // The district's same-day relief is a spot sale AND part of consumed.
    // Remove that overlap using the accepted orders, never a balance residual.
    for entry in world.district_decisions().filter(|r| r.minute == day * MINUTES_PER_DAY) {
        if let crate::formal_bootstrap::regime::DistrictAction::GrainRelief { good, quantity_milli } = &entry.order.action {
            *flows.entry(good.clone()).or_default() += *quantity_milli as f64 / 1000.;
            eprintln!("WAREHOUSE relief day={day} good={good} milli={quantity_milli}");
        }
    }
    let economy = world.macro_economy();
    let mut max_error = 0_f64;
    for (good, end) in physical_stocks(world) {
        let mut produced = 0.;
        let mut consumed = 0.;
        let mut loss = 0.;
        for n in economy.local.values() {
            let row = n.goods[&good];
            produced += row.produced;
            consumed += row.consumed;
            loss += n.warehouse.as_ref().unwrap().last_day.lost_units.get(&good).copied().unwrap_or(0.);
        }
        let other = flows.get(&good).copied().unwrap_or(0.);
        let start = opening[&good];
        let error = (start + produced + other - consumed - loss - end).abs();
        assert!(error <= (start + produced + other.abs()).max(1.) * 1e-12,
            "{path} day={day} {good}: start={start} produced={produced} net={other} consumed={consumed} lost={loss} end={end} error={error}");
        if let Some(book) = book.as_deref_mut() {
            book.max_relative = book.max_relative.max(error / (start + produced + other.abs()).max(1.));
        }
        max_error = max_error.max(error);
    }
    let stores = || economy.local.values().map(|n| &n.warehouse.as_ref().unwrap().last_day);
    let overflow = stores().filter(|s| s.outdoor_slots > 0.).count();
    let paid: i64 = stores().map(|s| s.paid_centimes).sum();
    let losses: usize = stores().map(|s| s.lost_units.len()).sum();
    eprintln!("WAREHOUSE path={path} day={day} goods={} max_error={max_error:e} overflow={overflow} paid={paid} losses={losses}", opening.len());
    assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY);
    if sample {
        inspect(world, day, &hours);
    }
    Ok(max_error)
}

#[test]
#[ignore = "installed map: 90 days + 15-day native replay"]
fn p73_formal_90days() -> io::Result<()> {
    let (bootstrap, mut world) = installed()?;
    let logs = PathBuf::from(std::env::var_os("WWO_P73_SCRATCH").expect("WWO_P73_SCRATCH"));
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let slot = logs.join(format!("p73-{suffix}-15.bin"));
    let original = logs.join(format!("p73-{suffix}-30.bin"));
    let replay = logs.join(format!("p73-{suffix}-15plus15.bin"));
    let mut audit = cash_audit::Audit::default();
    audit.sample(&world, 0);
    for day in 1..=90 {
        advance(&mut world, day, "continuous")?;
        audit.sample(&world, day);
        if day == 15 {
            write_native_slot(&slot, &world)?;
            assert!(std::fs::read(&slot)?.starts_with(b"WWOB\x02"));
        }
        if day == 30 {
            write_native_slot(&original, &world)?;
        }
    }
    let (orders, delivered, started, switched) = world.retrofit_counts();
    eprintln!("P491C day=90 orders={orders} machinery_delivered={delivered} started={started} switched={switched}");
    drop(world);
    let mut restored = read_native_slot(&slot, &bootstrap)?;
    assert_eq!(restored.clock().snapshot().total_minutes, 15 * MINUTES_PER_DAY);
    for day in 16..=30 {
        advance(&mut restored, day, "replay")?;
    }
    write_native_slot(&replay, &restored)?;
    let expected = std::fs::read(&original)?;
    let actual = std::fs::read(&replay)?;
    assert!(
        expected.starts_with(b"WWOB\x02") && expected == actual,
        "native 15+15 differs"
    );
    eprintln!("P73 REPLAY WWOB v2 15+15 byte-identical: {} bytes", actual.len());
    std::fs::remove_file(slot)?;
    if std::env::var_os("WWO_P73_KEEP_REPLAY").is_none() {
        std::fs::remove_file(original)?;
        std::fs::remove_file(replay)?;
    }
    Ok(())
}

#[test]
#[ignore = "installed 331-market world, 90 autonomous days"]
fn p492_joint_90_days() -> io::Result<()> {
    use crate::formal_bootstrap::freight::FreightState;
    use crate::formal_macro::StopReason;
    const UK: &str = "organization:gov_british_isles_1900";
    let (bootstrap, mut world) = installed()?;
    world.validate_banknotes()?;
    let uk = world.banknote_quote(UK).unwrap();
    assert_eq!(uk.suspension, None);
    assert_eq!(physical_stocks(&world).len(), 65);
    eprintln!("492 opening cash={} UK={uk:?}", world.ledger.base_money());
    // Test occupation on a separate administrative state; preserve the
    // exact opening state before the first autonomous tick.
    let original = world.administrative_state.clone();
    let london = world.administrative_opening.places["place:london"];
    std::sync::Arc::make_mut(&mut world.administrative_state).set_control(
        london, "organization:gov_empire_of_japan", crate::administrative::Occupation::Occupied);
    assert_eq!(world.banknote_quote(UK).unwrap().suspension,
        Some(crate::formal_bootstrap::finance::banknotes::Suspension::War));
    world.administrative_state = original;
    assert_eq!(world.banknote_quote(UK).unwrap(), uk);
    let mut blocked_firm_days = 0;
    let mut issues = BTreeSet::new();
    let mut bulk_sales = 0;
    let mut bought = BTreeSet::new();
    let mut sold = BTreeSet::new();
    let (mut running, mut shifts, mut blocked, mut all_blocked) = (0, 0, 0, 0);
    for day in 1..=90 {
        use crate::formal_ledger::MonetaryVoucherKind::*;
        let opening = world.ledger.base_money();
        let start = (day - 1) * MINUTES_PER_DAY;
        let prior = world.ledger.monetary_vouchers().iter().rev()
            .take_while(|v| v.minute == start).count();
        advance(&mut world, day, "492")?;
        let mut net = 0;
        for v in world.ledger.monetary_vouchers().iter().skip_while(|v| v.minute < start).skip(prior) {
            match v.kind {
                CurrencyIssuance => {
                    assert!(v.id.starts_with("issuance:reserve_conversion:"), "{}", v.id);
                    net += v.amount;
                }
                CurrencyRetirement => net -= v.amount,
                BankDepositCreation => {}
            }
        }
        assert_eq!(opening + net, world.ledger.base_money(), "cash day {day}");
        world.validate_banknotes()?;
        let (actual, authorized) = world.ledger.cash_conservation();
        assert_eq!(actual, i128::from(world.ledger.base_money()));
        assert_eq!(actual, authorized);
        assert_eq!(world.banknote_quote(UK).unwrap().suspension, None, "UK day {day}");
        for lot in world.arbitrage_lots() {
            bought.insert(lot.id);
            if matches!(lot.state, FreightState::Sold { .. }) && sold.insert(lot.id)
                && matches!(lot.good.as_str(), "wheat" | "rice" | "sugar" | "coal" | "steel" | "kerosene") {
                bulk_sales += 1;
            }
        }
        let reasons = world.stopped_plant_attributions();
        let mut machines = 0;
        let mut insufficient = false;
        for (plant, _) in world.industrial_plants().filter(|(p, _)| p.recipe == "machine_works") {
            let firm = plant.firm();
            if world.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or(0) > 0 {
                machines += 1;
            } else if reasons.get(&firm).is_some_and(|r| r.reason == StopReason::InsufficientBacking) {
                insufficient = true;
                blocked_firm_days += 1;
            }
        }
        running += usize::from(machines > 0);
        shifts += machines;
        blocked += usize::from(insufficient);
        all_blocked += usize::from(reasons.values().any(|r| r.reason == StopReason::InsufficientBacking));
        if day == 15 {
            assert!(!world.macro_economy.shipments().is_empty());
            world.check_492_reload(&bootstrap)?;
        }
        let pool=world.auctions();
        let sold_count=pool.sales().count();
        eprintln!("493A day={day} filed={} open={} sold={sold_count} cross={} auction_cash={} inventory_cash={} supplier_loss={} bank_loss={} wage_loss={}",
            sold_count+pool.listings().count(),pool.listings().count(),
            pool.sales().filter(|(l,_)|l.sale.as_ref().unwrap().cross_market).count(),
            pool.sales().map(|(l,_)|l.sale.as_ref().unwrap().price).sum::<i64>(),
            pool.sales().map(|(l,c)|c.proceeds-l.sale.as_ref().unwrap().price).sum::<i64>()+world.private_credit().bankruptcies().map(|c|c.proceeds).sum::<i64>(),
            pool.claims().filter(|(_,c)| c.kind==crate::formal_bootstrap::finance::auction::ClaimKind::Supplier).map(|(_,c)|c.written_off).sum::<i64>(),
            world.private_credit().banks().map(|b|b.principal_written_off).sum::<i64>(),
            pool.wage_shocks().map(|(_,_,n)|n).sum::<i64>());
        for flow in world.private_credit().flows.values().filter(|f| f.kind == "loan_issue") {
            issues.insert(flow.id.clone());
        }
        let bank_issues = issues.len();
        let retrofit_issues = world.private_credit().retrofit_loans().count();
        eprintln!("492 day={day} bank_issues={bank_issues} retrofit_issues={retrofit_issues} bought={} sold={} bulk={bulk_sales} machine_days={running} firm_days={shifts} blocked={blocked} blocked_firm_days={blocked_firm_days} all_blocked={all_blocked} retrofit={:?}",
            bought.len(), sold.len(), world.retrofit_counts());
    }
    Ok(())
}

#[test]
#[ignore = "installed British opening, 180 days and native replay"]
fn p495c_britain() -> io::Result<()> {
    use crate::formal_household::demand::{tier, Tier};
    let (bootstrap, mut world) = installed()?;
    let out = PathBuf::from(std::env::var_os("WWO_YEAR_DIR").unwrap());
    let prices = world.macro_economy.local.values().next().unwrap().goods.clone();
    let mut tiers = [[0_f64; 2]; 2];
    let mut crops = [0.; 6];
    let mut peak = 0_f64;
    let mut switches = BTreeSet::new();
    let mut last = BTreeMap::new();
    let mut first = [[0.;2];2];
    let mut shifted = 0.;
    let mut class_cash = [0i64;2];
    for day in 0..=180 {
        if day > 0 {
            use crate::formal_ledger::MonetaryVoucherKind::*;
            let opening = world.ledger.base_money();
            let start = (day - 1) * MINUTES_PER_DAY;
            let prior = world.ledger.monetary_vouchers().iter().rev().take_while(|v| v.minute == start).count();
            let error = advance(&mut world, day, "495C")?;
            let net: i64 = world.ledger.monetary_vouchers().iter()
                .skip_while(|v| v.minute < start).skip(prior).map(|v| match v.kind {
                    CurrencyIssuance => v.amount,
                    CurrencyRetirement => -v.amount,
                    BankDepositCreation => 0,
                }).sum();
            assert_eq!(opening + net, world.ledger.base_money(), "day {day}");
            peak = peak.max(error);
            world.validate_banknotes()?;
            assert_eq!(world.ledger.cash_conservation().0, i128::from(world.ledger.base_money()));
            assert_eq!(physical_stocks(&world).len(), 65);
            for (center,node) in &world.macro_economy.local {
                let supply = ["raw_cotton","sugar","oilseeds","tobacco","tea","coffee"]
                    .map(|id| node.goods[id].produced);
                let now = [node.goods["wheat"].unit_price(), supply.iter().sum::<f64>()];
                let before = last.insert(center.clone(),now);
                if node.crop_shift_hours() > 0. {
                    if switches.insert(center.clone()) {
                        for (sum, daily) in first.iter_mut().zip([before.unwrap(), now]) {
                            for (v,x) in sum.iter_mut().zip(daily) { *v += x; }
                        }
                    }
                    shifted += node.crop_shift_hours();
                }
                if day % 30 == 0 {
                    for (from,to) in [(3,0),(2,0),(1,0),(2,3),(1,2),(0,2)] {
                        let minute = day * MINUTES_PER_DAY;
                        if let Some(p) = world.ledger.payment(&format!("class-shift:{center}:{minute}:{from}:{to}")) {
                            class_cash[usize::from(to > from)] += p.amount;
                        }
                    }
                }
                for (id, row) in &node.goods {
                    let t = match tier(id) {
                        _ if world.macro_economy.commodity_info(id).unwrap().1 == "local_service" => 0,
                        Some(Tier::Survival) => continue,
                        Some(Tier::Ordinary) => 0,
                        _ => 1,
                    };
                    tiers[t][0] += row.consumed * prices[id].unit_price();
                    tiers[t][1] += row.demanded * prices[id].unit_price();
                }
                for (sum,x) in crops.iter_mut().zip(supply) { *sum += x; }
            }
        }
        if matches!(day, 0 | 89 | 90 | 120 | 179 | 180) {
            let mut classes = [0_u64; 5];
            for (pool, n) in world.population.resident_pools() {
                for (sum, x) in classes.iter_mut().zip(world.population.market_classes(pool, n)) {
                    *sum += x;
                }
            }
            let total = world.population.resident_pools().map(|(_,n)| n).sum::<u64>();
            assert_eq!(total, classes.iter().sum::<u64>());
            let wheat = world.macro_economy.local.values().map(|n| n.goods["wheat"].unit_price()).sum::<f64>() / 331.;
            let fill = tiers.map(|[q,d]| q/d.max(1.));
            let cash = world.ledger.base_money();
            eprintln!("495C shifted_markets={} worked_hours={shifted} class_cash_down_up={class_cash:?} first_shift_wheat_supply_sums={first:?}", switches.len());
            eprintln!("495C D{day} population={total} classes={classes:?} fill={fill:?} wheat={wheat} crops={crops:?} cash={cash} peak={peak:e}");
        }
        let slot = out.join("households15.wwob");
        if day == 15 { write_native_slot(&slot,&world)?; }
        if day == 30 {
            let mut restored = read_native_slot(&slot,&bootstrap)?;
            for n in 16..=30 { advance(&mut restored,n,"495C replay")?; }
            let direct = out.join("households30.wwob");
            let replay = out.join("households30_replay.wwob");
            write_native_slot(&direct,&world)?;
            write_native_slot(&replay,&restored)?;
            let expected = std::fs::read(&direct)?;
            assert!(expected.starts_with(b"WWOB\x02") && std::fs::read(&replay)? == expected);
            eprintln!("495C WWOB v2 15+15 identical {} bytes",expected.len());
        }
    }
    Ok(())
}

#[test]
#[ignore = "explicit installed-atlas D90 plus native 45-day replay"]
fn l1_civic_upkeep_formal_d90() -> io::Result<()> {
    let root = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA")
        .ok_or_else(|| io::Error::other("WWO_FORMAL_MAP_DATA must point to the installed 1900 atlas"))?);
    let scratch = PathBuf::from(std::env::var_os("WWO_CIVIC_UPKEEP_SCRATCH")
        .ok_or_else(|| io::Error::other("WWO_CIVIC_UPKEEP_SCRATCH must point to a separate test folder"))?);
    let bootstrap = WorldBootstrap::load_from(&root)?;
    let mut world = bootstrap.create("british_isles_1900")?;
    let checkpoint = scratch.join("civic-d45.wwob");
    let direct = scratch.join("civic-d90-direct.wwob");
    let replay = scratch.join("civic-d90-replay.wwob");
    let initial = physical_stocks(&world);
    assert_eq!(initial.len(), 65);
    eprintln!("CIVIC FORMAL markets={} physical={}", world.macro_economy.local.len(), initial.len());
    let mut absolute: f64 = 0.;
    let mut flows = year::YearBook::default();
    let mut purchases = BTreeMap::<&str, (usize, i128)>::new();
    for day in 1..=90 {
        absolute = absolute.max(advance_observed(&mut world, day, "civic-direct", Some(&mut flows))?);
        // Read each receipt on its posting day, before ledger finality retires its detail.
        for (center, local) in &world.macro_economy.local {
            for (owner, row) in local.civic_upkeep.iter().filter(|(_, row)| row.day == day) {
                let payer = format!("account:treasury:{owner}");
                let market = &world.macro_economy.markets()[&local.unit].id;
                let seller = crate::formal_ledger::Ledger::market_account_id(market);
                let mut paid = 0;
                for (kind, good, quantity) in row.delivered_lots() {
                    let id = format!("civic-upkeep:{owner}:{day}:{center}:{kind}:{good}");
                    let reference = format!("{center}|{good}|{quantity}");
                    let amount = world.ledger.posted_amount(&id, &payer, &seller, "goods", &reference)
                        .unwrap_or_else(|| panic!("missing civic payment {id} for {reference}"));
                    assert!(amount > 0, "unpaid civic delivery {id}");
                    paid += amount;
                    let totals = purchases.entry(kind).or_default();
                    totals.0 += 1;
                    totals.1 += i128::from(amount);
                }
                assert_eq!(paid, row.paid_centimes, "civic receipts {owner} {center} D{day}");
            }
        }
        if day == 45 { write_native_slot(&checkpoint, &world)?; }
    }
    for kind in ["housing", "services"] {
        let (lots, cents) = purchases.get(kind).copied().unwrap_or_default();
        eprintln!("CIVIC D1-D90 kind={kind} delivered_lots={lots} paid_centimes={cents}");
        assert!(lots > 0 && cents > 0, "no paid {kind} deliveries on formal review path");
    }
    let mut housing = 0;
    let mut services = 0;
    let mut paid = 0_i128;
    for row in world.macro_economy.local.values().flat_map(|m| m.civic_upkeep.values()) {
        housing += usize::from(row.coverage()[0].is_some());
        services += usize::from(row.coverage()[1].is_some());
        paid += i128::from(row.paid_centimes);
    }
    assert!(housing > 0 && services > 0 && paid > 0, "no real civic purchasing on formal review path");
    eprintln!("CIVIC D90 housing_records={housing} service_records={services} last_reviews_paid={paid} max_raw_absolute={absolute:e}");
    write_native_slot(&direct, &world)?;
    drop(world);
    let mut world = read_native_slot(&checkpoint, &bootstrap)?;
    assert_eq!(world.clock().snapshot().total_minutes, 45 * MINUTES_PER_DAY);
    for day in 46..=90 {
        absolute = absolute.max(advance_observed(&mut world, day, "civic-replay", Some(&mut flows))?);
    }
    write_native_slot(&replay, &world)?;
    let expected = std::fs::read(direct)?;
    let actual = std::fs::read(replay)?;
    assert!(expected.starts_with(b"WWOB\x02") && actual == expected, "civic 45+45 native replay differs");
    eprintln!("CIVIC WWOB v2 45+45 identical: {} bytes; max raw absolute={absolute:e} max relative={:e}",
        actual.len(), flows.max_relative);
    Ok(())
}

#[test]
#[ignore = "requires installed map and a fresh run directory"]
fn logistics_backend_installed_45_plus_45() -> io::Result<()> {
    use crate::formal_bootstrap::freight::logistics::{ShipmentRequest, StandingRouteStatus};
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let mut world = bootstrap.create("british_isles_1900")?;
    // This ticket pins 8867f04a; after the L0 integration this full installed
    // opening has 344 rather than the older profile's 331 stock centers.
    assert_eq!(world.macro_economy.local.len(), 344);
    let out = PathBuf::from(std::env::var_os("WWO_LOGISTICS_OUT").expect("WWO_LOGISTICS_OUT"));
    std::fs::create_dir_all(&out)?;
    let d45 = out.join("logistics-d45.wwob");
    let d90 = out.join("logistics-d90.wwob");
    let replay = out.join("logistics-replay.wwob");
    let actor = world.player.clone();
    let shop = "organization:opening_london_merchant";
    assert_eq!(physical_stocks(&world).len(), 65);
    let mut book = year::YearBook::default();
    // The opening shop appoints its local manager on the first formal close.
    let mut raw = advance_observed(&mut world, 1, "standing continuous", Some(&mut book))?;
    world.accept_organization_partnership(shop)?;
    world.contribute_to_business(shop, 500)?;
    let id = world.add_standing_route(&actor, ShipmentRequest {
        organization: shop.into(), destination: "place:berlin".into(), good: "kerosene".into(),
        quantity_milli: 1000, minimum_margin_centimes: 1,
    }).expect("formal opening merchant and foreign market");
    let mut dispatched = 0;
    for day in 2..=90 {
        raw = raw.max(advance_observed(&mut world, day, "standing continuous", Some(&mut book))?);
        let route = world.standing_routes().find(|s| s.id == id).expect("live standing route");
        assert_eq!(route.last_attempt_day, day);
        dispatched += usize::from(route.status == StandingRouteStatus::Dispatched);
        if day == 45 { write_native_slot(&d45, &world)?; }
    }
    write_native_slot(&d90, &world)?;
    let continuous = std::fs::read(&d90)?;
    drop(world);
    let mut world = read_native_slot(&d45, &bootstrap)?;
    let d45_rewrite = out.join("logistics-d45-rewrite.wwob");
    write_native_slot(&d45_rewrite, &world)?;
    assert_eq!(std::fs::read(&d45)?, std::fs::read(&d45_rewrite)?);
    for day in 46..=90 {
        raw = raw.max(advance_observed(&mut world, day, "standing replay", Some(&mut book))?);
    }
    write_native_slot(&replay, &world)?;
    let resumed = std::fs::read(&replay)?;
    assert!(continuous.starts_with(b"WWOB\x02"));
    assert!(continuous == resumed, "formal standing-route WWOB v2 45+45 differs");
    eprintln!("LOGISTICS ACCEPTANCE days=90 replay=45 cash_delta=0 goods=65 raw_max={raw:e} relative_max={:e} bytes={} dispatched={dispatched}",
        book.max_relative, resumed.len());
    Ok(())
}

#[test]
#[ignore = "requires installed formal map and fresh WWO_SUBPOP_RUN_DIR"]
fn subpopulation_formal_45_plus_45() -> io::Result<()> {
    let map = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("installed map"));
    let scratch = PathBuf::from(std::env::var_os("WWO_SUBPOP_RUN_DIR").expect("fresh run directory"));
    let bootstrap = WorldBootstrap::load_from(&map)?;
    let mut world = bootstrap.create("british_isles_1900")?;
    assert_eq!(world.administrative_opening.market_regions.len(), 9058);
    assert_eq!(world.district_resources.districts.len(), 8722);
    assert_eq!(world.macro_economy.local.len(), 344);
    assert_eq!(physical_stocks(&world).len(), 65);
    let midway = scratch.join("subpop-d45.wwob");
    let continuous = scratch.join("subpop-d90.wwob");
    let replay = scratch.join("subpop-d90-replay.wwob");
    let mut continuous_book = year::YearBook::default();
    let mut replay_book = year::YearBook::default();
    let mut max_absolute = 0f64;
    const OPENING: u64 = 1_595_074_246;
    let reconcile = |world: &InitialWorld, path: &str, net: i64| {
        let day = world.clock().current_day();
        let total = world.population.global_total();
        let change = i128::from(total) - i128::from(OPENING);
        let difference = change - i128::from(net);
        if matches!(day, 0 | 45 | 90) {
            eprintln!("SUBPOP POPULATION path={path} day={day} opening={OPENING} total={total} change={change} cumulative_net={net} difference={difference}");
        }
        assert_eq!(difference, 0, "{path} D{day} population journal");
        assert_eq!(world.population.totals().values().sum::<u64>(), total, "{path} D{day} polity totals");
    };
    // The journal buckets events by calendar date. The opening midnight is
    // already in the opening stock, while the closing midnight belongs to the next date.
    let opening_net = |world: &InitialWorld| {
        let rows = world.population.recorded_population_days(None, world.clock(), 1);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].journal_covers_day);
        rows[0].net()
    };
    let daily_net = |world: &InitialWorld, already_counted: i64| {
        let rows = world.population.recorded_population_days(None, world.clock(), 2);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.journal_covers_day));
        rows[0].net() - already_counted + rows[1].net()
    };
    assert_eq!(world.population.global_total(), OPENING);
    let mut continuous_net = 0;
    let mut replay_net = 0;
    reconcile(&world, "continuous", continuous_net);
    for day in 1..=90 {
        let before = opening_net(&world);
        max_absolute = max_absolute.max(advance_observed(&mut world, day, "subpop-continuous", Some(&mut continuous_book))?);
        world.validate_banknotes()?;
        continuous_net += daily_net(&world, before);
        reconcile(&world, "continuous", continuous_net);
        if day == 45 {
            replay_net = continuous_net;
            write_native_slot(&midway, &world)?;
        }
    }
    write_native_slot(&continuous, &world)?;
    drop(world);
    let mut restored = read_native_slot(&midway, &bootstrap)?;
    assert_eq!(restored.clock().snapshot().total_minutes, 45 * MINUTES_PER_DAY);
    reconcile(&restored, "replay", replay_net);
    for day in 46..=90 {
        let before = opening_net(&restored);
        max_absolute = max_absolute.max(advance_observed(&mut restored, day, "subpop-replay", Some(&mut replay_book))?);
        restored.validate_banknotes()?;
        replay_net += daily_net(&restored, before);
        reconcile(&restored, "replay", replay_net);
    }
    assert_eq!(continuous_net, replay_net, "D90 cumulative population flow");
    write_native_slot(&replay, &restored)?;
    let expected = std::fs::read(&continuous)?;
    assert!(expected.starts_with(b"WWOB\x02"));
    let actual = std::fs::read(&replay)?;
    assert!(actual == expected, "D90 native replay differs: continuous {} bytes, replay {} bytes, first byte difference {:?}",
        expected.len(), actual.len(), expected.iter().zip(&actual).position(|(a, b)| a != b));
    eprintln!("SUBPOP REPLAY 45+45 bytes={} max_abs={max_absolute:e} max_relative={:e}",
        expected.len(), continuous_book.max_relative.max(replay_book.max_relative));
    Ok(())
}

#[test]
#[ignore = "requires installed formal atlas and an exclusive scratch output directory"]
fn seasonal_reserve_formal_d90_d45() -> io::Result<()> {
    let atlas = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let out = PathBuf::from(std::env::var_os("WWO_SEASONAL_OUT").expect("WWO_SEASONAL_OUT"));
    std::fs::create_dir(&out)?;
    let boot = WorldBootstrap::load_from(&atlas)?;
    let mut world = boot.create("british_isles_1900")?;
    assert_eq!(physical_stocks(&world).len(),65);
    assert_eq!(world.administrative_opening.market_regions.len(),9058);
    let mut book = year::YearBook::default();
    let mut raw = 0f64;
    let mut d45_holders = 0;
    for day in 1..=90 {
        raw = raw.max(advance_observed(&mut world,day,"reserve-full",Some(&mut book))?);
        if day == 45 {
            d45_holders = world.macro_economy.local.values().filter(|m| !m.seasonal.pantry.is_empty()).count();
            write_native_slot(&out.join("day45.wwob"), &world)?;
        }
    }
    write_native_slot(&out.join("day90.wwob"), &world)?;
    drop(world);
    let mut replay = read_native_slot(&out.join("day45.wwob"), &boot)?;
    assert_eq!(replay.clock().current_day(),45);
    for day in 46..=90 { advance_observed(&mut replay,day,"reserve-replay",Some(&mut book))?; }
    write_native_slot(&out.join("day45plus45.wwob"), &replay)?;
    let expected = std::fs::read(out.join("day90.wwob"))?;
    assert!(expected.starts_with(b"WWOB\x02"));
    assert!(expected == std::fs::read(out.join("day45plus45.wwob"))?, "D45+45 differs from uninterrupted D90");
    eprintln!("SEASONAL D90 markets={} cash_zero_days=90 physical=65 max_abs={raw:e} max_relative={:e} D45_pantry_markets={d45_holders} identical_bytes={}", replay.macro_economy.local.len(),book.max_relative,expected.len());
    Ok(())
}

#[test]
#[ignore = "installed British world and two independent continuations"]
fn migration_tickets_native_d90_and_d45_restart() -> io::Result<()> {
    let atlas=PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let out=PathBuf::from(std::env::var_os("WWO_YEAR_DIR").expect("unique WWO_YEAR_DIR"));
    let bootstrap=WorldBootstrap::load_from(&atlas)?;
    let mut world=bootstrap.create("british_isles_1900")?;
    assert_eq!(world.administrative_opening.market_regions.len(),9058,"installed administrative release, not fixtures");
    eprintln!("MIGRATION official regions={} markets={} factories={}",world.administrative_opening.market_regions.len(),
        world.macro_economy.local.len(),world.industrial_plants().count());
    assert_eq!(physical_stocks(&world).len(),65);
    let d45=out.join("migration-d45.wwob"); let direct=out.join("migration-direct90.wwob");
    let replay=out.join("migration-reload90.wwob");
    assert!(!d45.exists() && !direct.exists() && !replay.exists());
    let mut book=year::YearBook::default();let mut raw=0.0f64;
    let mut receipts=BTreeSet::new(); let mut tickets=BTreeSet::new(); let mut fares=0i128;
    for day in 1..=90 {
        raw=raw.max(advance_observed(&mut world,day,"migration direct",Some(&mut book))?);
        for r in world.ledger.personal_receipts("service:formal_transport")
            .take_while(|r|r.minute>=(day-1)*MINUTES_PER_DAY)
            .filter(|r|r.incoming && r.kind=="transport_fare" && r.id.starts_with("population-ticket:")) {
            if receipts.insert(r.id.to_owned()) { tickets.insert(r.reference.to_owned()); fares+=i128::from(r.amount); }
        }
        world.validate_banknotes()?; assert_eq!(physical_stocks(&world).len(),65);
        if day==45 {write_native_slot(&d45,&world)?;}
    }
    write_native_slot(&direct,&world)?;
    drop(world);
    let mut restarted=read_native_slot(&d45,&bootstrap)?;
    let roundtrip=out.join("migration-reload45.wwob"); write_native_slot(&roundtrip,&restarted)?;
    assert!(std::fs::read(&roundtrip)?==std::fs::read(&d45)?,"D45 WWOB differs");
    for day in 46..=90 {
        raw=raw.max(advance_observed(&mut restarted,day,"migration replay",Some(&mut book))?);
        restarted.validate_banknotes()?; assert_eq!(physical_stocks(&restarted).len(),65);
    }
    write_native_slot(&replay,&restarted)?;
    let bytes=std::fs::read(&direct)?;
    assert!(bytes.starts_with(b"WWOB\x02") && std::fs::read(&replay)?==bytes,"D90 WWOB differs");
    eprintln!("MIGRATION 90/90 cash=0 goods=65 relative={:e} raw={:e} replay_days=45 D90_WWOB_bytes={}",book.max_relative,raw,bytes.len());
    eprintln!("MIGRATION observed public-carrier tickets={} cash paid={fares}",tickets.len());
    Ok(())
}

#[test]
fn short_legs_formal_d90_with_d45_restart() -> io::Result<()> {
    let atlas=PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let output=PathBuf::from(std::env::var_os("WWO_SHORTLEGS_OUT").expect("WWO_SHORTLEGS_OUT"));
    let bootstrap=WorldBootstrap::load_from(&atlas)?;
    let mut world=bootstrap.create("british_isles_1900")?;
    assert_eq!(world.administrative_opening.market_regions.len(),9058);
    assert_eq!(physical_stocks(&world).len(),65);
    let mut book=year::YearBook::default();
    let counts=world.local_economic_inputs(&world.managed_residents(&BTreeMap::new())?).values()
        .map(|row|row.resources.short_leg_coverage()).fold((0,0),|(x,y),(a,b)|(x+a,y+b));
    assert!(counts.1>0 && counts.1<=counts.0);
    eprintln!("SHORT_LEGS opening catchment_sources={} dry_segments={} pending_topology={}",counts.0,counts.1,counts.0-counts.1);
    let mut raw=0_f64;
    for day in 1..=90 {
        raw=raw.max(advance_observed(&mut world,day,"short_legs",Some(&mut book))?);
        if day==45 {write_native_slot(&output.join("d45.bin"),&world)?;}
    }
    let fees:i64=world.macro_economy.local.values().map(|n|n.short_legs.paid_centimes).sum();
    let paid_markets=world.macro_economy.local.values().filter(|n|n.short_legs.paid_centimes>0).count();
    assert!(fees>0 && paid_markets>0);
    eprintln!("SHORT_LEGS paying_markets={paid_markets}");
    write_native_slot(&output.join("d90.bin"),&world)?;
    drop(world);
    let mut resumed=read_native_slot(&output.join("d45.bin"),&bootstrap)?;
    for day in 46..=90 {advance(&mut resumed,day,"short_legs_replay")?;}
    write_native_slot(&output.join("d45plus45.bin"),&resumed)?;
    let saved=std::fs::read(output.join("d90.bin"))?;
    assert!(saved.starts_with(b"WWOB\x02"));
    assert!(saved==std::fs::read(output.join("d45plus45.bin"))?,"D90 restart differs");
    eprintln!("SHORT_LEGS cash=90/90 physical=5850 raw={raw:e} relative={:e} paid={fees} wwob={}",book.max_relative,saved.len());
    Ok(())
}

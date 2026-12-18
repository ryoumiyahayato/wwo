//! Installed-world regression. No probes in the matching, settlement or production paths.
use super::*;
use std::collections::BTreeSet;
#[path = "formal_p73_cash_audit.rs"]
mod cash_audit;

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

fn advance(world: &mut InitialWorld, day: i64, path: &str) -> io::Result<()> {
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
    assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY);
    if sample {
        inspect(world, day, &hours);
    }
    Ok(())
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
    audit.sample(&world, 0); crate::diag_timer::flush(0);
    for day in 1..=90 {
        advance(&mut world, day, "continuous")?;
        
        crate::diag_timer::flush(day as u32);
        audit.sample(&world, day);
        ab4_chart(&world, day)?;
        crate::diag_timer::flush(1000+day as u32);
        if day<=35 || day%30==0 {
            for (id,node) in &world.macro_economy.local {
                let (need,gap) = food(&world,id);
                let e=&world.macro_economy;
                let m=&e.markets()[&node.unit];
                let a=world.ledger.default_account(&m.id);
                crate::diag_ab::log("market",format_args!("{day},{id},{},{},{},{},{need},{gap},{},{},{},{},{},{}", node.unit,node.famine_deaths,node.nutrition,world.crisis_famine_at(id),node.producer_cash,e.trade_budget(&node.unit,&world.ledger),a.as_ref().map_or(0,|x|x.cash),a.as_ref().map_or(0,|x|x.reserved),m.convertible(),m.import_budget()));
            }
        }
        if day==90 {
            for (id,payer,amount) in world.ledger.all_import_duty_holds(){
                crate::diag_ab::log("duty",format_args!("live,{id},{payer},{amount},{}",world.ledger.last_minute()));
            }
        }
        crate::diag_ab::flush();
    
        if day == 15 {
            write_native_slot(&slot, &world)?;
            assert!(std::fs::read(&slot)?.starts_with(b"WWOB\x02"));
        }
        if day == 30 {
            write_native_slot(&original, &world)?;
        }
    }
    crate::diag_ab::REPLAY.store(true, std::sync::atomic::Ordering::Relaxed); drop(world);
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

// Read-only, after the day's 96 steps and outside the timing loop.
// Include at p73_alignment module scope and call ab4_chart(&world, day)? once after audit.sample(&world, day).
fn ab4_chart(world: &InitialWorld, day: i64) -> std::io::Result<()> {
    use std::io::Write as _;
    let dir = std::path::PathBuf::from(std::env::var_os("WWO_P73_SCRATCH").expect("WWO_P73_SCRATCH"));
    let open = |file: &str| std::fs::OpenOptions::new().write(true).create(true)
        .append(day != 1).truncate(day == 1).open(dir.join(file));
    let mut table = open("chart.csv")?;
    let mut reasons = open("chart-stops.csv")?;
    let mut machines = open("chart-machines.jsonl")?;
    let goods = ["wheat","rye","rice","maize","potatoes","pulses","flour","bread","coal","iron_ore","steel","raw_cotton","machinery","railway_equipment"];
    if day == 1 {
        writeln!(table, "day,markets,cash_delta,base_money,balances,cumulative_famine,arrivals,arrival_tonnes,plants,running,stopped,{}", goods.join(","))?;
        writeln!(reasons, "day,reason,plants")?;
    }
    let econ = &world.macro_economy;
    let n = econ.local.len();
    let (cash, auth) = world.ledger.cash_conservation();
    let balances: i128 = world.ledger.cash_accounts().map(|(_,_,v)| i128::from(v)).sum();
    let famine: u64 = econ.local.values().map(|row| row.famine_deaths).sum();
    let mut tonnes = 0.0_f64;
    // The game's latest-day arrivals (including intraday deliveries), not outstanding contracts.
    for lot in econ.last_arrivals() {
        tonnes += econ.freight_mass(&lot.commodity)?.tonnes(lot.units);
    }
    let mut stopped: std::collections::BTreeMap<String,usize> = std::collections::BTreeMap::new();
    let mut plants = 0usize;
    let mut running = 0usize;
    let details = world.stopped_plant_attributions();
    for (plant,_) in world.industrial_plants() {
        plants += 1;
        let key = plant.firm();
        let batches = world.enterprises.industry_daily_batches.get(&key).copied().unwrap_or_default();
        let attribution = details.get(&key);
        if batches > 0 {
            running += 1;
        } else {
            let reason = attribution.map_or_else(|| "Unclassified".to_string(), |s| format!("{:?}",s.reason));
            *stopped.entry(reason).or_default() += 1;
        }
        if plant.recipe == "machine_works" {
            writeln!(machines, "{}", serde_json::json!({
                "day":day, "firm":key, "name":&plant.name, "site":&plant.site_name,
                "district":&plant.district, "polity":&plant.polity, "batches":batches,
                "stop":attribution
            }))?;
        }
    }
    for (reason, count) in &stopped {
        writeln!(reasons,"{day},{reason},{count}")?;
    }
    write!(table,"{day},{n},{},{cash},{balances},{famine},{},{tonnes:.9},{plants},{running},{}", cash - auth, econ.last_arrivals().len(), plants - running)?;
    for id in goods {
        let mean = econ.local.values().map(|m|m.goods[id].unit_price()).sum::<f64>() / n as f64;
        write!(table,",{mean:.9}")?;
    }
    writeln!(table)
}

#[test]
#[ignore="installed 331-market order replay"]
fn ab4_order35() -> io::Result<()> {
    assert!(*crate::diag_ab::QUOTA && *crate::diag_ab::DUTY && *crate::diag_ab::OBS);
    let (_,mut world)=installed()?;
    let mut audit=cash_audit::Audit::default();audit.sample(&world,0);
    for day in 1..=35 {
        advance(&mut world,day,"continuous")?;
        audit.sample(&world,day);
        ab4_chart(&world,day)?;
        crate::diag_ab::flush();
    }
    Ok(())
}

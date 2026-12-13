use crate::{
    formal_bootstrap::{economy_read::MarketCashPools, InitialWorld, WorldBootstrap},
    formal_clock::MINUTES_PER_DAY,
    formal_save::{read_native_slot, write_native_slot},
};
use serde::Serialize;
use serde_json::json;
use std::{collections::BTreeMap, fs, io, time::SystemTime};

const OPENING: &str = "united_states_1900";
const POPULATION: u64 = 1_595_074_246;

fn advance_day(world: &mut InitialWorld, day: i64) -> io::Result<()> {
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY);
    assert_eq!(world.macro_economy().last_settlement_hour(), day * 24);
    Ok(())
}

#[derive(Debug, PartialEq, Serialize)]
struct Day30 {
    pools: MarketCashPools,
    ledger_cash: i128,
    authorized_budget: i128,
    conservation_difference: i128,
    derived_deposits: i128,
    factories: usize,
    operating: usize,
    stopped: usize,
    commercial_banks: usize,
    cotton_cloth_price_centimes: f64,
    cotton_cloth_produced: f64,
    cotton_cloth_inventory: f64,
    cotton_cloth_traded: f64,
}

fn day_30_snapshot(world: &InitialWorld) -> io::Result<Day30> {
    let sample = world.market_debug_snapshot(None)?;
    assert_eq!(sample.day, 30);
    let cash = sample.cash;
    assert_eq!(cash.pools.total(), cash.ledger_cash);
    let factories = world.industrial_plants().count();
    assert_eq!(sample.industry.operating + sample.industry.stopped, factories);
    let cloth = &sample.global["cotton_cloth"];
    Ok(Day30 {
        pools: cash.pools,
        ledger_cash: cash.ledger_cash,
        authorized_budget: cash.authorized_budget,
        conservation_difference: cash.conservation_difference,
        derived_deposits: cash.derived_deposits,
        factories,
        operating: sample.industry.operating,
        stopped: sample.industry.stopped,
        commercial_banks: world.private_credit().banks().count(),
        cotton_cloth_price_centimes: cloth.price_centimes,
        cotton_cloth_produced: cloth.produced,
        cotton_cloth_inventory: cloth.inventory,
        cotton_cloth_traded: cloth.traded,
    })
}

fn run_to_day_30(bootstrap: &WorldBootstrap, reload: bool) -> io::Result<Day30> {
    let mut world = bootstrap.create(OPENING)?;
    for day in 1..=30 {
        advance_day(&mut world, day)?;
        if reload && day == 15 {
            let clock = world.clock();
            let suffix = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
            let slot = std::env::temp_dir().join(format!(
                "wwo-market-day15-{}-{suffix}.json", std::process::id()
            ));
            write_native_slot(&slot, &world)?;
            drop(world);
            let loaded = read_native_slot(&slot, bootstrap);
            fs::remove_file(&slot)?;
            world = loaded?;
            assert_eq!(world.clock(), clock);
        }
    }
    day_30_snapshot(&world)
}

#[test]
fn save_restore_15_plus_15_matches_continuous_30_days() -> io::Result<()> {
    let bootstrap = WorldBootstrap::load()?;
    let continuous = run_to_day_30(&bootstrap, false)?;
    let restored = run_to_day_30(&bootstrap, true)?;
    println!("{}", json!({"continuous_30": continuous, "native_15_plus_15": restored}));
    assert_eq!(continuous.conservation_difference, 0, "continuous day 30");
    assert_eq!(restored.conservation_difference, 0, "restored day 30");
    // Compare typed values directly, including all six centime pools and unrounded F6 quotes.
    assert_eq!(restored, continuous, "day 30 after native save/restore vs continuous");
    Ok(())
}

fn check_market_goods(world: &InitialWorld, day: i64) {
    let economy = world.macro_economy();
    let markets = economy.markets();
    // The economic roster includes every map polity, even those without a playable office.
    let bindings = world.sources().polity_population_bindings();
    assert_eq!(bindings.len(), 151, "day {day} polities");
    assert_eq!(markets.len(), 151, "day {day} domestic markets");
    assert_eq!(economy.local.len(), 230, "day {day} local markets");
    for unit in bindings.values() {
        assert!(markets.contains_key(unit), "day {day} missing market for {unit}");
    }

    let domestic = markets.iter().map(|(unit, market)| (unit, &market.commodities));
    let local = economy.local.iter().map(|(id, node)| (id, &node.goods));
    for (id, goods) in domestic.chain(local) {
        assert_eq!(goods.len(), 67, "day {day} market {id}");
        for (good, row) in goods {
            assert!(economy.commodity_index(good).is_some(), "day {day} {id} unknown {good}");
            // unit_price() floors the quote. Check the stored centimes independently.
            let price = row.unit_price();
            assert!(
                row.price_centimes >= 0 && price.is_finite() && price >= 0.0
                    && row.inventory.is_finite() && row.inventory >= 0.0
                    && row.demanded.is_finite() && row.produced.is_finite()
                    && row.consumed.is_finite() && row.unmet.is_finite()
                    && row.imports.is_finite() && row.exports.is_finite(),
                "day {day} market {id} commodity {good} price={price} state={row:?}"
            );
        }
    }
}

#[test]
fn market_health_invariants_30_days() -> io::Result<()> {
    let mut world = WorldBootstrap::load()?.create(OPENING)?;
    assert_eq!(world.population().global_total(), POPULATION, "opening population");
    let mut population_deviations = BTreeMap::new();
    let mut days_without_banks = Vec::new();
    let mut min_factories = usize::MAX;
    for day in 1..=30 {
        advance_day(&mut world, day)?;
        let (cash, authorized) = world.ledger().cash_conservation();
        assert_eq!(cash - authorized, 0, "day {day} cash={cash} authorized={authorized}");
        check_market_goods(&world, day);
        let factories = world.industrial_plants().count();
        assert!(factories >= 398, "day {day} factories={factories}");
        min_factories = min_factories.min(factories);

        // Retain daily diagnostics independently of the opening and month-end gates.
        let population = world.population().global_total();
        if population != POPULATION {
            population_deviations.insert(day, population);
        }
        if world.private_credit().banks().count() < 1 {
            days_without_banks.push(day);
        }
    }
    let closing = day_30_snapshot(&world)?;
    let card = json!({
        "opening": OPENING,
        "days_checked": world.clock().current_day(),
        "polities": world.sources().polity_population_bindings().len(),
        "local_markets": world.macro_economy().local.len(),
        "goods_per_market": world.macro_economy().markets()[OPENING].commodities.len(),
        "min_factories": min_factories,
        "population_target": POPULATION,
        "population_day_30": world.population().global_total(),
        "population_deviations_by_day": population_deviations,
        "days_without_commercial_banks": days_without_banks,
        "day_30": closing,
    });
    println!("{card:#}");
    // Demographics settle monthly; a one-percent swing in one month is not normal growth.
    let month_end = world.population().global_total();
    assert!(
        month_end.abs_diff(POPULATION) <= POPULATION / 100,
        "unexpected population change: opening={POPULATION}, day 30={month_end}"
    );
    // Commercial banks can first be established during the day-14 credit review.
    assert!(closing.commercial_banks >= 1, "no commercial bank by day 30: {days_without_banks:?}");
    Ok(())
}

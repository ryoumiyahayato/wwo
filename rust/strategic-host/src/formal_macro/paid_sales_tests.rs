use super::*;
use crate::{formal_bootstrap::WorldBootstrap, transport::operations::OperationsState};

struct Books {
    economy: MacroEconomy,
    ledger: Ledger,
    transport: Operations,
    population: BTreeMap<String, u64>,
    clock: GameClock,
    unit: String,
    center: String,
    market: String,
    buyer: String,
}

fn opening_books() -> Books {
    let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
    let saved = world.snapshot();
    let quote = world.quote_stock("machinery", 1).unwrap();
    let unit = world.market_unit_for_person(&world.player).unwrap().to_owned();
    let center = quote.stock_center;
    let market = world.macro_economy().markets[&unit].id.clone();
    let mut economy = MacroEconomy::restore(Arc::clone(&world.macro_economy().inputs),
        world.population().totals(), &saved["markets"], world.clock()).unwrap();
    economy.local = world.macro_economy().local.clone();
    let state: OperationsState = serde_json::from_value(saved["transport"].clone()).unwrap();
    Books {
        economy, ledger: Ledger::restore(&saved["ledger"], true).unwrap(),
        transport: Operations::restore(world.sources(), 0, state).unwrap(),
        population: world.population().totals().iter()
            .filter(|(unit, _)| world.macro_economy().markets.contains_key(*unit))
            .map(|(unit, n)| (unit.clone(), *n)).collect(),
        clock: world.clock(), unit, center, market, buyer: world.player.clone(),
    }
}

fn actual_sale(b: &mut Books, milli: i64, minute: i64, reference: &str) -> i64 {
    let price = b.economy.local[&b.center].goods["machinery"].price_centimes;
    let quote = b.economy.retail_quote(&b.unit, &b.center, "machinery", milli, price).unwrap();
    b.economy.sell_existing_stock(&b.unit, &b.market, quote, price, minute,
        |amount| b.ledger.buy_from_market(&b.buyer, &b.market, reference, amount, minute)).unwrap().0
}

fn idle_settlement(b: &mut Books) {
    // Isolate the lifetime of paid demand. Keep every catalogue process enabled,
    // but assign no shift hours or new household basket in these actual opening
    // markets. No cash or stock is injected. The full-world test below covers
    // real daily consumers, plants, AI and native restore as well.
    let inputs = b.economy.local.iter().map(|(center, node)| (center.clone(), LocalInputs {
        resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
        people: node.residents_served, classes: [1., 0., 0., 0., 0.],
        reserved_household_cash: [0.; 5], hours: 0., basket: BTreeMap::new(),
        technology: Productivity::default(),
    })).collect();
    b.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    b.transport.advance(b.clock.snapshot().total_minutes);
    b.economy.settle(b.clock, &b.population, &BTreeMap::new(), &inputs,
        &mut b.transport, &mut b.ledger).unwrap();
    let (cash, budget) = b.ledger.cash_conservation();
    assert_eq!(cash, budget);
}

#[test]
fn failed_payment_and_invalid_date_leave_stock_cash_and_paid_demand_unchanged() {
    let mut b = opening_books();
    let stock = b.economy.local[&b.center].goods["machinery"].inventory;
    let cash = b.ledger.snapshot();
    let price = b.economy.local[&b.center].goods["machinery"].price_centimes;
    let quote = b.economy.retail_quote(&b.unit, &b.center, "machinery", 1, price).unwrap();
    let failed: io::Result<(i64, ())> = b.economy.sell_existing_stock(
        &b.unit, &b.market, quote, price, 0, |_| Err(invalid("payment rejected")));
    assert!(failed.is_err());
    let called = std::cell::Cell::new(false);
    for minute in [-1, MINUTES_PER_DAY + 1] {
        let quote = b.economy.retail_quote(&b.unit, &b.center, "machinery", 1, price).unwrap();
        assert!(b.economy.sell_existing_stock(&b.unit, &b.market, quote, price, minute,
            |_| { called.set(true); Ok(()) }).is_err());
    }
    assert!(!called.get(), "date validation must precede payment");
    assert_eq!(b.ledger.snapshot(), cash);
    assert_eq!(b.economy.local[&b.center].goods["machinery"].inventory, stock);
    assert!(b.economy.local[&b.center].paid_replenishment.is_empty());
    let paid = actual_sale(&mut b, 1, 0, "paid-sales:real-purchase");
    assert!(paid > 0);
    assert!((b.economy.local[&b.center].goods["machinery"].inventory - (stock - 0.001)).abs() < 1e-10);
    assert_eq!(b.economy.paid_replenishment_order_at(&b.center, "machinery"), 0.001);
    assert_eq!(b.economy.local[&b.center].goods["machinery"].demanded, 0.);
    assert_eq!(b.economy.local[&b.center].goods["machinery"].exports, 0.);
    let (cash, budget) = b.ledger.cash_conservation();
    assert_eq!(cash, budget);
}

#[test]
fn independent_midnight_sales_enter_once_and_observed_orders_never_reenter_production() {
    let mut b = opening_books();
    // A successful automatic-style sale immediately before midnight settlement.
    actual_sale(&mut b, 1, MINUTES_PER_DAY, "paid-sales:before-close");
    idle_settlement(&mut b);
    assert_eq!(b.economy.paid_replenishment_order_at(&b.center, "machinery"), 0.);
    assert_eq!(b.economy.observed_paid_replenishment_order_at(&b.center, "machinery"), 0.001);
    // A different successful sale at the same actual minute, after the close.
    actual_sale(&mut b, 2, MINUTES_PER_DAY, "paid-sales:after-close");
    assert_eq!(b.economy.paid_replenishment_order_at(&b.center, "machinery"), 0.002);
    let state = typed_map(b.economy.persistent_fields(b.clock));
    let locals = serde_json::to_value(&b.economy.local).unwrap();
    let mut restored = MacroEconomy::restore(Arc::clone(&b.economy.inputs),
        &b.population, &state, b.clock).unwrap();
    restored.local = b.economy.local.clone();
    restored.restore_local(serde_json::from_value(locals.clone()).unwrap(),
        CatalogMigration::for_snapshot(&state).unwrap(), MINUTES_PER_DAY).unwrap();
    assert_eq!(serde_json::to_value(&restored.local).unwrap(), locals);
    b.economy = restored;
    idle_settlement(&mut b);
    assert_eq!(b.economy.paid_replenishment_order_at(&b.center, "machinery"), 0.);
    assert_eq!(b.economy.observed_paid_replenishment_order_at(&b.center, "machinery"), 0.002);
    idle_settlement(&mut b);
    assert_eq!(b.economy.observed_paid_replenishment_order_at(&b.center, "machinery"), 0.,
        "an idle closed day clears the observation instead of accumulating historical demand");
    assert!(b.economy.local[&b.center].paid_replenishment.is_empty());
}

#[test]
fn investment_purchase_keeps_its_separate_forecast_without_a_second_sales_order() {
    let mut b = opening_books();
    let (price, paid) = b.economy.credit_purchase(&b.unit, &b.center, "machinery", 1,
        |amount| b.ledger.buy_from_market(&b.buyer, &b.market,
            "paid-sales:investment-path", amount, 0)).unwrap();
    assert!(price > 0 && paid > 0);
    assert!(b.economy.local[&b.center].paid_replenishment.is_empty(),
        "the Investment and relief API must not enter the independent sales bucket");
    // The formal Investment reader supplies this already paid quantity once.
    b.economy.set_paid_investment_orders(BTreeMap::from([
        (b.center.clone(), BTreeMap::from([("machinery".into(), 0.001)]))]));
    assert_eq!(b.economy.paid_replenishment_order_at(&b.center, "machinery"), 0.001);
    idle_settlement(&mut b);
    assert_eq!(b.economy.paid_replenishment_order_at(&b.center, "machinery"), 0.);
    assert_eq!(b.economy.observed_paid_replenishment_order_at(&b.center, "machinery"), 0.001);
    idle_settlement(&mut b);
    assert_eq!(b.economy.observed_paid_replenishment_order_at(&b.center, "machinery"), 0.);
}

#[test]
fn real_named_purchase_survives_native_and_corrupt_or_legacy_sales_state_is_explicit() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("country_fra").unwrap();
    let quote = world.quote_stock("machinery", 1).unwrap();
    let center = quote.stock_center.clone();
    let unit = world.market_unit_for_person(&world.player).unwrap().to_owned();
    let market = world.macro_economy().markets[&unit].id.clone();
    world.buy_local_stock(&market, "machinery", 1, quote.unit_centimes, "paid-sales-native").unwrap();
    let saved = world.snapshot();
    assert_eq!(saved["local_markets"][&center]["paid_replenishment"]["pending"]
        ["quantities_milli"]["machinery"], 1);
    assert!(world.buy_local_stock(&market, "machinery", 1, quote.unit_centimes,
        "paid-sales-native").is_err(), "the real purchase request cannot be paid twice");
    assert_eq!(world.snapshot(), saved);
    let mut resumed = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    for active in [&mut world, &mut resumed] {
        active.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(active.macro_economy().paid_replenishment_order_at(&center, "machinery"), 0.);
        assert_eq!(active.macro_economy().observed_paid_replenishment_order_at(&center, "machinery"), 0.001);
    }
    assert_eq!(world.snapshot(), resumed.snapshot());
    let mut unbounded_observation = world.snapshot();
    unbounded_observation["local_markets"][&center]["paid_replenishment"]
        ["last_settled_orders"] = json!({"machinery": 1e100});
    assert!(bootstrap.restore_native(serde_json::from_value(unbounded_observation).unwrap()).is_err(),
        "a finite but unsupported observation cannot overflow later stock-target calculations");
    // Earlier native slots know no historical sales feedback. Preserve all real
    // cash and inventory; do not infer paid demand from their old transactions.
    let mut legacy = saved.clone();
    for local in legacy["local_markets"].as_object_mut().unwrap().values_mut() {
        local.as_object_mut().unwrap().remove("paid_replenishment");
    }
    let legacy = bootstrap.restore_native(serde_json::from_value(legacy).unwrap()).unwrap();
    assert_eq!(legacy.ledger().snapshot(), saved["ledger"]);
    assert!(legacy.macro_economy().local[&center].paid_replenishment.is_empty());
    for (key, value) in [("first_minute", json!(-1)), ("last_minute", json!(1)),
        ("quantities_milli", json!({"machinery": -1})),
        ("quantities_milli", json!({"unknown_paid_good": 1})),
        ("quantities_milli", json!({"machinery": MAX_AMOUNT + 1}))]
    {
        let mut invalid = saved.clone();
        invalid["local_markets"][&center]["paid_replenishment"]["pending"][key] = value;
        assert!(bootstrap.restore_native(serde_json::from_value(invalid).unwrap()).is_err(), "{key}");
    }
}

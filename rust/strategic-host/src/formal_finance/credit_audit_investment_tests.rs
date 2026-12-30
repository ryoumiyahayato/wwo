use super::private_credit::*;
use crate::formal_bootstrap::WorldBootstrap;
use std::sync::Arc;

#[test]
fn investment_at_capacity_limit_replays_before_and_after_native_restore() {
    capacity_limit_invoice(false);
}

#[test]
fn capped_machine_invoice_replays_at_the_paid_price() {
    capacity_limit_invoice(true);
}

fn capacity_limit_invoice(capped: bool) {
    const BANK: &str = "organization:civic_us_morgan";
    const BORROWER: &str = "organization:fried_krupp";
    const INVESTOR: &str = "person:formal_generated_country_fra_0001";
    let mut bootstrap = WorldBootstrap::load().unwrap();
    // An explicit opening scenario: 999 installed batches and one funded machine.
    Arc::get_mut(&mut bootstrap.enterprise_opening).unwrap().industry
        .get_mut("firm:fried_krupp").unwrap().daily_capacity = 999;
    *bootstrap.residents.get_mut(INVESTOR).unwrap() = 100_000;
    let mut world = bootstrap.create("german_empire").unwrap();
    super::credit_tests::subscribe_opening_bank(&mut world, "capacity_limit_capital", BANK, INVESTOR, 20_000);
    let opening_cash = world.ledger.default_account("firm:fried_krupp").unwrap().cash;
    world.request_enterprise_loan(LoanOrder {
        id: "capacity_limit_loan".into(), lender: BANK.into(), borrower: BORROWER.into(),
        principal: 101, annual_rate_bp: 1_000, period_days: 30, periods: 6,
        purpose: LoanPurpose::Expansion,
    }).unwrap();
    let plant = world.enterprise_opening.industry["firm:fried_krupp"].clone();
    let center = world.credit_center(&plant).unwrap();
    world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("machinery").unwrap().set_price(100.25);
    if capped {
        world.macro_economy.set_crisis_caps(&std::collections::BTreeMap::from([
            ((plant.polity.as_str(), "machinery"), 99),
        ]));
    }
    let inventory = world.macro_economy.local[&center].goods["machinery"].inventory;
    let cash = world.ledger.cash_conservation();
    assert_eq!(world.private_credit().sites[BORROWER].daily_capacity, 999);
    world.invest_enterprise_loan("last_machine", "capacity_limit_loan", "machinery", 1_000).unwrap();
    assert_eq!(world.private_credit().sites[BORROWER].daily_capacity, 1_000);
    let investment = &world.private_credit().investments["last_machine"];
    assert_eq!(investment.unit_price, if capped {99} else {100});
    assert_eq!(investment.unit_price_ticks, if capped {None} else {Some(100_250_000)});
    assert_eq!(investment.amount, if capped {99} else {101});
    assert_eq!(world.ledger.default_account("firm:fried_krupp").unwrap().cash, opening_cash + 101 - investment.amount);
    assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, inventory - 1.);
    assert_eq!(world.ledger.cash_conservation(), cash);
    if capped { world.macro_economy.set_crisis_caps(&std::collections::BTreeMap::new()); }

    for restored in [false, true] {
        if restored {
            world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        }
        let ledger = world.ledger.snapshot();
        let credit = serde_json::to_value(world.private_credit()).unwrap();
        let markets = serde_json::to_value(&world.macro_economy.local).unwrap();
        world.invest_enterprise_loan("last_machine", "capacity_limit_loan", "machinery", 1_000).unwrap();
        let conflict = world.invest_enterprise_loan("last_machine", "capacity_limit_loan", "machinery", 2_000).unwrap_err();
        assert_eq!(conflict.to_string(), "investment ID conflict");
        assert!(world.invest_enterprise_loan("one_machine_too_many", "capacity_limit_loan", "machinery", 1_000).is_err());
        assert_eq!(world.private_credit().sites[BORROWER].daily_capacity, 1_000);
        assert_eq!(world.ledger.snapshot(), ledger, "replay and rejected orders must not move cash");
        assert_eq!(serde_json::to_value(world.private_credit()).unwrap(), credit);
        assert_eq!(serde_json::to_value(&world.macro_economy.local).unwrap(), markets);
        world.validate_private_credit().unwrap();
    }
}

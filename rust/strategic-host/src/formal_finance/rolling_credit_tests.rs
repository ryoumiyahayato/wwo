use super::*;
use super::super::credit_world::reconcile_funded_banks;
use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY, formal_enterprise::EnterpriseOpening};
use std::sync::Arc;

const MILLS: [(&str, &str); 3] = [
    ("firm:amoskeag", "organization:civic_us_morgan"),
    ("firm:horrockses", "organization:civic_uk_rothschild"),
    ("firm:mitsubishi_goshi", "organization:civic_jp_mitsui"),
];

// Restrict production to the named opening plants. Keep real accounts, labor,
// catchments, recipes and fourteen days of opening inputs.
fn fixture(lines: &[(&str, &str)], minimum_cash: i64) -> InitialWorld {
    let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
    let mut opening = EnterpriseOpening::default();
    for &(firm, bank) in lines {
        let plant = world.enterprise_opening.industry[firm].clone();
        let center = world.credit_center(&plant).unwrap();
        assert_eq!(world.organization(bank).unwrap().unit, plant.polity);
        world.register_commercial_bank(bank, BankPolicy { minimum_cash, ..Default::default() }).unwrap();
        let people: Vec<_> = world.named_people().filter(|p| world.ledger.default_account(p)
            .is_some_and(|a| a.available >= 2_000)).take(2).map(str::to_owned).collect();
        assert_eq!(people.len(), 2);
        for (i, person) in people.iter().enumerate() {
            world.subscribe_bank_capital(&format!("equity:{bank}:{i}"), bank, person, 2_000).unwrap();
        }
        for good in plant.inputs.keys() {
            world.macro_economy.set_test_local_inventory(&center, good, 2000.);
        }
        world.macro_economy.set_test_local_inventory(&center, "machinery", 1.);
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        // One indivisible machine at the 20% single-name ceiling.
        node.goods.get_mut("machinery").unwrap().set_price(800.);
        let good = plant.outputs.keys().next().unwrap();
        node.goods.get_mut(good).unwrap().set_price(if good == "cotton_cloth" { 1100. } else { 1300. });
        node.set_test_factory_order(good, 500.);
        opening.industry.insert(firm.into(), plant);
    }
    world.enterprise_opening = Arc::new(opening);
    world
}

fn through(world: &mut InitialWorld, end: i64) {
    for day in world.clock.current_day() + 1..=end {
        world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        let mut inputs = world.local_economic_inputs(&BTreeMap::new());
        world.settle_industrial_plants(world.clock(), &mut inputs).unwrap();
        let before = world.ledger.cash_conservation();
        world.service_private_credit().unwrap();
        assert_eq!(world.ledger.cash_conservation(), before, "credit issued cash on day {day}");
        reconcile_funded_banks(world);
    }
    world.validate_private_credit().unwrap();
}

#[test]
fn two_profitable_weeks_buy_and_run_one_machine_in_each_domestic_market() {
    let mut world = fixture(&MILLS, 100);
    through(&mut world, 7);
    let saved = serde_json::to_value(&world.finance).unwrap();
    world.restore_finance(serde_json::from_value(saved).unwrap()).unwrap();
    through(&mut world, 13);
    assert_eq!(world.private_credit().loans().count(), 0);
    through(&mut world, 14);
    let credit = world.private_credit();
    assert_eq!(credit.loans().count(), 3);
    for (firm, bank) in MILLS {
        let plant = &world.enterprise_opening.industry[firm];
        let org = plant.organization();
        let center = world.credit_center(plant).unwrap();
        let loan = credit.loans().find(|l| l.order.borrower == org).unwrap();
        assert_eq!(loan.order.lender, bank);
        assert_eq!((loan.issued_day, loan.order.purpose, loan.order.principal), (14, LoanPurpose::Expansion, 800), "{firm}");
        let purchase = &credit.investments[&format!("machine:{}", loan.order.id)];
        assert_eq!((purchase.commodity.as_str(), purchase.quantity_milli, purchase.amount), ("machinery", 1000, 800));
        assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, 0.);
        assert_eq!(credit.sites[&org].daily_capacity, plant.daily_capacity + 1);
        assert_eq!(credit.sites[&org].equipment_value, plant.daily_capacity * EQUIPMENT_PER_BATCH + purchase.amount);
        let seller = &world.macro_economy.markets()[&plant.polity].id;
        assert!(world.ledger.has_payment(&format!("private_credit:investment:{}", purchase.id),
            &plant.account(), &format!("account:market_receipts:{seller}"), purchase.amount, "capital_equipment", &purchase.id));
    }
    through(&mut world, 15);
    for (firm, _) in MILLS {
        assert_eq!(world.enterprises.industry_daily_batches[firm], world.enterprise_opening.industry[firm].daily_capacity + 1);
    }
}

#[test]
fn paid_off_mill_can_borrow_again_only_for_consumed_inputs() {
    let mut world = fixture(&MILLS[..1], 100);
    let plant = world.enterprise_opening.industry[MILLS[0].0].clone();
    let center = world.credit_center(&plant).unwrap();
    world.macro_economy.set_test_local_inventory(&center, "machinery", 0.);
    world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("cotton_cloth").unwrap().set_price(920.);
    through(&mut world, 14);
    let loan = world.private_credit().loans().next().unwrap().clone();
    assert_eq!(loan.order.purpose, LoanPurpose::WorkingCapital);
    let org = plant.organization();
    let bought = world.private_credit().investments[&format!("materials:{}", loan.order.id)].clone();
    assert_eq!(world.private_credit().sites[&org].prepaid_materials_milli[&bought.commodity], bought.quantity_milli);
    through(&mut world, 41);
    assert_eq!(world.private_credit().loans().count(), 1);
    assert_eq!(world.private_credit().sites[&org].prepaid_materials_milli[&bought.commodity], 0);
    through(&mut world, 42);
    world.service_private_credit().unwrap();
    let credit = world.private_credit();
    let first = &credit.loans[&loan.order.id];
    assert!(first.closed && first.paid_interest > 0 && first.paid_principal == first.order.principal);
    assert_eq!(credit.loans().count(), 2);
    let second = credit.loans().find(|l| !l.closed).unwrap();
    assert_eq!((second.issued_day, second.order.purpose), (42, LoanPurpose::WorkingCapital));
    assert_eq!(second.order.borrower, org);
    let replacement = &credit.investments[&format!("materials:{}", second.order.id)];
    assert_eq!(credit.sites[&org].prepaid_materials_milli[&replacement.commodity], replacement.quantity_milli);
    assert_eq!(credit.sites[&org].daily_capacity, plant.daily_capacity);
    reconcile_funded_banks(&world);
}

#[test]
fn reserve_blocks_overdraft_without_installing_or_draining_stock() {
    let mut world = fixture(&MILLS[..1], 3_950);
    through(&mut world, 14);
    let (firm, bank) = MILLS[0];
    let plant = &world.enterprise_opening.industry[firm];
    let center = world.credit_center(plant).unwrap();
    let bank = &world.private_credit().banks[bank];
    assert_eq!(world.ledger.default_account(&bank.owner()).unwrap().available, 50);
    assert_eq!(bank.single_borrower_limit(), 800);
    assert_eq!(world.private_credit().loans().count(), 0);
    assert!(world.private_credit().investments.is_empty());
    assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, 1.);
    let order = LoanOrder {
        id: "reserve_shortfall".into(), lender: bank.organization.clone(), borrower: plant.organization(),
        principal: 800, annual_rate_bp: 800, period_days: 7, periods: 4, purpose: LoanPurpose::Expansion,
    };
    let before = world.ledger.snapshot();
    assert!(world.request_enterprise_loan(order).is_err());
    assert!(world.ledger.snapshot() == before);
    assert!(world.private_credit().sites.is_empty());
    reconcile_funded_banks(&world);
}

#[test]
fn a_single_shortage_or_thin_margin_does_not_fast_track_machinery() {
    let mut world = fixture(&MILLS[..2], 100);
    let us = world.credit_center(&world.enterprise_opening.industry[MILLS[0].0]).unwrap();
    let uk = world.credit_center(&world.enterprise_opening.industry[MILLS[1].0]).unwrap();
    world.macro_economy.local.get_mut(&us).unwrap().set_test_factory_order("cotton_cloth", 0.);
    world.macro_economy.local.get_mut(&uk).unwrap().goods.get_mut("cotton_cloth").unwrap().set_price(760.);
    through(&mut world, 7);
    world.macro_economy.local.get_mut(&us).unwrap().set_test_factory_order("cotton_cloth", 500.);
    through(&mut world, 14);
    assert!(world.private_credit().investments.values().all(|i| !i.expansion));
    for center in [us, uk] {
        assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, 1.);
    }
}

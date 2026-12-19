use super::{private_credit::*, *};
use crate::formal_bootstrap::WorldBootstrap;
use std::collections::{BTreeMap, BTreeSet};

const ASSET: &str = "organization:fried_krupp";
const ASSET_FIRM: &str = "firm:fried_krupp";
const OPERATOR: &str = "organization:carnegie_steel";
const OPERATOR_FIRM: &str = "firm:carnegie_steel";
const SUCCESSOR: &str = "organization:vickers_sons_maxim";
const BANK: &str = "organization:civic_us_morgan";
const INVESTOR: &str = "person:formal_generated_country_fra_0001";

fn short_loan(id: &str, borrower: &str) -> LoanOrder {
    LoanOrder { id: id.into(), lender: BANK.into(), borrower: borrower.into(), principal: 100,
        annual_rate_bp: 1_000, period_days: 1, periods: 1, purpose: LoanPurpose::Expansion }
}

fn transfer_from_investor(world: &mut InitialWorld, id: &str, firm: &str, amount: i64) {
    let from = world.ledger.default_account(INVESTOR).unwrap().account_id.to_owned();
    let to = world.ledger.default_account(firm).unwrap().account_id.to_owned();
    world.ledger.transfer(id, &from, &to, amount, world.clock.snapshot().total_minutes,
        "capital_equipment", firm).unwrap();
}

fn spend_operating_cash(world: &mut InitialWorld, id: &str, firm: &str) {
    let balance = world.ledger.default_account(firm).unwrap();
    let (from, cash) = (balance.account_id.to_owned(), balance.available);
    let to = world.ledger.default_account(INVESTOR).unwrap().account_id.to_owned();
    world.ledger.transfer(id, &from, &to, cash, world.clock.snapshot().total_minutes, "goods", firm).unwrap();
}

fn quote_assets(world: &mut InitialWorld, firm: &str, cash: Option<f64>) -> String {
    let plant = world.enterprise_opening.industry[firm].clone();
    let center = world.credit_center(&plant).unwrap();
    let local = world.macro_economy.local.get_mut(&center).unwrap();
    if cash.is_some() { local.producer_cash = 0.; }
    for good in plant.inputs.keys().map(String::as_str).chain(std::iter::once("machinery")) {
        local.goods.get_mut(good).unwrap().set_price(1_000.);
    }
    if let Some(amount) = cash.filter(|amount| *amount > 0.) {
        world.prepay_test_order(firm, &center, "pig_iron", amount as i64);
    }
    center
}

#[test]
fn failed_operator_custody_stops_acquired_plants_and_keeps_their_sales_in_its_estate() {
    let mut bootstrap = WorldBootstrap::load().unwrap();
    *bootstrap.residents.get_mut(INVESTOR).unwrap() = 3_000_000;
    let mut world = bootstrap.create("german_empire").unwrap();
    world.enterprises.stopped.extend(world.enterprise_opening.industry.keys()
        .filter(|id| id.as_str() != ASSET_FIRM).cloned());
    let asset_plant = world.enterprise_opening.industry[ASSET_FIRM].clone();
    let asset_center = quote_assets(&mut world, ASSET_FIRM, None);
    // Back the two opening shifts with a real order before the price shock.
    world.prepay_test_order(ASSET_FIRM, &asset_center, "steel", 1_000_000);
    for good in asset_plant.inputs.keys() {
        world.macro_economy.local.get_mut(&asset_center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
    }
    for good in asset_plant.outputs.keys() {
        let stock = world.macro_economy.local.get_mut(&asset_center).unwrap().goods.get_mut(good).unwrap();
        stock.set_price(10_000.);
        stock.demanded = 1_000_000.;
        world.macro_economy.local.get_mut(&asset_center).unwrap().set_test_factory_order(good, 1_000_000.);
    }
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(world.enterprises.industry_daily_batches[ASSET_FIRM], 2);
    assert_eq!(world.enterprises.industry_staffed_positions[ASSET_FIRM], 2_400);

    world.register_commercial_bank(BANK, BankPolicy::default()).unwrap();
    world.subscribe_bank_capital("operator_chain_capital", BANK, INVESTOR, 20_000).unwrap();
    world.request_enterprise_loan(short_loan("asset_loan", ASSET)).unwrap();
    // Both loans are contracted before the later banking panic freezes new risk.
    // B repays three daily instalments of 10 before its acquisition and default.
    world.enterprises.stopped.remove(OPERATOR_FIRM);
    world.request_enterprise_loan(LoanOrder {
        id: "operator_loan".into(), lender: BANK.into(), borrower: OPERATOR.into(),
        principal: 130, annual_rate_bp: 1_000, period_days: 1, periods: 13,
        purpose: LoanPurpose::Expansion,
    }).unwrap();
    world.enterprises.stopped.insert(OPERATOR_FIRM.into());
    spend_operating_cash(&mut world, "asset_loan_spent", ASSET_FIRM);
    world.enterprises.stopped.insert(ASSET_FIRM.into());
    // A positive margin and fresh orders can reopen an AI stop. Keep both
    // plants below replacement cost for the duration of the default scenario.
    let operator_center = quote_assets(&mut world, OPERATOR_FIRM, None);
    let price_shock = |world: &mut InitialWorld| {
        for center in [&asset_center, &operator_center] {
            for good in asset_plant.outputs.keys() {
                world.macro_economy.local.get_mut(center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
            }
        }
    };
    for (day, paid, remaining) in [(2, 10, 120), (3, 20, 110), (4, 30, 100)] {
        price_shock(&mut world);
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.clock.current_day(), day);
        assert_eq!(world.private_credit().loans["asset_loan"].first_overdue_day, Some(2));
        assert_eq!(world.private_credit().loans["asset_loan"].paid_principal, 0);
        let operator_loan = &world.private_credit().loans["operator_loan"];
        assert_eq!(operator_loan.paid_principal, paid);
        assert_eq!(operator_loan.remaining_principal, remaining);
        assert_eq!(operator_loan.paid_interest, 0);
        assert_eq!(operator_loan.first_overdue_day, None);
        if day < 4 { assert_eq!(world.private_credit().sites[ASSET].status, EnterpriseStatus::Operating); }
    }
    credit_tests::legacy_administration(&mut world,ASSET);
    assert_eq!(world.private_credit().sites[ASSET].status, EnterpriseStatus::Administration);
    assert_eq!(world.private_credit().cases[ASSET].opened_day, 4);
    quote_assets(&mut world, ASSET_FIRM, None);
    transfer_from_investor(&mut world, "operator_purchase_cash", OPERATOR_FIRM, 500_000);
    world.enterprises.stopped.remove(OPERATOR_FIRM);
    world.acquire_insolvent_enterprise(ASSET, OPERATOR).unwrap();
    assert_eq!(world.private_credit().sites[ASSET].staffed_positions, 1_440);
    assert_eq!(world.private_credit().cases[ASSET].workers_released, 960);
    assert_eq!(world.private_credit().loans["asset_loan"].paid_principal, 100);
    let old_case = world.private_credit().cases[ASSET].clone();
    let old_loan = world.private_credit().loans["asset_loan"].clone();

    assert_eq!(world.private_credit().loans["operator_loan"].paid_principal, 30);
    assert_eq!(world.private_credit().loans["operator_loan"].remaining_principal, 100);
    spend_operating_cash(&mut world, "operator_loan_spent", OPERATOR_FIRM);
    world.enterprises.stopped.insert(OPERATOR_FIRM.into());
    world.enterprises.stopped.remove(ASSET_FIRM);
    // A real output-price shock stops sales while leaving the acquired workforce
    // attached to its operator; restore the legacy filing and cascade it.
    for day in [5, 6, 7] {
        price_shock(&mut world);
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.clock.current_day(), day);
        assert_eq!(world.private_credit().loans["operator_loan"].first_overdue_day, Some(5));
        if day < 7 { assert_eq!(world.private_credit().sites[OPERATOR].status, EnterpriseStatus::Operating); }
    }
    assert_eq!(world.clock.current_day(), 7);
    credit_tests::legacy_administration(&mut world,OPERATOR);
    assert_eq!(world.private_credit().sites[OPERATOR].status, EnterpriseStatus::Administration);
    assert_eq!(world.private_credit().cases[OPERATOR].opened_day, 7);
    let held = &world.private_credit().sites[ASSET];
    assert_eq!(held.status, EnterpriseStatus::Liquidating);
    assert_eq!(held.liquidation_estate.as_deref(), Some(OPERATOR));
    assert_eq!((held.daily_capacity, held.employed, held.staffed_positions), (0, 0, 0));
    assert!(world.enterprises.stopped.contains(ASSET_FIRM));
    assert_eq!(world.private_credit().operator_assets[OPERATOR], BTreeSet::from([ASSET.into(), OPERATOR.into()]));
    let estate = &world.private_credit().cases[OPERATOR];
    assert_eq!(estate.controlled_sites, BTreeSet::from([ASSET.into()]));
    assert_eq!((estate.workers_at_filing, estate.workers_released, estate.controlled_workers_released), (1_440, 1_440, 1_440));
    assert_eq!(world.private_credit().cases[ASSET], old_case);
    let batches = world.enterprises.industry_batches.as_ref().unwrap()[ASSET_FIRM];
    let production: Vec<_> = world.private_credit().production.iter()
        .filter(|row| row.organization == ASSET).cloned().collect();
    for good in asset_plant.outputs.keys() {
        let stock = world.macro_economy.local.get_mut(&asset_center).unwrap().goods.get_mut(good).unwrap();
        stock.set_price(10_000.);
        stock.demanded = 1_000_000.;
        world.macro_economy.local.get_mut(&asset_center).unwrap().set_test_factory_order(good, 1_000_000.);
    }
    quote_assets(&mut world, OPERATOR_FIRM, None);
    transfer_from_investor(&mut world, "successor_purchase_cash", "firm:vickers_sons_maxim", 500_000);
    world.enterprises.stopped.remove("firm:vickers_sons_maxim");
    let before = world.snapshot();
    assert!(world.acquire_insolvent_enterprise(OPERATOR, SUCCESSOR).is_err());
    assert_eq!(world.snapshot(), before, "a funded peer cannot buy an estate with unresolved controlled assets");
    world = bootstrap.restore_native(serde_json::from_value(before).unwrap()).unwrap();
    assert_eq!(world.private_credit().sites[ASSET].liquidation_estate.as_deref(), Some(OPERATOR));
    assert_eq!(world.private_credit().operator_assets[OPERATOR], BTreeSet::from([ASSET.into(), OPERATOR.into()]));

    // Restore a self-consistent old-style acquired record, including its capacity
    // and workforce, so rejection must identify the failed operator/custody link.
    let mut invalid = world.snapshot();
    let asset = &mut invalid["finance"]["private_credit"]["sites"][ASSET];
    asset["status"] = serde_json::json!("acquired");
    asset["daily_capacity"] = serde_json::json!(1);
    asset["retained_workers_bp"] = serde_json::json!(6_000);
    asset["staffed_positions"] = serde_json::json!(1_440);
    asset["liquidation_estate"] = serde_json::Value::Null;
    let estate = &mut invalid["finance"]["private_credit"]["cases"][OPERATOR];
    estate["controlled_sites"] = serde_json::json!([]);
    estate["workers_at_filing"] = serde_json::json!(0);
    estate["workers_released"] = serde_json::json!(0);
    estate["controlled_workers_released"] = serde_json::json!(0);
    assert!(bootstrap.restore_native(serde_json::from_value(invalid).unwrap()).is_err());

    world.begin_enterprise_liquidation(OPERATOR).unwrap();
    let operator_center = quote_assets(&mut world, OPERATOR_FIRM, Some(1_000_000.));
    // B has 224 + 56 + 28 material units and two installed machines: at a
    // 1,000 quote its complete asset sale pays the independent expected 217,000.
    assert!(world.liquidate_enterprise_assets(OPERATOR, OPERATOR, 7).unwrap());
    assert_eq!(world.private_credit().cases[OPERATOR].proceeds, 217_000);
    assert_eq!(world.macro_economy.local[&operator_center].producer_cash, 783_000.);
    quote_assets(&mut world, ASSET_FIRM, Some(0.));
    let waiting = world.snapshot();
    {
        // Isolate the finance dispatcher at the next boundary, without a macro
        // settlement replenishing the explicitly empty purchaser pool first.
        let mut blocked = bootstrap.restore_native(serde_json::from_value(waiting.clone()).unwrap()).unwrap();
        blocked.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        blocked.service_private_credit().unwrap();
        assert_eq!(blocked.private_credit().sites[OPERATOR].status, EnterpriseStatus::Liquidating);
        assert!(blocked.private_credit().cases[OPERATOR].resolved_day.is_none());
        assert_eq!(blocked.private_credit().sites[ASSET].status, EnterpriseStatus::Liquidating);
        assert_eq!(blocked.private_credit().cases[OPERATOR].proceeds, 217_000);
        blocked.validate_private_credit().unwrap();
    }
    world = bootstrap.restore_native(serde_json::from_value(waiting).unwrap()).unwrap();

    quote_assets(&mut world, ASSET_FIRM, Some(1_000_000.));
    let operator_cash = world.ledger.default_account(OPERATOR_FIRM).unwrap().cash;
    let asset_cash = world.ledger.default_account(ASSET_FIRM).unwrap().cash;
    assert!(world.liquidate_enterprise_assets(ASSET, OPERATOR, 7).unwrap());
    // A's two real batches used 16 + 4 + 2 units. Its remaining 208 + 52 + 26
    // material units and two machines pay 201,600 entirely to B's estate.
    assert_eq!(world.ledger.default_account(OPERATOR_FIRM).unwrap().cash, operator_cash + 201_600);
    assert_eq!(world.ledger.default_account(ASSET_FIRM).unwrap().cash, asset_cash);
    assert_eq!(world.private_credit().cases[OPERATOR].proceeds, 418_600);
    assert_eq!(world.macro_economy.local[&asset_center].producer_cash, 798_400.);
    let equipment = &world.private_credit().sites[ASSET].equipment_disposals[&7];
    assert_eq!((equipment.quantity_milli, equipment.proceeds), (2_000, 1_400));
    assert_eq!(equipment.estate, OPERATOR);
    let flow = &world.private_credit().flows[&format!("private_credit:equipment:{ASSET}:7")];
    assert_eq!(flow.to, world.ledger.default_account(OPERATOR_FIRM).unwrap().account_id);
    assert_eq!(flow.reference, OPERATOR);
    assert_eq!(world.private_credit().cases[ASSET], old_case);
    assert_eq!(world.private_credit().loans["asset_loan"], old_loan);
    world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(world.private_credit().sites[ASSET].status, EnterpriseStatus::Closed);
    assert_eq!(world.private_credit().sites[OPERATOR].status, EnterpriseStatus::Closed);
    assert_eq!(world.private_credit().cases[OPERATOR].resolved_day, Some(8));
    assert_eq!(world.private_credit().cases[OPERATOR].equity_returned, 0);
    assert_eq!(world.private_credit().cases[OPERATOR].unclaimed_equity, 418_500);
    let escrow = world.ledger.default_account(&format!("firm:estate_equity:{OPERATOR}")).unwrap();
    assert_eq!(escrow.account_id, format!("account:estate_equity:{OPERATOR}"));
    assert_eq!(escrow.cash, 418_500);
    assert_eq!(world.ledger.default_account(OPERATOR_FIRM).unwrap().cash, 0);
    assert_eq!(world.enterprises.industry_batches.as_ref().unwrap()[ASSET_FIRM], batches);
    assert_eq!(world.private_credit().production.iter().filter(|row| row.organization == ASSET)
        .cloned().collect::<Vec<_>>(), production);
    assert_eq!(world.private_credit().cases[ASSET], old_case);
    assert_eq!(world.private_credit().loans["asset_loan"], old_loan);
    world.validate_private_credit().unwrap();
    bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
}

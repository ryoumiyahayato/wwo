use super::*;
use crate::{
    formal_bootstrap::{ai::Batch, finance::private_credit::BankPolicy, WorldBootstrap},
    formal_enterprise::{EnterpriseEquity, EnterpriseOpening},
    formal_ledger::Ledger,
    formal_macro::StopReason,
};
use std::{collections::BTreeMap, sync::Arc};

fn conserved(ledger: &Ledger) {
    let (balances, authorized) = ledger.cash_conservation();
    assert_eq!(balances - authorized, 0);
}

// Keep actual subscribed firms, accounts, catchments and governments. Give
// three continents the same one-batch flour contract to isolate the fiscal rule.
fn supply_fixture(funded: bool) -> (InitialWorld, Vec<(IndustrialPlant, String, SupplyMandate)>) {
    let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
    let continents: BTreeMap<_, _> = world.organizations().filter_map(|o| world.civic_organization(&o.id))
        .map(|o| (o.polity.clone(), o.continent.clone())).collect();
    let mut selected = BTreeMap::new();
    let mut opening = EnterpriseOpening::default();
    let plants: Vec<_> = world.industrial_plants().filter(|(p, _)| p.is_market_opening() && p.polity != "country_fra")
        .map(|(p, _)| p.clone()).collect();
    for plant in plants {
        let Some(continent) = continents.get(&plant.polity) else { continue };
        if selected.contains_key(continent) { continue; }
        let center = world.credit_center(&plant).unwrap();
        let mut fixture = serde_json::to_value(plant).unwrap();
        fixture["recipe"] = "flour_mill".into();
        fixture["inputs"] = serde_json::json!({"wheat": 1000});
        fixture["outputs"] = serde_json::json!({"flour": 1000});
        // One line has already paid for a quarter of the batch's wheat.
        let prepaid = if selected.len() == 2 { 250 } else { 0 };
        fixture["opening_stock_milli"] = serde_json::json!({"wheat": prepaid});
        fixture["workers_per_batch"] = 1.into();
        fixture["daily_capacity"] = 1.into();
        let plant: IndustrialPlant = serde_json::from_value(fixture).unwrap();
        world.macro_economy.set_test_local_inventory(&center, "wheat", 10.);
        world.macro_economy.set_test_local_inventory(&center, "flour", 0.);
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        node.input_orders.insert("flour".into(), 1.);
        node.goods.get_mut("wheat").unwrap().set_price(300.);
        node.goods.get_mut("flour").unwrap().set_price(240.);
        let Some(m) = world.supply_mandate(&plant, &plant.organization(), &center) else { continue };
        let treasury = world.ledger.treasury_account(&m.government).unwrap();
        let account = format!("account:fiscal_fixture_{}", selected.len());
        world.ledger.open_firm(&format!("firm:fiscal_fixture_{}", selected.len()), &account, 1_000_000).unwrap();
        world.ledger.transfer(&format!("fund:{treasury}"), &account, &treasury, 1_000_000, 0, "market_levy", &center).unwrap();
        if !funded {
            let cash = world.ledger.default_account(&m.government).unwrap().available;
            world.ledger.reserve(&format!("hold:{treasury}"), &treasury, cash - 1).unwrap();
        }
        let m = world.supply_mandate(&plant, &plant.organization(), &center).unwrap();
        assert_eq!(m.price, 166.5);
        world.enterprises.set_operating(&plant.firm(), false);
        opening.industry.insert(plant.firm(), plant.clone());
        selected.insert(continent.clone(), (plant, center, m));
        if selected.len() == 3 { break; }
    }
    assert_eq!(selected.len(), 3);
    println!("supply jurisdictions: {:?}", selected.iter().map(|(c, (_, _, m))| (c, &m.government)).collect::<Vec<_>>());
    world.enterprise_opening = Arc::new(opening);
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    (world, selected.into_values().collect())
}

#[test]
fn designated_supply_reopens_at_capped_price_with_exact_treasury_compensation() {
    let (mut world, plants) = supply_fixture(true);
    let before = world.ledger.cash_conservation();
    let balances: Vec<_> = plants.iter().map(|(p, center, m)| (
        world.ledger.default_account(&m.government).unwrap().cash,
        world.ledger.default_account(&p.firm()).unwrap().cash,
        world.macro_economy.local[center].producer_cash,
        world.macro_economy.industrial_wage_bill(p, center, 1, 10_000).round() as i64,
    )).collect();
    let mut inputs = world.local_economic_inputs(&BTreeMap::new());
    world.settle_industrial_plants(world.clock(), &mut inputs).unwrap();
    for ((plant, center, policy), (treasury, cash, till, wage)) in plants.iter().zip(balances) {
        let firm = plant.firm();
        let reference = plant.production_payment_reference(MINUTES_PER_DAY);
        let purchased = 1000 - plant.remaining_material_milli("wheat", 0);
        let loss = 300 * purchased / 1000 + wage - 167;
        let payer = world.ledger.default_account(&policy.government).unwrap();
        assert_eq!(treasury - payer.cash, loss);
        assert!(world.ledger.has_payment(&format!("subsidy:{reference}"), payer.account_id, &plant.account(),
            loss, "production_subsidy", &reference));
        assert_eq!(world.ledger.operating_result(&plant.account(), 1), -i128::from(loss));
        assert_eq!(world.ledger.default_account(&firm).unwrap().cash, cash);
        assert_eq!(world.enterprises.industry_daily_batches[&firm], 1);
        assert!(!world.enterprises.stopped.contains(&firm));
        let node = &world.macro_economy.local[center];
        assert_eq!(node.goods["flour"].unit_price(), policy.price);
        assert_eq!(node.goods["wheat"].inventory, 10. - purchased as f64 / 1000.);
        assert_eq!(node.producer_cash, till + loss as f64);
        assert!(world.ledger.settle_production_subsidy(&policy.government, &plant.account(),
            center, &reference, loss, MINUTES_PER_DAY).is_err());
    }
    assert_eq!(world.ledger.cash_conservation(), before);
    conserved(&world.ledger);
    let restored = Ledger::restore(&world.ledger.snapshot(), true).unwrap();
    assert_eq!(restored.snapshot(), world.ledger.snapshot());
}

#[test]
fn insufficient_unreserved_treasury_suspends_the_entire_shift() {
    let (mut world, plants) = supply_fixture(false);
    let before = world.ledger.snapshot();
    let mut inputs = world.local_economic_inputs(&BTreeMap::new());
    world.settle_industrial_plants(world.clock(), &mut inputs).unwrap();
    for (plant, center, policy) in plants {
        assert!(policy.budget <= 1);
        let firm = plant.firm();
        assert_eq!(world.stopped_plant_attributions()[&firm].reason, StopReason::SubsidySuspended);
        assert!(!world.enterprises.industry_daily_batches.contains_key(&firm));
        let node = &world.macro_economy.local[&center];
        assert_eq!(node.goods["wheat"].inventory, 10.);
        assert_eq!(node.goods["flour"].unit_price(), 240.);
    }
    assert!(world.ledger.snapshot() == before);
    conserved(&world.ledger);
}

const FIRM: &str = "firm:carnegie_steel";
const COMPANY: &str = "organization:carnegie_steel";
const BANK: &str = "organization:civic_us_morgan";

fn loss_fixture(bank_capital: i64) -> InitialWorld {
    let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
    let investor = world.named_people().find(|id| *id != world.player && world.ledger.default_account(id)
        .is_some_and(|a| a.available >= bank_capital.max(200))).unwrap().to_owned();
    world.enterprises.industry_batches.as_mut().unwrap().insert(FIRM.into(), 1);
    world.enterprises.industry_staffed_positions.insert(FIRM.into(), 10);
    let plant = world.enterprise_opening.industry[FIRM].clone();
    if bank_capital > 0 {
        world.register_commercial_bank(BANK, BankPolicy::default()).unwrap();
        world.subscribe_bank_capital("capital", BANK, &investor, bank_capital).unwrap();
        world.request_enterprise_loan(LoanOrder {
            id: "initial".into(), lender: BANK.into(), borrower: COMPANY.into(), principal: 200,
            annual_rate_bp: 800, period_days: 90, periods: 1, purpose: LoanPurpose::WorkingCapital,
        }).unwrap();
    } else {
        let from = world.ledger.default_account(&investor).unwrap().account_id.to_owned();
        world.ledger.transfer("subscription", &from, &plant.account(), 200, 0, "equity_issue", COMPANY).unwrap();
        // Explicit opening register for a historically unnamed proprietor.
        world.enterprises.equity.insert(COMPANY.into(), EnterpriseEquity {
            manager: investor.clone(), shares: BTreeMap::from([(investor, 10_000)]),
        });
    }
    let center = world.credit_center(&plant).unwrap();
    let market = world.macro_economy.markets()[&plant.polity].id.clone();
    world.ledger.ensure_market_seller(&market).unwrap();
    world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("steel").unwrap().set_price(1.);
    for window in 1..=2 {
        world.clock.advance_minutes(REVIEW_DAYS * MINUTES_PER_DAY).unwrap();
        world.ledger.transfer(&format!("expense:{window}"), &plant.account(), &format!("account:market_receipts:{market}"),
            100, world.clock.snapshot().total_minutes, "service_fee", &center).unwrap();
        let before = world.ledger.cash_conservation();
        world.review_industrial_capital(&Batch { plants: vec![COMPANY.into()], ..Default::default() }).unwrap();
        assert_eq!(world.ledger.cash_conservation(), before);
        if window == 1 {
            assert!(!world.private_credit().cases.contains_key(COMPANY));
            assert_eq!(world.ledger.default_account(FIRM).unwrap().cash, 100);
            if bank_capital == 0 {
                assert!(!world.private_credit().sites.contains_key(COMPANY));
                assert!(world.enterprises.stopped.contains(FIRM));
            }
        }
    }
    conserved(&world.ledger);
    world
}

#[test]
fn two_unfunded_losses_release_workers_pay_creditors_and_escrow_residue() {
    // The initial loan already exhausts the lender's 20% single-name limit.
    let mut world = loss_fixture(1_000);
    let site = &world.private_credit().sites[COMPANY];
    assert_eq!(site.status, EnterpriseStatus::Liquidating);
    assert_eq!((site.daily_capacity, site.employed, site.staffed_positions), (0, 0, 0));
    assert!(world.enterprises.stopped.contains(FIRM));
    assert!(!world.enterprises.industry_staffed_positions.contains_key(FIRM));
    assert_eq!(world.private_credit().cases[COMPANY].workers_released, 10);
    let center = world.credit_center(&world.enterprise_opening.industry[FIRM]).unwrap();
    let cash = world.macro_economy.local[&center].producer_cash;
    let bank = world.private_credit().banks[BANK].owner();
    let before = world.ledger.default_account(&bank).unwrap().cash;
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.service_private_credit().unwrap();
    let credit = world.private_credit();
    let case = &credit.cases[COMPANY];
    assert_eq!(credit.sites[COMPANY].status, EnterpriseStatus::Closed);
    assert_eq!(case.resolved_day, Some(57));
    assert_eq!(case.principal_recovered, 200);
    let loan = &credit.loans["initial"];
    assert!(loan.closed && loan.paid_interest > 0 && loan.paid_interest == loan.accrued_interest);
    assert_eq!(world.ledger.default_account(&bank).unwrap().cash - before, 200 + loan.paid_interest);
    assert_eq!(world.macro_economy.local[&center].producer_cash, cash - case.proceeds as f64);
    assert_eq!(case.unclaimed_equity, case.proceeds - 200 - loan.paid_interest);
    assert_eq!(world.ledger.default_account(&format!("firm:estate_equity:{COMPANY}")).unwrap().cash, case.unclaimed_equity);
    assert_eq!(world.ledger.default_account(FIRM).unwrap().cash, 0);
    world.validate_private_credit().unwrap();
    conserved(&world.ledger);
    let settled = world.ledger.snapshot();
    world.service_private_credit().unwrap();
    assert!(settled == world.ledger.snapshot());
}

#[test]
fn available_working_capital_prevents_liquidation() {
    let world = loss_fixture(2_000);
    assert!(world.private_credit().cases.is_empty());
    assert_eq!(world.private_credit().sites[COMPANY].status, EnterpriseStatus::Operating);
    assert_eq!(world.ledger.default_account(FIRM).unwrap().cash, 100);
    let loan = &world.private_credit().loans["working_carnegie_steel_56"];
    assert_eq!(loan.order.purpose, LoanPurpose::WorkingCapital);
    assert_eq!(loan.order.principal, 100);
}

#[test]
fn idle_debt_free_firm_returns_real_proceeds_to_registered_owner() {
    let mut world = loss_fixture(0);
    assert_eq!(world.private_credit().sites[COMPANY].status, EnterpriseStatus::Liquidating);
    assert!(world.private_credit().loans.is_empty());
    world.service_private_credit().unwrap();
    world.validate_private_credit().unwrap();
    let owner = world.enterprise_equity(COMPANY).unwrap().manager.clone();
    let before = world.ledger.default_account(&owner).unwrap().cash;
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.service_private_credit().unwrap();
    let case = &world.private_credit().cases[COMPANY];
    assert_eq!(world.private_credit().sites[COMPANY].status, EnterpriseStatus::Closed);
    assert!(case.proceeds > 0);
    assert_eq!(case.equity_returned, case.proceeds);
    assert_eq!(world.ledger.default_account(&owner).unwrap().cash, before + case.proceeds);
    assert!(world.enterprise_equity(COMPANY).is_none());
    assert_eq!(case.equity_snapshot.as_ref().unwrap()[&owner], 10_000);
    assert_eq!(world.ledger.default_account(FIRM).unwrap().cash, 0);
    conserved(&world.ledger);
}

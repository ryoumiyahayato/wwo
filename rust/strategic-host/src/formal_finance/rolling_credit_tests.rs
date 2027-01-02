use super::*;
use super::super::credit_world::reconcile_funded_banks;
use crate::{formal_bootstrap::WorldBootstrap, formal_enterprise::EnterpriseOpening};
use std::sync::Arc;

const MILLS: [(&str, &str); 3] = [
    ("firm:amoskeag", "organization:civic_us_morgan"),
    ("firm:horrockses", "organization:civic_uk_rothschild"),
    ("firm:mitsubishi_goshi", "organization:civic_jp_mitsui"),
];

#[test]
fn credit_disbursement_cannot_end_another_applicants_project() -> io::Result<()> {
    use crate::formal_bootstrap::allocation::AllocationChange;
    let bootstrap = WorldBootstrap::load()?;
    let mut world = bootstrap.create("united_states_1900")?;
    let (mill, bank) = MILLS[0];
    let item = LoanPurpose::WorkingCapital.portfolio();
    let borrower = world.enterprise_opening.industry[mill].organization();
    let other = world.enterprise_opening.industry["firm:carnegie_steel"].organization();
    world.org_registry.allocation.review_credit(bank, item, 0, BTreeMap::from([(borrower.clone(), (800, 0))]));
    world.apply_player_allocation(bank, AllocationChange::Start(item.into()))?;
    let before = world.ledger.cash_conservation();
    let order = LoanOrder {
        id: "other_credit".into(), lender: bank.into(), borrower: other, principal: 400,
        annual_rate_bp: 800, period_days: 7, periods: 4, purpose: LoanPurpose::WorkingCapital,
    };
    world.request_enterprise_loan(order.clone())?;
    world.request_enterprise_loan(order)?;
    assert_eq!(world.private_credit().loans().count(), 1);
    assert!(world.org_registry.allocation.pending(bank, item));
    assert_eq!(world.ledger.cash_conservation(), before);
    let saved = serde_json::from_value(world.snapshot())?;
    drop(world);
    let world = bootstrap.restore_native(saved)?;
    assert!(world.org_registry.allocation.pending(bank, item));
    assert!(world.allocation_view(bank)?.items.iter()
        .any(|p| p.id == item && p.detail.contains("原批待审 1 户")));
    assert_eq!(world.ledger.cash_conservation(), before);
    Ok(())
}

#[test]
fn different_credit_purposes_do_not_block_one_another() -> io::Result<()> {
    use crate::formal_bootstrap::allocation::AllocationChange;
    let mut world = fixture(&MILLS[..1], None);
    let (firm, bank) = MILLS[0];
    let plant = world.enterprise_opening.industry[firm].shift_stock(Some(&BTreeMap::new()), None);
    let center = world.credit_center(&plant)?;
    let borrower = plant.organization();
    let market = world.macro_economy.local.get_mut(&center).unwrap();
    market.goods.get_mut("cotton_cloth").unwrap().set_price(20_000.);
    market.set_test_factory_order("cotton_cloth", 50.);
    let offer = |w: &InitialWorld| {
        let limit = |purpose| w.bank_approval_room(bank, &borrower, purpose).min(50_000);
        w.macro_economy.first_credit_purchase(&plant, &center, plant.shift_capacity(), 10_000, 0,
            limit(LoanPurpose::Expansion), limit(LoanPurpose::WorkingCapital)).map(|q| q.0)
    };
    let expansion = LoanPurpose::Expansion.portfolio();
    let working = LoanPurpose::WorkingCapital.portfolio();
    world.apply_player_allocation(bank, AllocationChange::Stop(working.into()))?;
    assert_eq!(offer(&world), Some(LoanPurpose::Expansion));
    world.apply_player_allocation(bank, AllocationChange::Stop(expansion.into()))?;
    assert_eq!(offer(&world), None);
    world.apply_player_allocation(bank, AllocationChange::Resume(working.into()))?;
    assert_eq!(offer(&world), Some(LoanPurpose::WorkingCapital));
    assert_eq!(world.private_credit().loans().count(), 0);
    Ok(())
}

#[test]
fn weekly_input_credit_uses_the_executable_capped_ask() -> io::Result<()> {
    let mut w = fixture(&MILLS[..1], None);
    let firm = MILLS[0].0;
    let base = &w.enterprise_opening.industry[firm];
    // Cotton is covered, one real coal lot is on the shelf. The only question
    // here is how much an already underwritten working-capital limit can buy.
    let paid = base.inputs.iter().filter(|(id, _)| id.as_str() != "coal")
        .map(|(id, &qty)| (id.clone(), 7 * qty)).collect();
    let plant = base.shift_stock(Some(&paid), None);
    let center = w.credit_center(&plant)?;
    let qty = plant.inputs["coal"];
    assert!(qty > 0);
    w.macro_economy.set_test_local_inventory(&center, "coal", qty as f64 / 1000.);
    let shelf = &mut w.macro_economy.local.get_mut(&center).unwrap().goods;
    shelf.get_mut("coal").unwrap().set_price(2000.);
    shelf.get_mut("cotton_cloth").unwrap().set_price(100_000.);
    let offer = |world: &InitialWorld, limit| world.macro_economy
        .first_credit_purchase(&plant, &center, 1, 10_000, 0, 0, limit);
    assert!(offer(&w, qty).is_none(), "uncapped lot exceeds the limit");
    w.macro_economy.set_crisis_caps(&BTreeMap::from([((plant.polity.as_str(), "coal"), 1000)]));
    assert_eq!(w.macro_economy.credit_spot_quote(&plant.polity, &center, "coal", qty)?.1, qty);
    assert_eq!(offer(&w, qty), Some((LoanPurpose::WorkingCapital, "coal".into(), qty, qty)));
    assert!(offer(&w, qty - 1).is_none(), "even one centime short cannot buy a whole batch");
    assert_eq!(w.private_credit().loans().count(), 0, "a quote is not a loan");
    Ok(())
}

// Restrict production to the named opening plants. Keep real accounts, labor,
// catchments, recipes and fourteen days of opening inputs.
fn fixture(lines: &[(&str, &str)], cash_ceiling: Option<i64>) -> InitialWorld {
    let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
    let mut opening = EnterpriseOpening::default();
    for &(firm, bank) in lines {
        let plant = world.enterprise_opening.industry[firm].clone();
        let center = world.credit_center(&plant).unwrap();
        assert_eq!(world.organization(bank).unwrap().unit, plant.polity);
        let lender = &world.private_credit().banks[bank];
        assert!(lender.capital_paid > 0 && lender.single_borrower_limit() >= 800);
        if let Some(available) = cash_ceiling {
            let reserve = lender.balance(&world.ledger).unwrap().cash - available;
            assert!(reserve > lender.required_reserve());
            world.finance.private_credit.banks.get_mut(bank).unwrap().policy.minimum_cash = reserve;
            world.finance.private_credit.update_reserve(&mut world.ledger, bank).unwrap();
        }
        for good in plant.inputs.keys() {
            world.macro_economy.set_test_local_inventory(&center, good, 2000.);
        }
        world.macro_economy.set_test_local_inventory(&center, "machinery", 1.);
        let good = plant.outputs.keys().next().unwrap();
        world.macro_economy.set_test_local_inventory(&center, good, 0.);
        world.prepay_test_order(firm, &center, good, 1_000_000);
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        // One indivisible machine. Use the actual paid capital as the exposure base.
        node.goods.get_mut("machinery").unwrap().set_price(800.);
        node.goods.get_mut(good).unwrap().set_price(if good == "cotton_cloth" { 1100. } else { 1300. });
        node.set_test_factory_order(good, 500.);
        opening.industry.insert(firm.into(), plant);
    }
    world.enterprise_opening = Arc::new(opening);
    world
}

fn through(world: &mut InitialWorld, end: i64) {
    for day in world.clock.current_day() + 1..=end {
        world.clock.advance_minutes(crate::formal_clock::MINUTES_PER_DAY).unwrap();
        let mut inputs = world.local_economic_inputs(&BTreeMap::new());
        world.settle_industrial_plants(world.clock(), &mut inputs).unwrap();
        if day % WEEK == 0 {
            // A cash-rich mill finances equipment itself. Move surplus above
            // the four-week payroll/input reserve to its distribution account
            // so these cases exercise new credit on actual paid shifts.
            for (firm, plant) in &world.enterprise_opening.industry {
                let signal = world.industrial_opportunity(plant, &world.dynamic_crises.industry_effects(day)).unwrap();
                let account = plant.account();
                let available = world.ledger.default_account(firm).unwrap().available;
                let margin = world.ledger.operating_result(&account, day - WEEK + 1);
                let shift = world.enterprises.industry_daily_batches.get(firm).copied().unwrap_or(0);
                eprintln!("credit day={day} {firm} {shift}/{} cash={available} earnings={margin} reserve={} margin={} feasible={}",
                    plant.shift_capacity(), signal.working_reserve, signal.margin, signal.feasible);
                let surplus = available - signal.working_reserve.max(800);
                if surplus > 0 {
                    let to = world.ledger.default_account("person:formal_generated_country_fra_0001").unwrap().account_id.to_owned();
                    world.ledger.transfer(&format!("case:distribution:{firm}:{day}"), &account, &to, surplus,
                        world.clock.snapshot().total_minutes, "capital_equipment", firm).unwrap();
                }
            }
        }
        let before = world.ledger.cash_conservation();
        world.service_private_credit().unwrap();
        assert_eq!(world.ledger.cash_conservation(), before, "credit issued cash on day {day}");
        reconcile_funded_banks(world);
    }
    world.validate_private_credit().unwrap();
}

#[test]
fn two_profitable_weeks_buy_and_run_one_machine_in_each_domestic_market() {
    let mut world = fixture(&MILLS, None);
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
        let plant = &world.enterprise_opening.industry[firm];
        assert_eq!(world.enterprises.industry_daily_batches[firm], (plant.daily_capacity + 1) * plant.shifts_per_line());
    }
}

#[test]
fn paid_off_mill_can_borrow_again_only_for_consumed_inputs() {
    let mut world = fixture(&MILLS[..1], None);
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
    let mut world = fixture(&MILLS[..1], Some(50));
    through(&mut world, 14);
    let (firm, bank) = MILLS[0];
    let plant = &world.enterprise_opening.industry[firm];
    let center = world.credit_center(plant).unwrap();
    let bank = &world.private_credit().banks[bank];
    assert_eq!(bank.balance(&world.ledger).unwrap().available, 50);
    assert!(bank.single_borrower_limit() >= 800);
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
    let mut world = fixture(&MILLS[..2], None);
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

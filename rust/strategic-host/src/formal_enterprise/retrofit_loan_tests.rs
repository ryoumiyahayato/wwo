use super::*;
use crate::formal_bootstrap::finance::{
    private_credit::BankPolicy,
    retrofit_loan::{PERIODS, PERIOD_DAYS},
};

const BANK: &str = "organization:civic_us_morgan";

fn fixture(extra: i64, tight: bool) -> io::Result<(WorldBootstrap, InitialWorld, i64)> {
    let (b, mut w) = funded_by(100_000_000)?;
    squeeze(&mut w, FARM)?;
    let plant = w.enterprises.lines[FARM].plant.clone();
    let center = w
        .credit_center(&plant)
        .unwrap_or_else(|_| w.macro_economy.markets()[&plant.polity].id.clone());
    let lines = plant.daily_capacity as u32;
    let options = catalog().site_options(&plant.recipe, lines, plant.batch_scale());
    let target = options.method("farm_wheat.reaper")?;
    let active = options.method("farm_wheat")?;
    let payroll = active
        .daily_account(&LocalTerms {
            unit_centimes: &|_| Some(1),
            hourly_wage_milli: &w.macro_economy.pm_wages(&center, &plant.recipe, 10000),
            available_electricity_milli: 0,
        })?
        .payroll_milli;
    let week = ((payroll * 7 + 999) / 1000) as i64;
    let price = (week * 3000) as f64 / f64::from(target.equipment_milli["machinery"]);
    for node in w.macro_economy.local.values_mut() {
        node.goods.get_mut("machinery").unwrap().set_price(price);
    }
    let kit = w
        .quote_kit(&plant, &center, target, lines, FARM, MAX_AMOUNT)?
        .unwrap();
    let principal = kit.total * 7 / 10;
    let capital = principal * 6;
    assert!(principal > week);
    crate::formal_bootstrap::finance::credit_tests::subscribe_opening_bank(
        &mut w, "retrofit-test", BANK, INVESTOR, capital);
    if tight {
        // An isolated liquidity constraint. Keep every opening subscription
        // on its bank's books. Other banks keep all their cash in reserve,
        // Morgan has exactly one centime less than the requested advance.
        let names: Vec<_> = w.private_credit().banks.keys().cloned().collect();
        assert!(names.len() > 1);
        for id in names {
            let cash = lender_cash(&w, &id);
            let available = if id == BANK { principal - 1 } else { 0 };
            let bank = w.finance.private_credit.banks.get_mut(&id).unwrap();
            let paid = bank.capital_paid;
            assert!(paid > 0 && cash > available);
            bank.policy.minimum_cash = cash - available;
            w.finance.private_credit.update_reserve(&mut w.ledger, &id)?;
            assert_eq!(w.private_credit().banks[&id].capital_paid, paid);
            let balance = w.ledger.default_account(&id).unwrap();
            assert_eq!(balance.account_id, w.private_credit().banks[&id].account);
            assert_eq!((balance.cash, balance.available), (cash, available));
        }
    }
    let needed = week + i64::from(target.retrofit_centimes) + kit.total - principal + extra;
    let diff = w.ledger.default_account(FARM).unwrap().available - needed;
    let person = w
        .ledger
        .default_account(INVESTOR)
        .unwrap()
        .account_id
        .to_owned();
    let account = plant.account();
    if diff != 0 {
        let (from, to) = if diff > 0 {
            (&account, &person)
        } else {
            (&person, &account)
        };
        w.ledger
            .transfer("adjust", from, to, diff.abs(), 0, "asset_trade", FARM)?;
    }
    Ok((b, w, kit.total))
}

fn order(w: &mut InitialWorld) -> io::Result<()> {
    let mut line = w.enterprises.lines.remove(FARM).unwrap();
    w.review_method(FARM, &mut line, &BTreeMap::new())?;
    w.enterprises.lines.insert(FARM.into(), line);
    Ok(())
}

fn new_advances(w: &InitialWorld, lender: &str, day: i64) -> i64 {
    // An unrelated processor can borrow the released cash on auction day.
    // Reconcile each new advance against both parties and the ledger receipt.
    let mut issued = 0;
    for other in w.private_credit().retrofit_loans()
        .filter(|l| l.lender == lender && l.issued_day == day)
    {
        let id = format!("private_credit:issue:{}", other.kit);
        let payer = w.enterprises.lines[&other.firm].plant.account();
        let bank = &w.private_credit().banks[lender].account;
        assert!(w.ledger.has_payment(&id, bank, &payer, other.principal, "loan_issue", &other.kit));
        assert_eq!(w.ledger.payment_minute(&id), Some(day * MINUTES_PER_DAY));
        issued += other.principal;
    }
    issued
}

fn bank_cash(w: &InitialWorld) -> i64 {
    w.ledger
        .default_account(&w.private_credit().banks[BANK].owner())
        .unwrap()
        .cash
}

fn reject(extra: i64, tight: bool) -> io::Result<()> {
    let (_, mut w, _) = fixture(extra, tight)?;
    let bank = bank_cash(&w);
    let own = w.ledger.default_account(FARM).unwrap().cash;
    order(&mut w)?;
    assert_eq!(bank_cash(&w), bank);
    assert_eq!(w.ledger.default_account(FARM).unwrap().cash, own);
    assert_eq!(w.retrofit_counts().0, 0);
    assert_eq!(w.private_credit().retrofit_loans().count(), 0);
    Ok(())
}

#[test]
fn reserve_short_by_one() -> io::Result<()> {
    reject(0, true)
}

#[test]
fn down_payment_short_by_one() -> io::Result<()> {
    reject(-1, false)
}

#[test]
fn secured_retrofit_pays_real_invoice_preserves_payroll_and_reloads() -> io::Result<()> {
    let (b, mut w, bill) = fixture(-1, false)?;
    let plant = w.enterprises.lines[FARM].plant.clone();
    let center = w.credit_center(&plant)
        .unwrap_or_else(|_| w.macro_economy.markets()[&plant.polity].id.clone());
    let lines = plant.daily_capacity as u32;
    let options = catalog().site_options(&plant.recipe, lines, plant.batch_scale());
    let target = options.method("farm_wheat.reaper")?;
    let kit = w.quote_kit(&plant, &center, target, lines, FARM, MAX_AMOUNT)?.unwrap();
    assert_eq!(kit.total, bill);
    assert!(w.retrofit_equipment_pledge(&plant, kit.machinery_purchase()).is_none());
    // Establish prior successful operation for the underwriting branch,
    // then restore the test's original production history before saving.
    let prior = w.enterprises.industry_batches.clone();
    w.enterprises.industry_batches.get_or_insert_with(BTreeMap::new).insert(FARM.to_owned(), 1);
    let pledge = w.retrofit_equipment_pledge(&plant, kit.machinery_purchase()).unwrap();
    let equity = bill - bill * 7 / 10 - 1;
    let offer = w.retrofit_offer(&plant).unwrap();
    assert!(offer.contract(&plant, kit.key(), 0, bill, equity).is_none());
    assert!(offer.equipment_contract(&plant, kit.key(), 0, bill, equity,
        pledge.clone(), 0, 0).is_none());
    assert!(offer.equipment_contract(&plant, kit.key(), 0, bill, equity,
        pledge.clone(), 1_000_000_000, PERIOD_DAYS).is_none());
    let loans = offer.equipment_contract(&plant, kit.key(), 0, bill, equity,
        pledge, 1_000_000_000, 0).unwrap();
    let terms: Vec<_> = loans.iter().collect();
    assert!(w.retrofit_contract_principal_valid(&terms, Some(kit.machinery_purchase())));
    assert!(!w.retrofit_contract_principal_valid(&terms, Some(kit.machinery_purchase() - 1)));
    let before = w.ledger.cash_conservation();
    let lender = bank_cash(&w);
    let borrower = w.ledger.default_account(FARM).unwrap().cash;
    w.checkout_kit(kit, &plant.account(), Some(loans))?;
    assert_eq!(w.ledger.cash_conservation(), before);
    assert_eq!(lender - bank_cash(&w), bill - equity);
    assert_eq!(borrower - w.ledger.default_account(FARM).unwrap().cash, equity);
    assert_eq!(w.retrofit_counts(), (1, 0, 0, 0));
    w.enterprises.industry_batches = prior;
    w.check_492_reload(&b)
}

#[test]
fn secured_retrofit_quote_respects_whole_trip_arrival() -> io::Result<()> {
    let (_, mut w) = funded()?;
    let plant = w.enterprises.lines[FARM].plant.clone();
    let center = w.credit_center(&plant)
        .unwrap_or_else(|_| w.macro_economy.markets()[&plant.polity].id.clone());
    let lines = plant.daily_capacity as u32;
    let options = catalog().site_options(&plant.recipe, lines, plant.batch_scale());
    let target = options.method("farm_wheat.reaper")?;
    let budget = w.ledger.default_account(FARM).unwrap().available;
    let first = w.quote_kit(&plant, &center, target, lines, FARM, budget)?.unwrap();
    let source = first.test_shipments_for("machinery").next().unwrap().0.to_owned();
    for other in w.macro_economy.local.keys().cloned().collect::<Vec<_>>() {
        if other != source {
            w.macro_economy.set_test_local_inventory(&other, "machinery", 0.0005);
        }
    }
    let stock = w.macro_economy.local[&source].goods["machinery"].inventory;
    let cash = w.ledger.cash_conservation();
    let selected = w.quote_kit(&plant, &center, target, lines, FARM, budget)?.unwrap();
    assert!(selected.arrival > 0);
    assert!(w.quote_kit_arriving_by(&plant, &center, target, lines, FARM,
        budget, selected.arrival - 1)?.is_none());
    let on_time = w.quote_kit_arriving_by(&plant, &center, target, lines, FARM,
        budget, selected.arrival)?.unwrap();
    assert_eq!((on_time.arrival, on_time.total), (selected.arrival, selected.total));
    assert_eq!(stock, w.macro_economy.local[&source].goods["machinery"].inventory);
    assert_eq!(cash, w.ledger.cash_conservation());
    assert!(w.pending_kit(&plant.organization()).is_none());
    Ok(())
}

#[test]
fn full_cash_never_borrows() -> io::Result<()> {
    let (_, mut w, _) = fixture(10_000_000, false)?;
    order(&mut w)?;
    assert_eq!(w.retrofit_counts().0, 1);
    assert_eq!(w.private_credit().retrofit_loans().count(), 0);
    Ok(())
}

#[test]
fn funded_delivery_switch_and_native_reload() -> io::Result<()> {
    let (b, mut w, bill) = fixture(0, false)?;
    let bank = bank_cash(&w);
    let money = w.ledger.cash_conservation();
    let own = w.ledger.default_account(FARM).unwrap().cash;
    order(&mut w)?;
    let principal = bill * 7 / 10;
    assert_eq!(bank - bank_cash(&w), principal);
    assert_eq!(
        own - w.ledger.default_account(FARM).unwrap().cash,
        bill - principal
    );
    assert_eq!(w.ledger.cash_conservation(), money);
    assert_eq!(w.retrofit_counts(), (1, 0, 0, 0));
    w.check_492_reload(&b)?;
    // Leave enough operating cash for the first coupon even if the
    // receiving plant has not sold its first upgraded batch.
    let from = w
        .ledger
        .default_account(INVESTOR)
        .unwrap()
        .account_id
        .to_owned();
    let to = w
        .ledger
        .default_account(FARM)
        .unwrap()
        .account_id
        .to_owned();
    w.ledger
        .transfer("opening-sale", &from, &to, bill, 0, "purchase", FARM)?;
    for _ in 0..31 {
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    }
    assert_eq!(
        w.production_method(FARM).unwrap().operating_id(),
        Some("farm_wheat.reaper")
    );
    let loan = w.private_credit().retrofit_loans().next().unwrap();
    assert!(loan.paid_principal > 0 && loan.paid_interest > 0);
    w.check_492_reload(&b)
}

#[test]
fn annuity_debits_and_returns_principal_and_interest() -> io::Result<()> {
    let (_, mut w, _) = fixture(0, false)?;
    let bank = bank_cash(&w);
    order(&mut w)?;
    let loan = w.private_credit().retrofit_loans().next().unwrap().clone();
    let from = w
        .ledger
        .default_account(INVESTOR)
        .unwrap()
        .account_id
        .to_owned();
    let to = w
        .ledger
        .default_account(FARM)
        .unwrap()
        .account_id
        .to_owned();
    w.ledger.transfer(
        "operating-income",
        &from,
        &to,
        loan.total_due,
        0,
        "purchase",
        FARM,
    )?;
    let money = w.ledger.cash_conservation();
    for n in 1..=PERIODS {
        w.clock.advance_minutes(PERIOD_DAYS * MINUTES_PER_DAY)?;
        let before = bank_cash(&w);
        w.service_retrofits()?;
        w.service_retrofits()?;
        let received = bank_cash(&w) - before;
        assert!((received * PERIODS - loan.total_due).abs() < PERIODS);
        let current = &w.private_credit().retrofits[&loan.kit];
        assert!(current.first_overdue_day.is_none());
        assert_eq!(
            current.paid_principal + current.paid_interest,
            loan.total_due * n / PERIODS
        );
        assert_eq!(w.ledger.cash_conservation(), money);
    }
    let closed = &w.private_credit().retrofits[&loan.kit];
    assert_eq!(closed.remaining_principal(), 0);
    assert!(closed.paid_interest > 0);
    assert_eq!(bank_cash(&w), bank + closed.paid_interest);
    w.validate_retrofits()
}

#[test]
fn opening_cross_border_retrofit_repays_the_actual_lender() -> io::Result<()> {
    // Leave the opening banks, capital and approval terms untouched. Use
    // the cross-border offer actually selected for one of the two plants.
    let (b, mut w) = funded()?;
    for (firm, method) in [(MINE, "coal_mine.electric"), (FARM, "farm_wheat.reaper")] {
        let plant = w.enterprises.lines[firm].plant.clone();
        let center = w.credit_center(&plant)
            .unwrap_or_else(|_| w.macro_economy.markets()[&plant.polity].id.clone());
        let lines = plant.daily_capacity as u32;
        let options = catalog().site_options(&plant.recipe, lines, plant.batch_scale());
        let target = options.method(method)?;
        let cash = w.ledger.default_account(firm).unwrap().available;
        let Some(kit) = w.quote_kit(&plant, &center, target, lines, firm, cash)? else { continue };
        let Some(terms) = w.retrofit_offer(&plant).and_then(|offer|
            offer.contract(&plant, kit.key(), 0, kit.total, cash)) else { continue };
        if terms.len() != 1 || w.organization(&terms[0].lender).unwrap().unit == plant.polity { continue; }
        let loan = terms[0].clone();
        let bank = lender_cash(&w, &loan.lender);
        let invoice = kit.total;
        let money = w.ledger.cash_conservation();
        w.checkout_kit(kit, &plant.account(), Some(terms))?;
        assert_eq!(bank - lender_cash(&w, &loan.lender), loan.principal);
        assert_eq!(cash - w.ledger.default_account(firm).unwrap().available, invoice - loan.principal);
        assert_eq!(new_advances(&w, &loan.lender, 0), loan.principal);
        w.check_492_reload(&b)?;
        let investor = w.ledger.default_account(INVESTOR).unwrap().account_id.to_owned();
        w.ledger.transfer("foreign-order", &investor, &plant.account(), loan.total_due, 0, "purchase", firm)?;
        for _ in 0..PERIODS {
            w.clock.advance_minutes(PERIOD_DAYS * MINUTES_PER_DAY)?;
            let day = w.clock.current_day();
            let (principal, interest) = w.private_credit().retrofits[&loan.kit].due(day);
            let prior = lender_cash(&w, &loan.lender);
            let payer = w.ledger.default_account(firm).unwrap().cash;
            w.service_retrofits()?;
            w.service_retrofits()?;
            assert_eq!(lender_cash(&w, &loan.lender) - prior, principal + interest);
            assert_eq!(payer - w.ledger.default_account(firm).unwrap().cash, principal + interest);
            assert_eq!(w.ledger.cash_conservation(), money);
        }
        let closed = &w.private_credit().retrofits[&loan.kit];
        assert_eq!(closed.remaining_principal(), 0);
        assert!(closed.paid_interest > 0);
        assert_eq!(lender_cash(&w, &loan.lender), bank + closed.paid_interest);
        return w.validate_retrofits();
    }
    panic!("no funded cross-border offer for the opening farm or mine");
}

#[test]
fn consecutive_arrears_freeze_only_the_unpaid_claim() -> io::Result<()> {
    let (_, mut w, _) = fixture(0, false)?;
    order(&mut w)?;
    let loan = w.private_credit().retrofit_loans().next().unwrap().clone();
    let account = w.ledger.default_account(FARM).unwrap();
    let from = account.account_id.to_owned();
    let to = w
        .ledger
        .default_account(INVESTOR)
        .unwrap()
        .account_id
        .to_owned();
    let amount = account.available - 1;
    w.ledger
        .transfer("cost", &from, &to, amount, 0, "purchase", FARM)?;
    for n in 1..=3 {
        w.clock.advance_minutes(PERIOD_DAYS * MINUTES_PER_DAY)?;
        w.service_retrofits()?;
        assert_eq!(
            w.private_credit().retrofit_default_claims().count(),
            usize::from(n == 3)
        );
    }
    let claim = w.private_credit().retrofit_default_claims().next().unwrap();
    assert_eq!(claim.loan.first_overdue_day, Some(30));
    assert_eq!(claim.loan.default_day, Some(90));
    assert_eq!(claim.principal, loan.principal);
    assert_eq!(claim.unpaid_interest, loan.due(90).1 - 1);
    // The receiver still sees the unpaid capital and interest. A guarantee
    // may only fund items the original payer can actually settle today.
    let frozen = i128::from(claim.principal) + i128::from(claim.unpaid_interest);
    assert_eq!(w.factory_invoice_dues(90).get(&loan.borrower), Some(&frozen));
    assert!(!w.factory_current_dues(90).contains_key(&loan.borrower));
    assert!(w.retrofit_offer(&w.enterprises.lines[FARM].plant).is_none());
    assert_eq!(w.private_credit().bankruptcies().count(), 0);
    w.validate_retrofits()?;
    let balance = bank_cash(&w);
    w.ledger.transfer(
        "recovery",
        &to,
        &from,
        loan.total_due,
        90 * MINUTES_PER_DAY,
        "purchase",
        FARM,
    )?;
    w.clock.advance_minutes(PERIOD_DAYS * MINUTES_PER_DAY)?;
    w.service_retrofits()?;
    assert_eq!(bank_cash(&w), balance);
    assert_eq!(w.private_credit().retrofit_default_claims().count(), 1);
    assert_eq!(w.factory_invoice_dues(120).get(&loan.borrower), Some(&frozen));
    assert!(!w.factory_current_dues(120).contains_key(&loan.borrower));
    Ok(())
}

#[test]
fn rejected_kit_rolls_back_the_bank_advance() -> io::Result<()> {
    let (_, mut w, _) = fixture(0, false)?;
    let plant = &w.enterprises.lines[FARM].plant;
    let key = format!(
        "pm-order:0|{FARM}|farm_wheat.reaper|{}",
        plant.daily_capacity
    );
    w.ledger.batch_payment(&key, &[], 0, &BTreeMap::new())?;
    let bank = bank_cash(&w);
    let own = w.ledger.default_account(FARM).unwrap().cash;
    assert!(order(&mut w).is_err());
    assert_eq!(bank_cash(&w), bank);
    assert_eq!(w.ledger.default_account(FARM).unwrap().cash, own);
    assert_eq!(w.retrofit_counts().0, 0);
    assert!(!w
        .ledger
        .has_payment_batch(&format!("retrofit-funding:{key}")));
    w.validate_private_credit()
}

#[test]
fn nonpositive_gain_never_borrows() -> io::Result<()> {
    let (_, mut w, _) = fixture(0, false)?;
    let plant = &w.enterprises.lines[FARM].plant;
    let center = w
        .credit_center(plant)
        .unwrap_or_else(|_| w.macro_economy.markets()[&plant.polity].id.clone());
    w.macro_economy
        .local
        .get_mut(&center)
        .unwrap()
        .goods
        .get_mut("wheat")
        .unwrap()
        .set_price(1.);
    order(&mut w)?;
    assert_eq!(w.retrofit_counts().0, 0);
    assert_eq!(w.private_credit().retrofit_loans().count(), 0);
    Ok(())
}

#[test]
fn curing_a_late_coupon_resets_the_default_clock() -> io::Result<()> {
    let (_, mut w, _) = fixture(0, false)?;
    order(&mut w)?;
    let loan = w.private_credit().retrofit_loans().next().unwrap().clone();
    let cash = w.ledger.default_account(FARM).unwrap();
    let amount = cash.available;
    let account = cash.account_id.to_owned();
    w.ledger.reserve("operating-expense", &account, amount)?;
    w.clock.advance_minutes(30 * MINUTES_PER_DAY)?;
    w.service_retrofits()?;
    assert_eq!(
        w.private_credit().retrofits[&loan.kit].first_overdue_day,
        Some(30)
    );
    w.ledger.release("operating-expense", amount)?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.service_retrofits()?;
    let cured = &w.private_credit().retrofits[&loan.kit];
    assert_eq!(cured.first_overdue_day, None);
    assert_eq!(cured.due(31), (0, 0));
    Ok(())
}

// A morning expense alone cannot keep the farm in arrears. Its shift
// settles before debt service. Model a competing harvest at the first
// instalment. A year's local demand on the shelf crowds out new farm orders
// even when wages fall. Leave all later prices and withdrawals to the market.
fn competing_harvest(w: &mut InitialWorld) -> io::Result<()> {
    let center = w.credit_center(&w.enterprises.lines[FARM].plant)?;
    let market = &w.macro_economy.local[&center];
    let stock = market.goods["wheat"].inventory + 365. * market.funded_daily_orders("wheat");
    w.macro_economy.set_test_local_inventory(&center, "wheat", stock);
    Ok(())
}

#[test]
fn joint_retrofit_default_auction_recovery() -> io::Result<()> {
    let (b, mut w, _) = fixture(0, false)?;
    order(&mut w)?;
    let loan = w.private_credit().retrofit_loans().next().unwrap().clone();
    let payee = w
        .ledger
        .default_account(INVESTOR)
        .unwrap()
        .account_id
        .to_owned();
    let mut loss = 0;
    let mut before = 0;
    for day in 1..=120 {
        // The farm pays its operating expenses until the receiver takes control.
        if day == PERIOD_DAYS { competing_harvest(&mut w)?; }
        let account = w.ledger.default_account(FARM).unwrap();
        if day <= 119 && account.available > 0 {
            let from = account.account_id.to_owned();
            let amount = account.available;
            w.ledger.transfer(
                &format!("farm-cost:{day}"),
                &from,
                &payee,
                amount,
                (day - 1) * MINUTES_PER_DAY,
                "purchase",
                FARM,
            )?;
        }
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
        let (cash, authorized) = w.ledger.cash_conservation();
        assert_eq!(cash, authorized, "day {day}");
        let kit = &w.private_credit().retrofits[&loan.kit];
        if day == 30 || day == 60 || day == 90 {
            assert_eq!(kit.first_overdue_day, Some(30));
            assert_eq!(kit.default_day, (day == 90).then_some(90));
        }
        if day == 90 {
            assert!(w
                .ledger
                .has_default(&format!("private_credit:issue:{}", loan.kit)));
            assert_eq!(w.private_credit().retrofit_default_claims().count(), 1);
        }
        if day == 119 {
            let lot = w
                .auctions()
                .listings()
                .find(|(org, _)| **org == loan.borrower)
                .unwrap()
                .1;
            assert!(lot.loans.contains(&loan.kit));
            loss = kit.written_off();
            assert!(loss > 0);
            assert_eq!(w.private_credit().banks[BANK].principal_written_off, loss);
            before = bank_cash(&w);
            w.check_492_reload(&b)?;
        }
    }
    let (lot, case) = w
        .auctions()
        .sales()
        .find(|(lot, _)| lot.loans.contains(&loan.kit))
        .unwrap();
    assert_eq!(lot.sale.as_ref().unwrap().day, 120);
    let kit = &w.private_credit().retrofits[&loan.kit];
    let reversal = loss - kit.written_off();
    assert!(reversal > 0);
    assert_eq!(case.principal_written_off, kit.written_off());
    assert_eq!(
        w.private_credit().banks[BANK].principal_written_off,
        kit.written_off()
    );
    assert_eq!(
        case.principal_recovered + case.principal_written_off,
        loan.principal
    );
    let issued = new_advances(&w, BANK, 120);
    assert_eq!(bank_cash(&w) - before, reversal + kit.paid_interest - issued);
    assert_eq!(w.private_credit().retrofit_default_claims().count(), 0);
    w.check_492_reload(&b)
}

// Both contracts mature into the same cash-constrained estate. Only actual
// recovery receipts change the bank balance, in proportion to frozen dues.
#[test]
fn joint_working_capital_and_retrofit_share_one_distribution() -> io::Result<()> {
    use crate::formal_bootstrap::finance::private_credit::{LoanOrder, LoanPurpose};
    let (_, mut w, _) = fixture(0, false)?;
    order(&mut w)?;
    let kit = w.private_credit().retrofit_loans().next().unwrap().clone();
    let principal = (kit.principal / 6).min(1000);
    w.request_enterprise_loan(LoanOrder {
        id: "joint-working".into(),
        lender: BANK.into(),
        borrower: kit.borrower.clone(),
        principal,
        annual_rate_bp: 1,
        period_days: 90,
        periods: 1,
        purpose: LoanPurpose::WorkingCapital,
    })?;
    let farm = w.ledger.default_account(FARM).unwrap();
    let account = farm.account_id.to_owned();
    let cost = farm.available;
    let seller = w
        .ledger
        .default_account(INVESTOR)
        .unwrap()
        .account_id
        .to_owned();
    w.ledger
        .transfer("joint-cost", &account, &seller, cost, 0, "purchase", FARM)?;
    let cash = w.ledger.cash_conservation();
    let before = bank_cash(&w);
    for day in 1..=119 {
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.service_retrofits()?;
        if day == 119 {
            w.ledger.transfer(
                "joint-receipt",
                &seller,
                &account,
                kit.principal / 2,
                day * MINUTES_PER_DAY,
                "goods",
                FARM,
            )?;
        }
        w.service_private_credit()?;
        assert_eq!(w.ledger.cash_conservation(), cash);
    }
    let working = &w.private_credit().loans["joint-working"];
    let retrofit = &w.private_credit().retrofits[&kit.kit];
    let total = working.paid_principal + retrofit.paid_principal;
    let weight = kit.principal + kit.due(90).1 + principal + working.accrued_interest;
    assert!(working.paid_principal > 0 && working.written_off > 0);
    assert!(retrofit.paid_principal > 0 && retrofit.written_off() > 0);
    assert_eq!(bank_cash(&w) - before, total);
    assert_eq!(
        w.private_credit().banks[BANK].principal_written_off,
        kit.principal + principal - total
    );
    // Largest-remainder rounding can change an award by less than one centime.
    assert!(
        (working.paid_principal * weight - total * (principal + working.accrued_interest)).abs()
            < weight
    );
    w.validate_private_credit()
}

#[test]
fn p494_b_fuel_shortage_preserves_payroll_and_offsets_paid_inputs() -> io::Result<()> {
    let steel = catalog().method("steelworks")?;
    let terms = LocalTerms {
        unit_centimes: &|_| Some(100),
        hourly_wage_milli: &|_, _| Some(10),
        available_electricity_milli: 0,
    };
    let payroll = steel.daily_account(&terms)?.payroll_milli * 7 / 1000;
    let mut stock = BTreeMap::from([
        ("pig_iron".to_string(), 56000),
        ("limestone".to_string(), 7000),
    ]);
    // No coke on hand. Buy seven days of fuel, not another week's paid ore.
    assert_eq!(
        operating_week(steel, &terms, &stock, |_| Some(100.)),
        Some(payroll as i64 + 1400)
    );
    stock.insert("coke".into(), 15000);
    assert_eq!(
        operating_week(steel, &terms, &stock, |_| None),
        Some(payroll as i64)
    );
    Ok(())
}

#[test]
fn p494_b_collect_same_supplier_over_multiple_days() -> io::Result<()> {
    let (b, mut w) = funded()?;
    squeeze(&mut w, FARM)?;
    let plant = w.enterprises.lines[FARM].plant.clone();
    let center = w
        .credit_center(&plant)
        .unwrap_or_else(|_| w.macro_economy.markets()[&plant.polity].id.clone());
    let lines = plant.daily_capacity as u32;
    let options = catalog().site_options(&plant.recipe, lines, plant.batch_scale());
    let target = options.method("farm_wheat.reaper")?;
    let need = i64::from(target.equipment_milli["machinery"]);
    let cash = w.ledger.default_account(FARM).unwrap().available;
    let kit = w
        .quote_kit(&plant, &center, target, lines, FARM, cash)?
        .unwrap();
    let (source, _, plan) = kit.test_shipments_for("machinery").next().unwrap();
    let to = &plan.route().to;
    let edges: Vec<_> = w
        .transport
        .network()
        .segments()
        .filter(|s| &s.from == to || &s.to == to)
        .map(|s| (s.id.clone(), s.profile.capacity_units))
        .collect();
    for (edge, _) in &edges {
        w.transport.set_access(edge, true, 1)?;
    }
    for id in w.macro_economy.local.keys().cloned().collect::<Vec<_>>() {
        if id != source {
            // Below one tradable milli-unit. Keep aggregate floating point
            // inventory positive when the fixture subtracts opening stocks.
            w.macro_economy
                .set_test_local_inventory(&id, "machinery", 0.0005);
        }
    }
    let split = w
        .quote_kit(&plant, &center, target, lines, FARM, cash)?
        .unwrap();
    // A reaper also needs timber products and steel. Each good can use
    // its own supplier and starts a separate series of dispatches.
    for (good, &required) in &target.equipment_milli {
        let booked = split.test_shipments_for(good).map(|s| s.1).sum::<i64>();
        assert_eq!(booked, i64::from(required), "{good}");
    }
    assert_eq!(split.test_shipments().map(|s| s.1).sum::<i64>(),
        target.equipment_milli.values().copied().map(i64::from).sum::<i64>());
    let shipments: Vec<_> = split.test_shipments_for("machinery").collect();
    assert!(shipments.len() > 1);
    assert!(shipments.iter().all(|s| s.0 == source));
    assert!(
        shipments
            .windows(2)
            .all(|pair| pair[1].2.departure_minute()
                >= pair[0].2.departure_minute() + MINUTES_PER_DAY)
    );
    assert_eq!(shipments.iter().map(|s| s.1).sum::<i64>(), need);
    let first = shipments[0].2.arrival_minute();
    let last = split.arrival;
    let invoice = split.total;
    let money = w.ledger.cash_conservation();
    w.order_kit(split, &plant.account())?;
    // Lift the temporary bottleneck after signing. Existing load sizes and
    // dispatch dates remain binding, also on native restore.
    for (edge, capacity) in edges {
        w.transport.set_access(&edge, true, capacity)?;
    }
    assert_eq!(
        w.ledger.default_account(FARM).unwrap().available,
        cash - invoice
    );
    assert_eq!(w.ledger.cash_conservation(), money);
    assert!(
        ((100. - w.macro_economy.local[source].goods["machinery"].inventory) * 1000. - need as f64)
            .abs()
            < 1e-8
    );
    w.advance_migrated_domains(first, &BTreeMap::new())?;
    let delivered = w.delivered_machinery(FARM);
    assert!(delivered > 0 && delivered < need);
    assert!(!w.pending_kit(&plant.organization()).unwrap().ready);
    assert!(w.production_method(FARM).unwrap().retrofit().is_none());
    w.check_492_reload(&b)?;
    let end = (last / MINUTES_PER_DAY + 1) * MINUTES_PER_DAY;
    w.advance_migrated_domains(end - first, &BTreeMap::new())?;
    let job = w
        .production_method(FARM)
        .unwrap()
        .contracts()
        .next()
        .unwrap();
    assert!(job.started_minute >= last);
    assert_eq!(i64::from(job.machinery_milli), need);
    w.check_492_reload(&b)
}

const SECOND: &str = "organization:civic_us_standard";

fn syndicate() -> io::Result<(WorldBootstrap, InitialWorld, i64)> {
    let (b, mut w, bill) = fixture(0, true)?;
    let principal = bill * 7 / 10;
    // First bank is cash-constrained, second is capped by its single-name limit.
    w.register_commercial_bank(SECOND, BankPolicy::default())?;
    w.subscribe_bank_capital("second", SECOND, INVESTOR, 3 * principal)?;
    assert_eq!(w.private_credit().banks[SECOND].capital_paid, 3 * principal);
    Ok((b, w, principal))
}

fn lender_cash(w: &InitialWorld, id: &str) -> i64 {
    w.ledger
        .default_account(&w.private_credit().banks[id].owner())
        .unwrap()
        .cash
}

#[test]
fn p494_b_joint_advance_repayment_and_rollback() -> io::Result<()> {
    let (b, mut w, principal) = syndicate()?;
    let before = [lender_cash(&w, BANK), lender_cash(&w, SECOND)];
    let other_banks = |w: &InitialWorld| w.private_credit().banks()
        .filter(|b| b.organization != BANK && b.organization != SECOND)
        .map(|b| (b.organization.clone(), (b.clone(), lender_cash(w, &b.organization),
            w.ledger.personal_receipts(&b.organization).count()))).collect::<BTreeMap<_, _>>();
    let untouched = other_banks(&w);
    assert!(!untouched.is_empty());
    let money = w.ledger.cash_conservation();
    order(&mut w)?;
    assert_eq!(other_banks(&w), untouched);
    let loans: Vec<_> = w.private_credit().retrofit_loans().cloned().collect();
    assert_eq!(loans.len(), 2);
    assert_eq!(loans.iter().map(|l| l.principal).sum::<i64>(), principal);
    assert!(
        (loans[0].principal * (principal - 1 + 3 * principal / 5) - principal * (principal - 1))
            .abs()
            < principal * 2
    );
    for (loan, old) in loans.iter().zip(before) {
        assert_eq!(old - lender_cash(&w, &loan.lender), loan.principal);
        let bank = &w.private_credit().banks[&loan.lender];
        assert!(lender_cash(&w, &loan.lender) >= bank.reserve_commitment());
    }
    assert_eq!(money, w.ledger.cash_conservation());
    w.check_492_reload(&b)?;
    let from = w
        .ledger
        .default_account(INVESTOR)
        .unwrap()
        .account_id
        .to_string();
    let to = w
        .ledger
        .default_account(FARM)
        .unwrap()
        .account_id
        .to_string();
    w.ledger
        .transfer("sales", &from, &to, principal, 0, "purchase", FARM)?;
    for _ in 0..30 {
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    }
    // Other factories can draw credit during this month. Check each of
    // the two original, identified shares instead of matching the entire
    // world's loan book against the two signatures on one invoice.
    assert_eq!(w.private_credit().retrofit_loans().filter(|l| l.order() == loans[0].order()).count(), 2);
    for old in &loans {
        let loan = w.private_credit().retrofit_loans().find(|l| l.kit == old.kit).unwrap();
        assert_eq!(loan.lender, old.lender);
        assert_eq!(loan.firm, FARM);
        let (p, i) = old.due(30);
        assert_eq!((loan.paid_principal, loan.paid_interest), (p, i));
        assert!(p > 0 && i > 0);
        let bank = &w.private_credit().banks[&old.lender];
        for (kind, amount) in [("loan_repayment", p), ("private_loan_interest", i)] {
            let receipt = format!("private_credit:{kind}:{}:30", old.kit);
            assert!(w.ledger.has_payment(&receipt, &to, &bank.account, amount, kind, &old.kit));
            assert_eq!(w.ledger.payment_minute(&receipt), Some(30 * MINUTES_PER_DAY));
        }
    }
    w.check_492_reload(&b).expect("day 30 native reload after both first instalments");

    // Other plants borrowed on different days. Their instalments and overdue
    // notices must close before the syndicate's second coupon is due.
    for _ in 31..60 {
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    }
    assert_eq!(w.clock.current_day(), 59);
    // Restrict the payer only for the next collection, then retry that collection.
    let free =
        w.ledger.default_account(FARM).unwrap().available - w.ledger.dividend_guard(&to, FARM);
    let partial = loans.iter().map(|l| w.private_credit().retrofits[&l.kit].due(60).1).sum::<i64>() / 2;
    assert!(free > partial && partial > 0, "day 59 spendable balance {free}, partial coupon {partial}");
    w.ledger.reserve("cash-committed", &to, free - partial)?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    let prior = [lender_cash(&w, BANK), lender_cash(&w, SECOND)];
    // At day 60 a lender may collect other plants' instalments in the
    // same run. Reconcile the entire bank and this invoice separately.
    let totals = |w: &InitialWorld, bank: &str| w.private_credit().retrofit_loans()
        .filter(|l| l.lender == bank).map(|l| l.paid_principal + l.paid_interest).sum::<i64>();
    let collected = [totals(&w, BANK), totals(&w, SECOND)];
    let payer_before = w.ledger.default_account(FARM).unwrap().cash;
    let supply = w.ledger.cash_conservation();
    w.service_retrofits()?;
    let settled = [lender_cash(&w, BANK), lender_cash(&w, SECOND)];
    w.service_retrofits()?;
    assert_eq!(settled, [lender_cash(&w, BANK), lender_cash(&w, SECOND)]);
    assert_eq!(supply, w.ledger.cash_conservation());
    assert_eq!(payer_before - w.ledger.default_account(FARM).unwrap().cash, partial);
    let mut sum = 0;
    for ((loan, old), paid) in loans.iter().zip(prior).zip(collected) {
        assert_eq!(lender_cash(&w, &loan.lender) - old, totals(&w, &loan.lender) - paid);
        let bank = &w.private_credit().banks[&loan.lender];
        let account = w.ledger.default_account(&bank.owner()).unwrap().account_id;
        let receipt = format!("private_credit:private_loan_interest:{}:60", loan.kit);
        let delta = w.ledger.posted_amount(&receipt, &to, account, "private_loan_interest", &loan.kit)
            .expect("posted payment of this specific coupon to the subscribing bank");
        assert_eq!(w.ledger.payment_minute(&receipt), Some(60 * MINUTES_PER_DAY));
        assert!(w.ledger.payment(&format!("private_credit:loan_repayment:{}:60", loan.kit)).is_none());
        sum += delta;
        assert!((i128::from(delta) * i128::from(principal) - i128::from(loan.principal) * i128::from(partial)).abs()
            < i128::from(principal), "bank {} received {delta} of {partial}", loan.lender);
    }
    assert_eq!(sum, partial);
    w.validate_retrofits().expect("day 60 retrofit replay after partial coupon and duplicate collection");

    let (_, mut w, _) = syndicate()?;
    w.ledger
        .batch_payment(loans[0].order(), &[], 0, &BTreeMap::new())?;
    assert!(order(&mut w).is_err());
    assert_eq!([lender_cash(&w, BANK), lender_cash(&w, SECOND)], before);
    assert_eq!(other_banks(&w), untouched);
    assert_eq!(w.private_credit().retrofit_loans().count(), 0);
    assert_eq!(w.retrofit_counts().0, 0);
    w.validate_private_credit()
}

#[test]
fn p494_b_joint_estate_reverses_each_banks_loss() -> io::Result<()> {
    let (b, mut w, principal) = syndicate()?;
    order(&mut w)?;
    let to = w
        .ledger
        .default_account(INVESTOR)
        .unwrap()
        .account_id
        .to_owned();
    let mut frozen = BTreeMap::new();
    for day in 1..=120 {
        if day == PERIOD_DAYS { competing_harvest(&mut w)?; }
        let a = w.ledger.default_account(FARM).unwrap();
        if day <= 119 && a.available > 0 {
            let from = a.account_id.to_owned();
            let amount = a.available;
            w.ledger.transfer(
                &format!("expense-{day}"),
                &from,
                &to,
                amount,
                (day - 1) * MINUTES_PER_DAY,
                "purchase",
                FARM,
            )?;
        }
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
        let (cash, authorized) = w.ledger.cash_conservation();
        assert_eq!(cash, authorized);
        if day == 90 {
            assert_eq!(w.private_credit().retrofit_default_claims().count(), 2);
        }
        if day == 119 {
            for l in w.private_credit().retrofit_loans() {
                // A solvent third party can borrow before this farm's auction.
                // Verify its advance independently of the two estate claims.
                if l.firm != FARM {
                    assert!(l.estate_day.is_none() && l.default_day.is_none());
                    assert!(new_advances(&w, &l.lender, l.issued_day) >= l.principal);
                    continue;
                }
                assert_eq!(l.estate_day, Some(119));
                assert_eq!(
                    l.written_off(),
                    w.private_credit().banks[&l.lender].principal_written_off
                );
                frozen.insert(
                    l.lender.clone(),
                    (l.written_off(), l.due(day).1, lender_cash(&w, &l.lender)),
                );
            }
            assert_eq!(frozen.len(), 2);
            w.check_492_reload(&b)?;
        }
    }
    let (lot, case) = w
        .auctions()
        .sales()
        .find(|(lot, _)| lot.firm == FARM)
        .unwrap();
    assert_eq!(lot.loans.len(), 2);
    assert_eq!(
        case.principal_recovered + case.principal_written_off,
        principal
    );
    let weights = frozen.values().map(|(p, i, _)| p + i).sum::<i64>();
    let paid = frozen
        .iter()
        .map(|(id, (_, _, old))| lender_cash(&w, id) - old + new_advances(&w, id, 120))
        .sum::<i64>();
    let shares: Vec<_> = w.private_credit().retrofit_loans()
        .filter(|l| lot.loans.contains(&l.kit)).collect();
    assert_eq!(shares.len(), frozen.len());
    for l in shares {
        let (loss, interest, old) = frozen[&l.lender];
        let receipt = lender_cash(&w, &l.lender) - old + new_advances(&w, &l.lender, 120);
        assert!(loss > l.written_off());
        assert_eq!(receipt, loss - l.written_off() + l.paid_interest);
        assert_eq!(
            l.written_off(),
            w.private_credit().banks[&l.lender].principal_written_off
        );
        assert!((receipt * weights - paid * (loss + interest)).abs() < weights);
    }
    w.check_492_reload(&b)
}

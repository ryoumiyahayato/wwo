use super::{private_credit::*, *};
use crate::formal_bootstrap::WorldBootstrap;
use std::collections::BTreeMap;

const BANK: &str = "organization:civic_us_morgan";
const BORROWER: &str = "organization:carnegie_steel";
const INVESTOR: &str = "person:formal_generated_country_fra_0001";

#[test]
fn private_credit_resolution_freezes_character_management_and_dividends() {
    let (_, mut world) = funded_world();
    // Isolate management authority with an explicit share-register fixture;
    // historical plant registrations need not name an individual proprietor.
    let owner = world.player.clone();
    world.enterprises.equity.insert(BORROWER.into(), crate::formal_enterprise::EnterpriseEquity {
        manager: owner.clone(), shares: BTreeMap::from([(owner.clone(), 10_000)]),
    });
    assert!(world.org_can_operate(BORROWER, &owner));
    world.request_enterprise_loan(terms("rights", BORROWER, 1_000)).unwrap();
    // Exercise authority at each state independently of the default timer.
    for status in [EnterpriseStatus::Administration, EnterpriseStatus::Acquired,
        EnterpriseStatus::Liquidating, EnterpriseStatus::Closed] {
        world.finance.private_credit.sites.get_mut(BORROWER).unwrap().status = status;
        let prior = world.ledger.snapshot();
        assert!(!world.org_can_operate(BORROWER, &owner));
        assert!(world.distribute_character_dividend(&owner, BORROWER, 1).is_err());
        assert!(world.offer_character_equity(&owner, INVESTOR, BORROWER, 1, 1).is_err());
        assert_eq!(world.ledger.snapshot(), prior);
    }
}

fn terms(id: &str, borrower: &str, principal: i64) -> LoanOrder {
    LoanOrder { id: id.into(), lender: BANK.into(), borrower: borrower.into(), principal,
        annual_rate_bp: 1_000, period_days: 30, periods: 6, purpose: LoanPurpose::Expansion }
}
fn fixture() -> (PrivateCredit, Ledger) {
    let mut ledger = Ledger::initialize_people([(INVESTOR, 100_000), ("person:customer", 50_000)]).unwrap();
    ledger.open_firm("firm:carnegie_steel", "account:carnegie_steel", 0).unwrap();
    let mut credit = PrivateCredit::default();
    credit.register_bank(&mut ledger, BANK, BankPolicy::default()).unwrap();
    credit.fund(&mut ledger, "capital", BANK, INVESTOR, 20_000, 0, false, false).unwrap();
    credit.sites.insert(BORROWER.into(), FinancedSite { organization: BORROWER.into(), firm: "firm:carnegie_steel".into(),
        site: "site:carnegie_steel".into(), operator: BORROWER.into(), settlement_account: "account:carnegie_steel".into(),
        daily_capacity: 2, peak_capacity: 2, equipment_value: 20_000, equipment_disposals: BTreeMap::new(), purchased_materials_milli: BTreeMap::new(),
        prepaid_materials_milli: BTreeMap::new(), disposed_materials_milli: BTreeMap::new(), retained_workers_bp: 10_000,
        rubber_offcut: false,
        employed: 0, staffed_positions: 0, original_equity_extinguished: false, liquidation_estate: None,
        status: EnterpriseStatus::Operating, illiquid_days: 0,
        enrolled_day: 0, baseline_batches: 0 });
    (credit, ledger)
}
#[test]
fn private_credit_amortizes_with_exact_interest_and_never_mints_cash() {
    let (mut credit, mut ledger) = fixture();
    let before = ledger.cash_conservation();
    credit.issue(&mut ledger, terms("expansion", BORROWER, 3_650), 0).unwrap();
    for day in 1..=180 {
        // A real customer's existing balance funds the firm's operating margin.
        let customer = ledger.default_account("person:customer").unwrap().account_id.to_owned();
        ledger.transfer(&format!("sales:{day}"), &customer, "account:carnegie_steel", 10,
            day * MINUTES_PER_DAY, "goods", "site:carnegie_steel").unwrap();
        credit.service(&mut ledger, day).unwrap();
        if day == 30 {
            assert_eq!(credit.loans["expansion"].paid_interest, 30);
            assert_eq!(credit.loans["expansion"].paid_principal, 608);
        }
        assert_eq!(ledger.cash_conservation(), before);
    }
    let loan = &credit.loans["expansion"];
    assert!(loan.closed);
    assert_eq!(loan.paid_principal, 3_650);
    assert_eq!(loan.remaining_principal, 0);
    assert!(credit.banks[BANK].capital() > 20_000);
    assert!(credit.banks[BANK].interest_received > 100);
}
#[test]
fn private_credit_enforces_single_name_collateral_and_cash_limits_atomically() {
    let (mut credit, mut ledger) = fixture();
    let before = ledger.snapshot();
    assert!(credit.issue(&mut ledger, terms("too_large", BORROWER, 4_001), 0).is_err());
    assert_eq!(ledger.snapshot(), before);
    credit.issue(&mut ledger, terms("first", BORROWER, 4_000), 0).unwrap();
    let funded = ledger.snapshot();
    credit.issue(&mut ledger, terms("first", BORROWER, 4_000), 0).unwrap();
    assert_eq!(ledger.snapshot(), funded);
    assert!(credit.issue(&mut ledger, terms("second", BORROWER, 1), 0).is_err());
    assert!(credit.register_bank(&mut ledger, "organization:bad_policy", BankPolicy { reserve_bp: 0, ..Default::default() }).is_err());
    assert_eq!(ledger.snapshot(), funded);
}
#[test]
fn private_credit_recovery_uses_largest_remainders_and_preserves_every_minor_unit() {
    let claims = BTreeMap::from([("a".into(), 2), ("b".into(), 2), ("c".into(), 2)]);
    assert_eq!(apportion(&claims, 5), BTreeMap::from([("a".into(), 2), ("b".into(), 2), ("c".into(), 1)]));
    assert_eq!(apportion(&claims, 0).values().sum::<i64>(), 0);
    assert_eq!(apportion(&claims, MAX_AMOUNT).values().sum::<i64>(), 6);
}
#[test]
fn private_credit_default_writes_down_assets_without_deleting_money() {
    let (mut credit, mut ledger) = fixture();
    credit.issue(&mut ledger, terms("failed", BORROWER, 3_000), 0).unwrap();
    let seller = ledger.default_account("person:customer").unwrap().account_id.to_owned();
    ledger.transfer("equipment", "account:carnegie_steel", &seller, 2_999, 0, "capital_equipment", "machine").unwrap();
    let before = ledger.cash_conservation();
    for day in 1..=65 {
        credit.service(&mut ledger, day).unwrap();
        credit.open_insolvencies(&ledger, day);
    }
    assert_eq!(credit.sites[BORROWER].status, EnterpriseStatus::Administration);
    credit.distribute_estate(&mut ledger, BORROWER, 65, true).unwrap();
    assert_eq!(credit.loans["failed"].written_off, 3_000);
    assert_eq!(credit.banks[BANK].capital(), 17_001); // the single available unit paid interest
    assert_eq!(ledger.cash_conservation(), before);
}
#[test]
fn private_credit_deposits_and_withdrawals_do_not_create_a_second_cash_balance() {
    let (mut credit, mut ledger) = fixture();
    let before = ledger.cash_conservation();
    credit.fund(&mut ledger, "deposit", BANK, INVESTOR, 10_000, 0, true, false).unwrap();
    assert_eq!(credit.banks[BANK].required_reserve(), 2_000);
    credit.request_withdrawal(&mut ledger, BANK, INVESTOR, 10_001).unwrap_err();
    credit.request_withdrawal(&mut ledger, BANK, INVESTOR, 10_000).unwrap();
    credit.settle_withdrawals(&mut ledger, BANK, 1).unwrap();
    assert_eq!(credit.banks[BANK].deposit_total(), 0);
    assert_eq!(ledger.default_account(&credit.banks[BANK].owner()).unwrap().cash, 20_000);
    assert_eq!(ledger.cash_conservation(), before);
}

// Recreate a pre-493 slot at its recorded filing date. These tests exercise
// legacy equipment receipts and controlled-estate restoration, not today's clock.
pub(in crate::formal_bootstrap) fn legacy_administration(world:&mut InitialWorld,id:&str){
    let day=world.clock.current_day();
    let site=world.finance.private_credit.sites.get_mut(id).unwrap();
    assert_eq!(site.status,EnterpriseStatus::Operating);
    let workers_at_filing=site.staffed_positions;
    site.status=EnterpriseStatus::Administration;
    site.employed=0;
    world.finance.private_credit.cases.insert(id.into(),BankruptcyCase{
        organization:id.into(),opened_day:day,workers_at_filing,..Default::default()
    });
    world.ledger.retire_factory_operator(id).unwrap();
    world.capture_estate_equity().unwrap();
    world.cascade_insolvent_assets().unwrap();
}

pub(in crate::formal_bootstrap) fn subscribe_opening_bank(
    world: &mut InitialWorld, id: &str, bank: &str, investor: &str, amount: i64,
) {
    // The historical opening already includes paid subscriptions. New
    // subscriptions must leave the bank's prior equity and reserves intact.
    let prior = &world.private_credit().banks[bank];
    let cash = prior.balance(&world.ledger).unwrap();
    assert_eq!(prior.policy, BankPolicy::default());
    if bank == BANK { assert!(prior.capital_paid > 0); }
    let reserve = prior.reserve_commitment();
    assert_eq!(cash.reserved, reserve.min(cash.cash));
    let (paid, capital, balance) = (prior.capital_paid, prior.capital(), cash.cash);
    let payer = world.ledger.default_account(investor).unwrap().available;
    world.subscribe_bank_capital(id, bank, investor, amount).unwrap();
    let funded = &world.private_credit().banks[bank];
    let cash = funded.balance(&world.ledger).unwrap();
    assert_eq!(world.ledger.default_account(investor).unwrap().available, payer - amount);
    assert_eq!((funded.capital_paid, funded.capital()), (paid + amount, capital + amount));
    assert_eq!((cash.cash, cash.reserved), (balance + amount, reserve));
    assert_eq!(cash.reserved, funded.reserve_commitment());
}

pub(super) fn funded_world() -> (WorldBootstrap, InitialWorld) {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("united_states_1900").unwrap();
    let opening = world.private_credit().banks[BANK].capital();
    let before = world.ledger.cash_conservation();
    subscribe_seven(&mut world, BANK);
    assert_eq!(world.private_credit().banks[BANK].capital(), opening + 14_000);
    assert_eq!(world.ledger.cash_conservation(), before);
    (bootstrap, world)
}

fn subscribe_seven(world: &mut InitialWorld, bank: &str) {
    let people: Vec<_> = world.named_people().filter_map(|id| world.ledger.default_account(id)
        .filter(|b| b.available >= 2_000).map(|_| id.to_owned())).take(7).collect();
    assert_eq!(people.len(), 7);
    for (i, person) in people.iter().enumerate() {
        subscribe_opening_bank(world, &format!("opening_subscription:{i}"), bank, person, 2_000);
    }
}

// Put the firm's opening working cash into a settled expense before
// testing inability to service a new loan. Do not erase capital receipts.
pub(super) fn spend_opening_cash(world: &mut InitialWorld, firm: &str) {
    let debit = world.ledger.default_account(firm).unwrap();
    let (from, amount) = (debit.account_id.to_owned(), debit.available);
    let payee = world.ledger.default_account(INVESTOR).unwrap();
    let (to, prior) = (payee.account_id.to_owned(), payee.cash);
    let before = world.ledger.cash_conservation();
    if amount > 0 {
        world.ledger.transfer(&format!("opening_expense:{firm}"), &from, &to, amount,
            world.clock.snapshot().total_minutes, "service_fee", firm).unwrap();
    }
    assert_eq!(world.ledger.default_account(firm).unwrap().available, 0);
    assert_eq!(world.ledger.default_account(INVESTOR).unwrap().cash, prior + amount);
    assert_eq!(world.ledger.cash_conservation(), before);
}
#[test]
fn private_credit_native_expansion_is_paid_and_roundtrips() {
    let (bootstrap, mut world) = funded_world();
    let before = world.ledger.cash_conservation();
    world.request_enterprise_loan(terms("native_expansion", "organization:fried_krupp", 2_800)).unwrap();
    let plant = world.enterprise_opening.industry["firm:fried_krupp"].clone();
    let center = world.credit_center(&plant).unwrap();
    let stock = world.macro_economy.local[&center].goods["machinery"].inventory;
    let quote = world.macro_economy.credit_spot_quote(&plant.polity, &center, "machinery", 1_000).unwrap();
    println!("native machinery {:?}, registered named owners {}, stock {}", quote, world.named_people().count(), stock);
    world.invest_enterprise_loan("native_machine", "native_expansion", "machinery", 1_000).unwrap();
    assert_eq!(world.finance.private_credit.sites["organization:fried_krupp"].daily_capacity, 3);
    assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, stock - 1.);
    assert_eq!(world.ledger.cash_conservation(), before);
    world.validate_private_credit().unwrap();
    let saved = world.snapshot();
    let restored = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(restored.private_credit()).unwrap(), serde_json::to_value(world.private_credit()).unwrap());
    for _ in 0..3 { world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap(); }
    println!("financed production {:?}", world.private_credit().production.iter().map(|p| (p.day,p.batches)).collect::<Vec<_>>());
    assert!(world.private_credit().production.iter().any(|p| p.batches > 2));
    world.validate_private_credit().unwrap();
    bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
}

fn insolvent_bank() -> (PrivateCredit, Ledger) {
    let (mut credit, mut ledger) = fixture();
    credit.fund(&mut ledger, "deposit", BANK, INVESTOR, 20_000, 0, true, false).unwrap();
    let template = credit.sites[BORROWER].clone();
    let companies = ["carnegie_steel", "fried_krupp", "mitsubishi_goshi", "standard_oil_nj", "vickers_sons_maxim", "hanyang_iron_works"];
    for name in companies {
        let org = format!("organization:{name}");
        let account = format!("account:{name}");
        let firm = format!("firm:{name}");
        if ledger.default_account(&firm).is_none() { ledger.open_firm(&firm, &account, 0).unwrap(); }
        let mut site = template.clone();
        site.organization = org.clone(); site.operator = org.clone(); site.firm = firm; site.site = format!("site:{name}"); site.settlement_account = account.clone();
        credit.sites.insert(org.clone(), site);
        credit.issue(&mut ledger, terms(name, &org, 4_000), 0).unwrap();
        let customer = ledger.default_account("person:customer").unwrap().account_id.to_owned();
        ledger.transfer(&format!("spent:{name}"), &account, &customer, 4_000, 0, "goods", name).unwrap();
    }
    let before = ledger.cash_conservation();
    for day in 1..=60 {
        credit.service(&mut ledger, day).unwrap();
        credit.open_insolvencies(&ledger, day);
    }
    let borrowers: Vec<_> = credit.cases.keys().cloned().collect();
    assert_eq!(borrowers.len(), 6);
    for borrower in borrowers { credit.distribute_estate(&mut ledger, &borrower, 60, true).unwrap(); }
    assert_eq!(credit.banks[BANK].capital(), -4_000);
    assert_eq!(credit.banks[BANK].status, BankStatus::Insolvent);
    assert_eq!(ledger.cash_conservation(), before);
    (credit, ledger)
}
#[test]
fn private_credit_bank_crisis_propagates_and_funded_rescue_restores_withdrawals() {
    let (mut credit, mut ledger) = insolvent_bank();
    let before = ledger.cash_conservation();
    credit.request_withdrawal(&mut ledger, BANK, INVESTOR, 20_000).unwrap();
    credit.settle_withdrawals(&mut ledger, BANK, 60).unwrap();
    assert_eq!(credit.banks[BANK].deposit_total(), 20_000);
    credit.fund(&mut ledger, "rescue", BANK, INVESTOR, 6_000, 60 * MINUTES_PER_DAY, false, true).unwrap();
    credit.settle_withdrawals(&mut ledger, BANK, 61).unwrap();
    assert_eq!(credit.banks[BANK].deposit_total(), 0);
    assert_eq!(credit.banks[BANK].capital(), 2_000);
    assert_eq!(credit.banks[BANK].status, BankStatus::Operating);
    assert!(credit.banks[BANK].ever_in_crisis);
    assert_eq!(ledger.cash_conservation(), before);
}
#[test]
fn private_credit_bank_resolution_haircuts_claims_not_currency() {
    let (mut credit, mut ledger) = insolvent_bank();
    let before = ledger.cash_conservation();
    credit.banks.get_mut(BANK).unwrap().status = BankStatus::WindingDown;
    credit.settle_withdrawals(&mut ledger, BANK, 61).unwrap();
    assert_eq!(credit.banks[BANK].deposit_haircuts, 4_000);
    assert_eq!(credit.banks[BANK].deposit_total(), 0);
    assert_eq!(credit.banks[BANK].capital(), 0);
    assert_eq!(credit.banks[BANK].status, BankStatus::Closed);
    assert_eq!(ledger.cash_conservation(), before);
}
#[test]
fn private_credit_rejects_native_phantom_principal_assets_and_deposits() {
    let (bootstrap, mut world) = funded_world();
    world.request_enterprise_loan(terms("native", BORROWER, 2_000)).unwrap();
    for field in ["remaining_principal", "paid_interest", "written_off"] {
        let mut saved = world.snapshot();
        saved["finance"]["private_credit"]["loans"]["native"][field] = serde_json::json!(1_999);
        assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err(), "accepted altered {field}");
    }
    for (field, value) in [("daily_capacity", 10), ("equipment_value", 999_999), ("peak_capacity", 10)] {
        let mut saved = world.snapshot();
        saved["finance"]["private_credit"]["sites"][BORROWER][field] = serde_json::json!(value);
        assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err(), "accepted altered {field}");
    }
    let mut saved = world.snapshot();
    saved["finance"]["private_credit"]["banks"][BANK]["deposits"] = serde_json::json!({INVESTOR: 500});
    assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err());
    let mut saved = world.snapshot();
    saved["finance"]["private_credit"]["loans"]["native"]["order"]["annual_rate_bp"] = serde_json::json!(10001);
    assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err());
}

#[test]
fn private_credit_late_estate_recovery_compensates_haircut_depositors() {
    let (mut credit, mut ledger) = insolvent_bank();
    credit.banks.get_mut(BANK).unwrap().status = BankStatus::WindingDown;
    credit.settle_withdrawals(&mut ledger, BANK, 61).unwrap();
    let before = ledger.cash_conservation();
    let customer = ledger.default_account("person:customer").unwrap().account_id.to_owned();
    ledger.transfer("late_asset_sale", &customer, "account:carnegie_steel", 1_000,
        62 * MINUTES_PER_DAY, "asset_trade", "site:carnegie_steel").unwrap();
    credit.distribute_estate(&mut ledger, BORROWER, 62, true).unwrap();
    assert_eq!(ledger.default_account(&credit.banks[BANK].owner()).unwrap().cash, 1_000);
    credit.settle_withdrawals(&mut ledger, BANK, 63).unwrap();
    assert_eq!(credit.banks[BANK].deposit_haircuts, 3_000);
    assert_eq!(credit.banks[BANK].deposit_haircut_claims[INVESTOR], 3_000);
    assert_eq!(credit.banks[BANK].capital(), 0);
    assert_eq!(ledger.default_account(&credit.banks[BANK].owner()).unwrap().cash, 0);
    assert_eq!(ledger.cash_conservation(), before);
}
#[test]
fn private_credit_native_withdraws_owned_deposits_before_default() {
    let (bootstrap, mut world) = funded_world();
    spend_opening_cash(&mut world, "firm:carnegie_steel");
    let bank = crate::formal_bootstrap::market_party::OrgId::new(BANK).unwrap();
    let ownership = world.constituency(&bank, crate::org_core::Power::Capital);
    assert_eq!(ownership.iter().filter(|(party, _)| matches!(party, crate::org_core::Principal::Person(_))).count(), 7);
    assert_eq!(ownership.iter().filter(|(party, paid)| *paid == 2_000 && matches!(party, crate::org_core::Principal::Person(_))).count(), 7);
    assert_eq!(ownership.iter().map(|(_, paid)| *paid).sum::<u64>(), world.private_credit().banks[BANK].capital_paid as u64);
    let mut order = terms("deposited_loan", BORROWER, 1_000);
    order.period_days = 1;
    order.periods = 2;
    world.request_enterprise_loan(order).unwrap();
    world.deposit_in_bank("parked_working_cash", BANK, "firm:carnegie_steel", 1_000).unwrap();
    assert_eq!(world.constituency(&bank, crate::org_core::Power::Capital), ownership);
    const FIRM: &str = "firm:carnegie_steel";
    world.enterprises.stopped.insert(FIRM.into());
    // An autonomous trial shift can reopen the mill. Use the actual receipts
    // before each instalment, excluding later purchases at the same minute.
    let mut deposit = 1_000;
    assert_eq!(world.private_credit().banks[BANK].deposits[FIRM], deposit);
    for day in 1..=2 {
        let opening = world.ledger.default_account(FIRM).unwrap();
        assert_eq!(opening.reserved, 0);
        let mut cash = opening.cash;
        let prior = world.ledger.personal_receipts(FIRM).count();
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let mut receipts: Vec<_> = world.ledger.personal_receipts(FIRM).collect();
        receipts.reverse();
        let (mut drawn, mut paid) = (0, 0);
        for row in &receipts[prior..] {
            if row.kind == "bank_withdrawal" {
                assert!(row.incoming && row.reference == BANK && paid == 0);
                assert_eq!(world.ledger.payment_party(row.id, true), Some(BANK));
                drawn += row.amount;
            } else if row.kind == "loan_repayment" && row.reference == "deposited_loan" {
                assert!(!row.incoming);
                assert_eq!(world.ledger.payment_party(row.id, false), Some(BANK));
                // 500 principal plus one centime of provisional interest.
                // Actual interest stays fractional over these two days.
                let needed = (501 - (cash - drawn)).clamp(0, deposit);
                assert_eq!(drawn, needed, "day {day}");
                paid += row.amount;
            } else if row.incoming {
                println!("day {day} mill receipt {} {} {} {}",row.id,row.kind,row.reference,row.amount);
            }
            cash += if row.incoming { row.amount } else { -row.amount };
        }
        assert_eq!(paid, 500);
        assert_eq!(world.ledger.default_account(FIRM).unwrap().cash, cash);
        deposit -= drawn;
        assert_eq!(world.private_credit().banks[BANK].deposits.get(FIRM).copied().unwrap_or(0), deposit);
        assert_eq!(world.private_credit().loans["deposited_loan"].paid_principal, day * 500);
    }
    assert!(deposit < 1_000);
    assert_eq!(world.private_credit().loans["deposited_loan"].paid_interest, 0);
    assert_eq!(world.private_credit().loans["deposited_loan"].paid_principal, 1_000);
    assert!(world.private_credit().loans["deposited_loan"].closed);
    assert!(world.private_credit().cases.is_empty());
    assert_eq!(world.private_credit().banks[BANK].deposit_total(), deposit);
    world.validate_private_credit().unwrap();
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.private_credit().banks[BANK].deposits, world.private_credit().banks[BANK].deposits);
    assert_eq!(restored.ledger.snapshot(), world.ledger.snapshot());
}
#[test]
fn private_credit_working_materials_are_registered_paid_owned_and_idempotent() {
    let (bootstrap, mut world) = funded_world();
    let mut order = terms("working_materials", BORROWER, 2_000);
    order.purpose = LoanPurpose::WorkingCapital;
    world.request_enterprise_loan(order).unwrap();
    let plant = world.enterprise_opening.industry["firm:carnegie_steel"].clone();
    let center = world.credit_center(&plant).unwrap();
    let before = world.ledger.snapshot();
    assert!(world.invest_enterprise_loan("wrong_purpose", "working_materials", "machinery", 1_000).is_err());
    assert!(world.invest_enterprise_loan("fake_good", "working_materials", "unregistered_credit_goods", 100).is_err());
    assert!(world.subscribe_bank_capital("borrowed_equity", BANK, "firm:carnegie_steel", 1).is_err());
    assert_eq!(world.ledger.snapshot(), before);
    let stock = world.macro_economy.local[&center].goods["pig_iron"].inventory;
    world.invest_enterprise_loan("pig_iron_order", "working_materials", "pig_iron", 100).unwrap();
    let paid = world.ledger.snapshot();
    world.invest_enterprise_loan("pig_iron_order", "working_materials", "pig_iron", 100).unwrap();
    assert_eq!(world.ledger.snapshot(), paid);
    assert!((world.macro_economy.local[&center].goods["pig_iron"].inventory - (stock - 0.1)).abs() < 1e-9);
    assert_eq!(world.private_credit().sites[BORROWER].prepaid_materials_milli["pig_iron"], 100);
    bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
}
#[test]
fn private_credit_old_native_save_defaults_and_new_orders_reject_unknown_fields() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("united_states_1900").unwrap();
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let mut old = world.snapshot();
    old["finance"].as_object_mut().unwrap().remove("private_credit");
    old["enterprises"].as_object_mut().unwrap().remove("industry_staffed_positions");
    let mut restored = bootstrap.restore_native(serde_json::from_value(old).unwrap()).unwrap();
    restored.register_commercial_bank(BANK, BankPolicy::default()).unwrap();
    restored.validate_private_credit().unwrap();
    assert!(serde_json::from_value::<PrivateFinanceOrder>(serde_json::json!({
        "kind":"withdraw", "bank":BANK, "depositor":INVESTOR, "amount":1, "create_cash":true
    })).is_err());
}

#[test]
fn private_credit_pending_withdrawal_reserves_cash_and_roundtrips_immediately() {
    let (bootstrap, mut world) = funded_world();
    let depositor = world.player.clone();
    world.deposit_in_bank("pending_deposit", BANK, &depositor, 100).unwrap();
    world.request_bank_withdrawal(BANK, &depositor, 100).unwrap();
    assert_eq!(world.private_credit().banks[BANK].status, BankStatus::Operating);
    assert_eq!(world.ledger.default_account(&world.private_credit().banks[BANK].owner()).unwrap().reserved, 200);
    let mut restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    restored.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(restored.private_credit().banks[BANK].deposit_total(), 0);
    restored.validate_private_credit().unwrap();
}
#[test]
fn private_credit_funded_estate_pays_accrued_interest_before_residual_equity() {
    let (mut credit, mut ledger) = fixture();
    credit.issue(&mut ledger, terms("estate", BORROWER, 3_000), 0).unwrap();
    let customer = ledger.default_account("person:customer").unwrap().account_id.to_owned();
    ledger.transfer("spent_equipment", "account:carnegie_steel", &customer, 3_000, 0, "capital_equipment", "equipment").unwrap();
    for day in 1..=60 {
        credit.service(&mut ledger, day).unwrap();
        credit.open_insolvencies(&ledger, day);
    }
    ledger.transfer("estate_purchase", &customer, "account:carnegie_steel", 5_000, 60 * MINUTES_PER_DAY, "asset_trade", BORROWER).unwrap();
    let before = ledger.cash_conservation();
    credit.distribute_estate(&mut ledger, BORROWER, 60, true).unwrap();
    assert_eq!(credit.loans["estate"].paid_principal, 3_000);
    assert_eq!(credit.loans["estate"].paid_interest, 49);
    assert_eq!(credit.banks[BANK].capital(), 20_049);
    assert_eq!(ledger.default_account("firm:carnegie_steel").unwrap().cash, 1_951);
    assert_eq!(ledger.cash_conservation(), before);
}
#[test]
fn private_credit_resolved_estate_keeps_sweeping_late_deposit_returns() {
    let (mut credit, mut ledger) = fixture();
    credit.issue(&mut ledger, terms("late_deposit", BORROWER, 3_000), 0).unwrap();
    let customer = ledger.default_account("person:customer").unwrap().account_id.to_owned();
    ledger.transfer("operating_expense", "account:carnegie_steel", &customer, 3_000, 0, "service_fee", "operations").unwrap();
    for day in 1..=60 {
        credit.service(&mut ledger, day).unwrap();
        credit.open_insolvencies(&ledger, day);
    }
    credit.distribute_estate(&mut ledger, BORROWER, 60, true).unwrap();
    credit.cases.get_mut(BORROWER).unwrap().resolved_day = Some(60);
    credit.sites.get_mut(BORROWER).unwrap().status = EnterpriseStatus::Closed;
    // The depositor bank's actual payout has reached this already closed estate.
    ledger.transfer("returned_frozen_deposit", &customer, "account:carnegie_steel", 1_000,
        61 * MINUTES_PER_DAY, "bank_withdrawal", "frozen_deposit").unwrap();
    let before = ledger.cash_conservation();
    credit.sweep_resolved_estates(&mut ledger, 61).unwrap();
    assert_eq!(credit.loans["late_deposit"].written_off, 2_000);
    assert_eq!(credit.cases[BORROWER].principal_recovered, 1_000);
    assert_eq!(credit.banks[BANK].capital(), 18_000);
    assert_eq!(ledger.default_account("firm:carnegie_steel").unwrap().cash, 0);
    assert_eq!(ledger.cash_conservation(), before);
}

#[test]
fn bank_assets_follow_paid_capital_and_returned_equity() {
    use crate::org_core::Power;
    let (_, mut world) = funded_world();
    let id = world.org_registry.reporting_row(BANK).unwrap().id().clone();
    let total = world.private_credit().banks[BANK].capital_paid;
    let account = &world.private_credit().banks[BANK].account;
    let subscribed = world.private_credit().flows.values()
        .filter(|flow| &flow.to == account && flow.kind == "bank_capital")
        .map(|flow| {
            let receipt = world.ledger.payment(&flow.id).unwrap();
            assert_eq!(receipt.amount, flow.amount);
            receipt.amount
        }).sum::<i64>();
    assert_eq!(subscribed, total, "this bank received subscriptions only");
    let votes = world.constituency(&id, Power::Capital);
    assert_eq!(votes.iter().map(|(_, n)| *n).sum::<u64>(), total as u64);
    assert!(world.council_access(&id) >= 75);
    let assets = world.council_assets(&id);
    let currency = world.organization_currency(BANK);
    let capital_line = |returned| format!("银行认购股本 {}    救助出资 {}（无票权）    清退实付 {}",
        currency.amount(subscribed), currency.amount(0), currency.amount(returned));
    assert!(assets.contains(&capital_line(0)), "{assets:?}");
    assert_eq!(assets.iter().filter(|s| s.starts_with("资本事项票权")).count(), votes.len());
    let before = world.ledger.cash_conservation();
    world.wind_down_commercial_bank(BANK).unwrap();
    world.finance.private_credit.settle_withdrawals(&mut world.ledger, BANK, 0).unwrap();
    let bank = &world.private_credit().banks[BANK];
    assert_eq!(bank.status, BankStatus::Closed);
    assert!(bank.equity_returned > 0);
    assert_eq!(world.ledger.cash_conservation(), before);
    assert!(world.council_access(&id) >= 75);
    let assets = world.council_assets(&id);
    assert!(assets.contains(&capital_line(bank.equity_returned)), "{assets:?}");
    assert!(assets.iter().any(|s| s.contains("当前无有效资本票权")));
    assert!(!assets.iter().any(|s| s.starts_with("资本事项票权")));
}

#[test]
fn private_credit_solvent_bank_wind_down_returns_shareholder_capital() {
    let (mut credit, mut ledger) = fixture();
    credit.fund(&mut ledger, "deposit", BANK, INVESTOR, 10_000, 0, true, false).unwrap();
    let before = ledger.cash_conservation();
    assert!(ledger.bond_investor(&credit.banks[BANK].owner()).is_none(), "bank cash cannot bypass its regulated credit book");
    credit.banks.get_mut(BANK).unwrap().status = BankStatus::WindingDown;
    credit.settle_withdrawals(&mut ledger, BANK, 1).unwrap();
    assert_eq!(credit.banks[BANK].status, BankStatus::Closed);
    assert_eq!(credit.banks[BANK].equity_returned, 20_000);
    assert_eq!(credit.banks[BANK].capital(), 0);
    assert_eq!(ledger.default_account(INVESTOR).unwrap().cash, 100_000);
    assert_eq!(ledger.default_account(&credit.banks[BANK].owner()).unwrap().cash, 0);
    assert_eq!(ledger.cash_conservation(), before);
}

#[test]
fn private_credit_enrollment_retains_observed_preloan_workers() {
    let (bootstrap, mut world) = funded_world();
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let staffed = world.enterprises.industry_staffed_positions["firm:carnegie_steel"];
    assert!(staffed > 0);
    world.request_enterprise_loan(terms("existing_factory", BORROWER, 1_000)).unwrap();
    assert_eq!(world.private_credit().sites[BORROWER].staffed_positions, staffed);
    bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    let mut invalid = world.snapshot();
    invalid["enterprises"]["industry_staffed_positions"]["firm:carnegie_steel"] = serde_json::json!(i64::MAX);
    assert!(bootstrap.restore_native(serde_json::from_value(invalid).unwrap()).is_err());
}

#[test]
fn private_credit_liquidation_clears_sub_minor_unit_stock_without_minting_cash() {
    let (_, mut world) = funded_world();
    let plant = world.enterprise_opening.industry["firm:carnegie_steel"].clone();
    let center = world.credit_center(&plant).unwrap();
    world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("pig_iron").unwrap().set_price(100.);
    let before = world.ledger.cash_conservation();
    let stock = world.macro_economy.local[&center].goods["pig_iron"].inventory;
    let result = world.macro_economy.credit_liquidation_sale(&plant.polity, &center, "pig_iron", 1, &mut world.ledger,
        |_, _, _, _| panic!("a sub-minor-unit lot cannot create a cash receipt")).unwrap();
    assert_eq!(result, (1, 0)); // One thousandth at a 70-minor-unit price is below one minor unit.
    assert!((world.macro_economy.local[&center].goods["pig_iron"].inventory - stock - 0.001).abs() < 1e-9);
    assert_eq!(world.ledger.cash_conservation(), before);
}

#[test]
fn private_credit_failed_second_recovery_preserves_the_whole_waterfall() {
    let (mut credit, mut ledger) = fixture();
    for id in ["a", "b"] {
        credit.issue(&mut ledger, terms(id, BORROWER, 2_000), 0).unwrap();
    }
    let customer = ledger.default_account("person:customer").unwrap().account_id.to_owned();
    ledger.transfer("inputs", "account:carnegie_steel", &customer, 4_000, 0, "goods", BORROWER).unwrap();
    for day in 1..=60 {
        credit.service(&mut ledger, day).unwrap();
        credit.open_insolvencies(&ledger, day);
    }
    let minute = 60 * MINUTES_PER_DAY;
    ledger.transfer("sale", &customer, "account:carnegie_steel", 1_001, minute, "asset_trade", BORROWER).unwrap();
    // Reject the second receipt in the ledger itself, after the first leg
    // passed validation. Neither the bank nor the estate may advance.
    let clean = ledger.snapshot();
    ledger.transfer("private_credit:recovery:b:60:1", &customer, "account:carnegie_steel", 1,
        minute, "goods", BORROWER).unwrap();
    let before = ledger.snapshot();
    let state = serde_json::to_value(&credit).unwrap();
    assert!(credit.distribute_estate(&mut ledger, BORROWER, 60, true).is_err());
    assert_eq!(ledger.snapshot(), before);
    assert_eq!(serde_json::to_value(&credit).unwrap(), state);

    let mut ledger = Ledger::restore(&clean, true).unwrap();
    let supply = ledger.cash_conservation();
    credit.distribute_estate(&mut ledger, BORROWER, 60, true).unwrap();
    assert_eq!((credit.loans["a"].paid_principal, credit.loans["b"].paid_principal), (501, 500));
    assert_eq!(credit.banks[BANK].principal_written_off, 2_999);
    assert_eq!(credit.banks[BANK].interest_received, 0);
    assert_eq!(ledger.cash_conservation(), supply);
}

#[test]
fn private_credit_native_bad_debt_conserves_market_cash_and_replays_once() {
    const FIRM: &str = "firm:carnegie_steel";
    const LOAN: &str = "working_default";
    // A new licence isolates the 14,000 base for the single-borrower limit
    // without disturbing any opening bank or its depositors.
    const LENDER: &str = "organization:civic_us_standard";
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("united_states_1900").unwrap();
    world.register_commercial_bank(LENDER, BankPolicy::default()).unwrap();
    subscribe_seven(&mut world, LENDER);
    assert_eq!(world.private_credit().banks[LENDER].capital(), 14_000);
    spend_opening_cash(&mut world, FIRM);
    let plant = world.enterprise_opening.industry[FIRM].clone();
    let center = world.credit_center(&plant).unwrap();
    let market = world.macro_economy.markets()[&plant.polity].id.clone();
    let audit = |w: &InitialWorld, stage: &str| {
        let (cash, budget) = w.ledger.cash_conservation();
        assert_eq!(cash, budget, "{stage}");
        let bank = &w.private_credit().banks[LENDER];
        let loan = w.private_credit().loans.get(LOAN);
        let outstanding = loan.map_or(0, |l| l.remaining_principal);
        let bank_cash = bank.balance(&w.ledger).unwrap().cash;
        assert_eq!(bank_cash + outstanding, bank.capital() + bank.deposit_total());
        println!("{stage}: cash={cash} budget={budget} gap={} bank={bank_cash} firm={} principal={outstanding} recovered={} loss={} capital={} market={} producer={}",
            cash - budget, w.ledger.default_account(FIRM).unwrap().cash, loan.map_or(0, |l| l.paid_principal),
            bank.principal_written_off, bank.capital(), w.ledger.market_cash(&market), w.macro_economy.local[&center].producer_cash);
    };
    let reload = |w: &InitialWorld| {
        let restored = bootstrap.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(restored.private_credit()).unwrap(), serde_json::to_value(w.private_credit()).unwrap());
        assert_eq!(restored.ledger.snapshot(), w.ledger.snapshot());
        assert_eq!(restored.macro_economy.local[&center].producer_cash, w.macro_economy.local[&center].producer_cash);
        restored
    };
    audit(&world, "opening");
    let supply = world.ledger.cash_conservation();
    let receipts = world.ledger.market_cash(&market);
    world.request_enterprise_loan(LoanOrder { period_days: 1, periods: 1, annual_rate_bp: 3_000,
        lender: LENDER.into(), purpose: LoanPurpose::WorkingCapital, ..terms(LOAN, BORROWER, 2_500) }).unwrap();
    audit(&world, "issued");
    assert_eq!(world.ledger.default_account(FIRM).unwrap().cash, 2_500);
    world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("pig_iron").unwrap().set_price(25_000.);
    world.invest_enterprise_loan("iron_invoice", LOAN, "pig_iron", 100).unwrap();
    assert_eq!(world.ledger.default_account(FIRM).unwrap().cash, 0);
    assert_eq!(world.ledger.market_cash(&market), receipts + 2_500);
    assert_eq!(world.ledger.cash_conservation(), supply);
    audit(&world, "inputs");
    for day in 1..=3 {
        for good in plant.outputs.keys() {
            world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
        }
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.clock.current_day(), day);
        assert_eq!(world.private_credit().loans[LOAN].first_overdue_day, Some(1));
        audit(&world, "arrears");
    }
    legacy_administration(&mut world,BORROWER);
    assert_eq!(world.private_credit().sites[BORROWER].status, EnterpriseStatus::Administration);
    assert_eq!(world.private_credit().banks[LENDER].status, BankStatus::CreditRestricted);
    assert_eq!(world.private_credit().loans[LOAN].accrued_interest, 6);
    world = reload(&world);
    world.begin_enterprise_liquidation(BORROWER).unwrap();
    let local = world.macro_economy.local.get_mut(&center).unwrap();
    let lots = [("pig_iron", 224_100), ("coke", 56_000), ("limestone", 28_000), ("machinery", 2_000)];
    let stocks = lots.map(|(good, _)| {
        let stock = local.goods.get_mut(good).unwrap();
        stock.set_price(5.);
        stock.inventory
    });
    // The four lots cost 784 + 196 + 98 + 7. Only the part not covered
    // by unencumbered market cash can convert backing into ledger cash.
    let producer = local.producer_cash;
    let cash = world.ledger.cash_conservation().0;
    let receipts = world.ledger.market_cash(&market);
    let backing = world.macro_economy.markets()[&plant.polity].convertible();
    let free = world.macro_economy.trade_budget(&plant.polity, &world.ledger) - backing;
    let conversion = (1_085 - free).max(0);
    assert!(conversion <= backing);
    assert!(world.liquidate_enterprise_assets(BORROWER, BORROWER, 3).unwrap());
    for ((good, milli), stock) in lots.into_iter().zip(stocks) {
        assert!((world.macro_economy.local[&center].goods[good].inventory - stock - f64::from(milli) / 1_000.).abs() < 1e-8);
    }
    assert_eq!(world.ledger.market_cash(&market), receipts - free.min(1_085));
    assert_eq!(backing - world.macro_economy.markets()[&plant.polity].convertible(), conversion);
    assert_eq!(world.ledger.cash_conservation().0 - cash, i128::from(conversion));
    assert_eq!(producer - world.macro_economy.local[&center].producer_cash, 1_085.);
    assert_eq!(world.ledger.default_account(FIRM).unwrap().cash, 1_085);
    audit(&world, "sold");
    world = reload(&world);
    assert!(world.liquidate_enterprise_assets(BORROWER, BORROWER, 2).is_err());
    let sold = world.ledger.snapshot();
    assert!(world.liquidate_enterprise_assets(BORROWER, BORROWER, 3).unwrap());
    assert_eq!(world.ledger.snapshot(), sold);
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    audit(&world, "closed");
    let credit = world.private_credit();
    let loan = &credit.loans[LOAN];
    let case = &credit.cases[BORROWER];
    assert_eq!(case.resolved_day, Some(4));
    assert_eq!(credit.sites[BORROWER].status, EnterpriseStatus::Closed);
    assert_eq!((case.proceeds, case.principal_recovered, case.principal_written_off), (1_085, 1_085, 1_415));
    assert!(loan.closed);
    assert_eq!((loan.remaining_principal, loan.written_off, loan.paid_interest), (0, 1_415, 0));
    assert_eq!(credit.banks[LENDER].principal_written_off, 1_415);
    assert_eq!(credit.banks[LENDER].capital(), 12_585);
    assert_eq!(world.ledger.default_account(FIRM).unwrap().cash, 0);
    let mut corrupted = world.snapshot();
    corrupted["finance"]["private_credit"]["loans"][LOAN]["closed"] = serde_json::json!(false);
    assert!(bootstrap.restore_native(serde_json::from_value(corrupted).unwrap()).is_err());
    world = reload(&world);
    let closed = serde_json::to_value(world.private_credit()).unwrap();
    let ledger = world.ledger.snapshot();
    for _ in 0..32 {
        world.service_private_credit().unwrap();
        world.finance.private_credit.distribute_estate(&mut world.ledger, BORROWER, 4, true).unwrap();
        assert!(world.liquidate_enterprise_assets(BORROWER, BORROWER, 4).unwrap());
    }
    assert_eq!(world.ledger.snapshot(), ledger);
    assert_eq!(serde_json::to_value(world.private_credit()).unwrap(), closed);
    audit(&world, "replay");
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    audit(&world, "next_day");
    assert_eq!(world.private_credit().cases[BORROWER].principal_written_off, 1_415);
    assert_eq!(world.private_credit().banks[LENDER].capital(), 12_585);
    // Let the separate banking panic run its seven recovery days (4..=10).
    // Once lending resumes, the 20% limit permits 2,517 instead of 2,800.
    for _ in 6..=10 {
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let (cash, budget) = world.ledger.cash_conservation();
        assert_eq!(cash, budget);
    }
    assert!(!world.crisis_bank_restricted(LENDER));
    let before = world.ledger.snapshot();
    let offer = |id, amount| LoanOrder { lender: LENDER.into(), ..terms(id, "organization:fried_krupp", amount) };
    assert!(world.request_enterprise_loan(offer("over_limit", 2_518)).is_err());
    assert_eq!(world.ledger.snapshot(), before);
    world.request_enterprise_loan(offer("at_limit", 2_517)).unwrap();
    assert_eq!(world.private_credit().loans["at_limit"].remaining_principal, 2_517);
    assert_eq!(world.private_credit().banks[LENDER].balance(&world.ledger).unwrap().cash, 10_068);
    let (cash, budget) = world.ledger.cash_conservation();
    assert_eq!(cash, budget);
    world.validate_private_credit().unwrap();
}

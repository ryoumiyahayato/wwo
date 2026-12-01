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
    assert!(world.organization_can_manage(BORROWER, &owner));
    world.request_enterprise_loan(terms("rights", BORROWER, 1_000)).unwrap();
    // Exercise authority at each state independently of the default timer.
    for status in [EnterpriseStatus::Administration, EnterpriseStatus::Acquired,
        EnterpriseStatus::Liquidating, EnterpriseStatus::Closed] {
        world.finance.private_credit.sites.get_mut(BORROWER).unwrap().status = status;
        let prior = world.ledger.snapshot();
        assert!(!world.organization_can_manage(BORROWER, &owner));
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

fn funded_world() -> (WorldBootstrap, InitialWorld) {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("united_states_1900").unwrap();
    world.register_commercial_bank(BANK, BankPolicy::default()).unwrap();
    let people: Vec<_> = world.named_people().filter_map(|id| world.ledger.default_account(id)
        .filter(|b| b.available >= 2_000).map(|_| id.to_owned())).take(7).collect();
    assert_eq!(people.len(), 7);
    for (i, person) in people.iter().enumerate() {
        world.subscribe_bank_capital(&format!("opening_subscription:{i}"), BANK, person, 2_000).unwrap();
    }
    (bootstrap, world)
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
    let mut order = terms("deposited_loan", BORROWER, 1_000);
    order.period_days = 1;
    order.periods = 2;
    world.request_enterprise_loan(order).unwrap();
    world.deposit_in_bank("parked_working_cash", BANK, "firm:carnegie_steel", 1_000).unwrap();
    world.enterprises.stopped.insert("firm:carnegie_steel".into());
    for _ in 0..2 { world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap(); }
    assert_eq!(world.private_credit().loans["deposited_loan"].paid_principal, 1_000);
    assert!(world.private_credit().loans["deposited_loan"].closed);
    assert!(world.private_credit().cases.is_empty());
    assert_eq!(world.private_credit().banks[BANK].deposit_total(), 0);
    world.validate_private_credit().unwrap();
    bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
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
    world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("pig_iron").unwrap().price_centimes = 100;
    let before = world.ledger.cash_conservation();
    let stock = world.macro_economy.local[&center].goods["pig_iron"].inventory;
    let result = world.macro_economy.credit_liquidation_sale(&plant.polity, &center, "pig_iron", 1,
        |_| panic!("a sub-minor-unit lot cannot create a cash receipt")).unwrap();
    assert_eq!(result, (1, 0)); // One thousandth at a 70-minor-unit price is below one minor unit.
    assert!((world.macro_economy.local[&center].goods["pig_iron"].inventory - stock - 0.001).abs() < 1e-9);
    assert_eq!(world.ledger.cash_conservation(), before);
}


#[test]
fn private_credit_paid_takeover_reopens_a_stopped_factory_without_creating_cash() {
    const ACQUIRER: &str = "organization:bethlehem_steel";
    let (bootstrap, mut world) = funded_world();
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let plant = world.enterprise_opening.industry["firm:carnegie_steel"].clone();
    let center = world.credit_center(&plant).unwrap();
    // The first day establishes actual staffed positions and realized profit.
    // Spend that existing cash in the fixture before borrowing. This case tests
    // default and paid acquisition, not a share sale: fabricating a share register
    // would leave an estate beneficiary with no native investment provenance.
    let firm_account = world.ledger.default_account(&plant.firm()).unwrap().account_id.to_owned();
    let recipient = world.ledger.default_account(&world.player).unwrap();
    let recipient_account = recipient.account_id.to_owned();
    let recipient_cash = recipient.available;
    let profit = world.ledger.default_account(&plant.firm()).unwrap().available;
    assert!(profit > 0);
    let before = world.ledger.cash_conservation();
    world.ledger.transfer("takeover_fixture_operating_expense", &firm_account, &recipient_account,
        profit, world.clock.snapshot().total_minutes, "service_fee", "takeover_fixture_expense").unwrap();
    assert_eq!(world.ledger.cash_conservation(), before);
    assert_eq!(world.ledger.default_account(&world.player).unwrap().available, recipient_cash + profit);
    assert_eq!(world.ledger.default_account(&plant.firm()).unwrap().available, 0);

    // Borrow precisely one existing material invoice. A richer first-day firm
    // must not imply that its local market holds enough stock to absorb all of
    // its cash; quotes, stock and the real investment ledger remain authoritative.
    let (good, quantity, principal) = plant.inputs.keys().find_map(|good| {
        let stock = world.macro_economy.local[&center].goods[good];
        let quantity = (stock.inventory * 1000.).floor().min(1000.) as i64;
        if quantity <= 0 { return None; }
        world.macro_economy.credit_spot_quote(&plant.polity, &center, good, quantity)
            .ok().filter(|(_, bill)| (1..=1_000).contains(bill))
            .map(|(_, bill)| (good.clone(), quantity, bill))
    }).expect("the real local market must offer a funded input for the default fixture");
    let mut order = terms("takeover_working_capital", BORROWER, principal);
    order.purpose = LoanPurpose::WorkingCapital;
    order.period_days = 1;
    order.periods = 1;
    world.request_enterprise_loan(order).unwrap();
    let stock = world.macro_economy.local[&center].goods[&good].inventory;
    let before = world.ledger.cash_conservation();
    world.invest_enterprise_loan("takeover_materials", "takeover_working_capital", &good, quantity).unwrap();
    assert_eq!(world.ledger.cash_conservation(), before);
    assert_eq!(world.macro_economy.local[&center].goods[&good].inventory, stock - quantity as f64 / 1000.);
    assert_eq!(world.private_credit().sites[BORROWER].prepaid_materials_milli[&good], quantity);
    assert_eq!(world.ledger.default_account(&plant.firm()).unwrap().available, 0);
    world.enterprises.set_operating(&plant.firm(), false);
    for _ in 0..3 {
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    }
    assert_eq!(world.private_credit().sites[BORROWER].status, EnterpriseStatus::Administration);
    assert!(world.enterprises.stopped.contains(&plant.firm()));
    assert!(world.private_credit().cases[BORROWER].workers_at_filing > 0);

    let acquirer = world.organization(ACQUIRER).unwrap();
    let acquirer_account = acquirer.account.clone().unwrap();
    let acquirer_firm = acquirer.firm.clone().unwrap();
    let site = &world.private_credit().sites[BORROWER];
    let prior = world.enterprises.industry_batches.as_ref().unwrap()[&plant.firm()];
    let inventory: i128 = plant.inputs.keys().map(|good| {
        let quantity = plant.remaining_material_milli(good, prior)
            + site.prepaid_materials_milli.get(good).copied().unwrap_or(0);
        i128::from(quantity) * i128::from(world.macro_economy.local[&center].goods[good].price_centimes) * 7 / 10_000
    }).sum();
    let price = (i128::from(site.equipment_value) * 4 / 10 + inventory) as i64;
    let needed = price + price / 4;
    // Fixture subscriptions transfer existing private savings and unborrowed
    // retained earnings. Named households alone need not hold a plant's purchase
    // price; the historical peer enterprises also have real private cash.
    // The acquisition price, 25% buffer and estate waterfall remain native.
    let subscription_cash = world.ledger.cash_conservation();
    let mut remaining = (needed - world.ledger.default_account(&acquirer_firm).unwrap().available).max(0);
    let donors: Vec<_> = world.named_people()
        .chain(world.enterprise_opening.industry.keys().map(String::as_str))
        .filter(|owner| *owner != acquirer_firm && *owner != plant.firm())
        .filter(|owner| !world.private_credit().sites.values().any(|site| site.firm == *owner
            && world.private_credit().loans.values().any(|loan| loan.order.borrower == site.organization && !loan.closed)))
        .filter_map(|owner| {
            let balance = world.ledger.default_account(owner)?;
            (balance.available > 0).then(|| (balance.account_id.to_owned(), balance.available))
        }).collect();
    for (index, (from, available)) in donors.into_iter().enumerate() {
        if remaining == 0 { break; }
        let amount = remaining.min(available);
        world.ledger.transfer(&format!("takeover_subscription:{index}"), &from, &acquirer_account,
            amount, world.clock.snapshot().total_minutes, "equity_issue", ACQUIRER).unwrap();
        remaining -= amount;
    }
    assert_eq!(remaining, 0, "the acquisition must be financed by existing private cash");
    assert_eq!(world.ledger.cash_conservation(), subscription_cash);
    let before = world.ledger.cash_conservation();
    world.acquire_insolvent_enterprise(BORROWER, ACQUIRER).unwrap();
    assert_eq!(world.ledger.cash_conservation(), before);
    assert_eq!(world.private_credit().sites[BORROWER].status, EnterpriseStatus::Acquired);
    assert!(!world.enterprises.stopped.contains(&plant.firm()),
        "the failed operator's stop decision must not permanently bind a funded successor");
    let paid = world.ledger.snapshot();
    let retained = world.private_credit().cases[BORROWER].workers_retained;
    world.acquire_insolvent_enterprise(BORROWER, ACQUIRER).unwrap();
    assert!(world.organization("organization:fried_krupp").is_some());
    assert!(world.acquire_insolvent_enterprise(BORROWER, "organization:fried_krupp").is_err());
    assert!(world.expand_with_retained_earnings("takeover_rejected_expansion", BORROWER).is_err());
    assert_eq!(world.ledger.snapshot(), paid,
        "replaying an acquisition or rejecting unsupported repeat acquisition/expansion cannot spend again");
    assert_eq!(world.private_credit().cases[BORROWER].workers_retained, retained);
    world.validate_private_credit().unwrap();
    let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    // Reopening an operating site does not override genuine prices, demand,
    // inputs or available labor. Keep the production assertion strong and report
    // the actual shift preconditions, instead of silently forcing a batch.
    let production_conditions = |world: &crate::formal_bootstrap::InitialWorld| {
        let prior = world.enterprises.industry_batches.as_ref().unwrap()[&plant.firm()];
        let state = &world.private_credit().sites[BORROWER];
        let current = plant.financed(state, prior);
        let local = &world.macro_economy.local[&center];
        let minute = world.clock.snapshot().total_minutes;
        let paid = world.paid_investment_orders(minute, minute + MINUTES_PER_DAY).unwrap();
        let crew = world.macro_economy.industrial_crew_per_batch(&current,
            world.catchment_productivity(&plant.polity, &center),
            world.dynamic_crises.industry_bonus(&state.operator));
        let wage_bp = world.dynamic_crises.wage_bp(plant.district_id, world.clock.current_day());
        let wages = world.macro_economy.industrial_wage_bill(&current, crew, wage_bp);
        let value = |rows: &BTreeMap<String, i64>| rows.iter().map(|(good, quantity)| {
            local.goods[good].price_centimes as f64 * *quantity as f64 / 1000.
        }).sum::<f64>();
        let revenue = value(&current.outputs);
        let material_cost = value(&current.inputs);
        let outputs: Vec<_> = current.outputs.iter().map(|(good, quantity)| {
            let row = &local.goods[good];
            let paid_orders = paid.get(&center).and_then(|goods| goods.get(good)).copied().unwrap_or(0.);
            let orders = row.demanded + row.exports
                + local.input_orders.get(good).copied().unwrap_or(0.)
                + local.export_bids.get(good).copied().unwrap_or(0.) + paid_orders;
            let target_days = world.macro_economy.bulk_terms(good).map(|terms| terms.1);
            serde_json::json!({
                "commodity": good, "units_per_batch": *quantity as f64 / 1000.,
                "price": row.price_centimes, "inventory": row.inventory,
                "daily_orders": orders, "paid_orders": paid_orders, "target_days": target_days,
                "stock_gap": target_days.map(|days| orders * days - row.inventory),
            })
        }).collect();
        let inputs: Vec<_> = current.inputs.iter().map(|(good, quantity)| {
            let row = &local.goods[good];
            serde_json::json!({
                "commodity": good, "required_milli_per_batch": quantity,
                "owned_material_milli": current.remaining_material_milli(good, prior),
                "market_inventory_milli": (row.inventory * 1000.).floor(),
                "price": row.price_centimes,
            })
        }).collect();
        let signal = world.industrial_opportunity(&plant).map(|signal| serde_json::json!({
            "margin": signal.margin, "gap": signal.gap,
            "expansion_feasible": signal.feasible, "glut": signal.glut,
        }));
        serde_json::json!({
            "day": world.clock.current_day(), "center": center, "completed_batches": prior,
            "status": state.status, "stopped": world.enterprises.stopped.contains(&plant.firm()),
            "capacity": current.daily_capacity, "crew_per_batch": crew,
            "retained_workers": world.private_credit().cases[BORROWER].workers_retained,
            "producer_cash": local.producer_cash, "revenue_per_batch": revenue,
            "material_cost_per_batch": material_cost, "wages_per_batch": wages,
            "margin_per_batch": revenue - material_cost - wages,
            "outputs": outputs, "inputs": inputs, "signal": signal,
        })
    };
    // This regression tests whether the paid successor can operate the site.
    // The opening economy can legitimately have zero steel orders and a loss
    // on day five. Establish one explicit, profitable wholesale order in the
    // test fixture; it must still be financed by the existing producer cash,
    // use real retained/market inputs, pay wages and create the actual batch.
    // These are quoted market conditions, never a grant or a production result.
    let prior = world.enterprises.industry_batches.as_ref().unwrap()[&plant.firm()];
    let current = plant.financed(&world.private_credit().sites[BORROWER], prior);
    assert_eq!(current.outputs.len(), 1, "this controlled quote is for a single-output steelworks");
    let crew = world.macro_economy.industrial_crew_per_batch(&current,
        world.catchment_productivity(&plant.polity, &center),
        world.dynamic_crises.industry_bonus(ACQUIRER));
    let wages = world.macro_economy.industrial_wage_bill(&current, crew,
        world.dynamic_crises.wage_bp(plant.district_id, world.clock.current_day()));
    let materials: f64 = current.inputs.iter().map(|(good, quantity)| {
        world.macro_economy.local[&center].goods[good].price_centimes as f64 * *quantity as f64 / 1000.
    }).sum();
    let (output, per_batch) = current.outputs.iter().next().unwrap();
    let units = *per_batch as f64 / 1000.;
    let quote = ((materials + wages) * 1.25 / units).ceil() as i64;
    assert!(quote as f64 * units > materials + wages, "the explicit test order must fund profitable production");
    let days = world.macro_economy.commodity_target_stock_days(output).unwrap().max(1.);
    let existing_cash = world.macro_economy.local[&center].producer_cash;
    assert!(existing_cash > quote as f64 * units);
    let existing_inventory = world.macro_economy.local[&center].goods[output].inventory;
    let row = world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(output).unwrap();
    row.price_centimes = quote;
    row.demanded = (row.inventory + units) / days;
    assert!(row.demanded * days - row.inventory + 1e-9 >= units);
    assert_eq!(row.inventory, existing_inventory, "a quote cannot create or discard stock");
    assert_eq!(world.macro_economy.local[&center].producer_cash, existing_cash);
    let before = world.enterprises.industry_batches.as_ref().unwrap()[&plant.firm()];
    let opening_conditions = production_conditions(&world);
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(world.enterprises.industry_batches.as_ref().unwrap()[&plant.firm()] > before,
        "the acquired factory must resume actual native production, subject to its existing inputs; before={opening_conditions}; after={}",
        production_conditions(&world));
}


#[test]
fn paid_investment_demand_is_dated_once_and_relief_does_not_duplicate_household_needs() {
    let (bootstrap, mut world) = funded_world();
    let borrower = "organization:fried_krupp";
    world.request_enterprise_loan(terms("demand_machine", borrower, 2_800)).unwrap();
    world.invest_enterprise_loan("demand_machine_purchase", "demand_machine", "machinery", 1_000).unwrap();
    let plant = world.enterprise_opening.industry["firm:fried_krupp"].clone();
    let center = world.credit_center(&plant).unwrap();
    let expected = BTreeMap::from([(center.clone(), BTreeMap::from([("machinery".into(), 1.)]))]);
    let cash = world.ledger.cash_conservation();
    assert_eq!(world.paid_investment_orders(0, MINUTES_PER_DAY).unwrap(), expected);
    assert!(world.paid_investment_orders(0, 0).unwrap().is_empty(),
        "an exact-boundary purchase belongs to the following day's settlement");
    assert!(world.paid_investment_orders(MINUTES_PER_DAY, 2 * MINUTES_PER_DAY).unwrap().is_empty());

    world.invest_enterprise_loan("demand_machine_purchase", "demand_machine", "machinery", 1_000).unwrap();
    assert_eq!(world.paid_investment_orders(0, MINUTES_PER_DAY).unwrap(), expected,
        "retrying the paid investment ID cannot create another replenishment order");

    let market = world.macro_economy.markets()[&plant.polity].id.clone();
    let (_, bill) = world.macro_economy.credit_spot_quote(&plant.polity, &center, "wheat", 1_000).unwrap();
    let payer = world.named_people().find(|person| world.ledger.default_account(person)
        .is_some_and(|account| account.available >= bill)).unwrap().to_owned();
    let ledger = &mut world.ledger;
    world.macro_economy.procure_crisis_relief(&plant.polity, &center, "wheat", 1_000, false,
        |amount| ledger.buy_from_market(&payer, &market, "demand_relief", amount, 0)).unwrap();
    assert_eq!(world.paid_investment_orders(0, MINUTES_PER_DAY).unwrap(), expected,
        "the shared credit_purchase helper must not turn relief into extra business demand");
    assert_eq!(world.ledger.cash_conservation(), cash);

    let saved = world.snapshot();
    let restored = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
    assert_eq!(restored.paid_investment_orders(0, MINUTES_PER_DAY).unwrap(), expected);
    assert!(restored.paid_investment_orders(MINUTES_PER_DAY, 2 * MINUTES_PER_DAY).unwrap().is_empty());
}

#[test]
fn paid_materials_make_one_replenishment_order_without_reposting_factory_inputs() {
    let (_, mut world) = funded_world();
    let borrower = "organization:fried_krupp";
    let plant = world.enterprise_opening.industry["firm:fried_krupp"].clone();
    let center = world.credit_center(&plant).unwrap();
    let good = plant.inputs.keys().find(|good| world.macro_economy
        .credit_spot_quote(&plant.polity, &center, good, 1_000).is_ok_and(|(_, price)| price <= 2_800))
        .unwrap().clone();
    let ordinary_orders = world.macro_economy.local[&center].input_orders.clone();
    let mut loan = terms("demand_materials", borrower, 2_800);
    loan.purpose = LoanPurpose::WorkingCapital;
    world.request_enterprise_loan(loan).unwrap();
    world.invest_enterprise_loan("demand_material_purchase", "demand_materials", &good, 1_000).unwrap();
    let expected = BTreeMap::from([(center.clone(), BTreeMap::from([(good.clone(), 1.)]))]);
    assert_eq!(world.paid_investment_orders(0, MINUTES_PER_DAY).unwrap(), expected);
    assert_eq!(world.macro_economy.local[&center].input_orders, ordinary_orders,
        "purchase records do not also append the same units to yesterday's factory orders");
    assert_eq!(world.private_credit().sites[borrower].prepaid_materials_milli[&good], 1_000);
}

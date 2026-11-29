use super::{private_credit::*, *};
use crate::formal_bootstrap::WorldBootstrap;
use std::collections::BTreeMap;

const BANK: &str = "organization:civic_us_morgan";
const BORROWER: &str = "organization:carnegie_steel";
const INVESTOR: &str = "person:formal_generated_country_fra_0001";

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
        daily_capacity: 2, peak_capacity: 2, equipment_value: 20_000, purchased_materials_milli: BTreeMap::new(),
        prepaid_materials_milli: BTreeMap::new(), disposed_materials_milli: BTreeMap::new(), retained_workers_bp: 10_000,
        employed: 0, staffed_positions: 0, original_equity_extinguished: false, status: EnterpriseStatus::Operating, illiquid_days: 0,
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
    credit.request_withdrawal(BANK, INVESTOR, 10_001).unwrap_err();
    credit.request_withdrawal(BANK, INVESTOR, 10_000).unwrap();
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
    world.request_enterprise_loan(terms("native_expansion", BORROWER, 2_800)).unwrap();
    let plant = world.enterprise_opening.industry["firm:carnegie_steel"].clone();
    let center = world.credit_center(&plant).unwrap();
    let stock = world.macro_economy.local[&center].goods["machinery"].inventory;
    let quote = world.macro_economy.credit_spot_quote(&plant.polity, &center, "machinery", 1_000).unwrap();
    println!("native machinery {:?}, registered named owners {}, stock {}", quote, world.named_people().count(), stock);
    world.invest_enterprise_loan("native_machine", "native_expansion", "machinery", 1_000).unwrap();
    assert_eq!(world.finance.private_credit.sites[BORROWER].daily_capacity, 3);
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
    credit.request_withdrawal(BANK, INVESTOR, 20_000).unwrap();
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
    saved["finance"]["private_credit"]["loans"]["native"]["annual_rate_bp"] = serde_json::json!(10001);
    assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err());
}

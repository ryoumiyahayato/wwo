use super::private_credit::{BankPolicy, BankruptcyCase, EnterpriseStatus, FinancedSite, LoanOrder, LoanPurpose, PrivateCredit};
use super::MINUTES_PER_DAY;
use crate::formal_ledger::Ledger;
use std::collections::BTreeMap;

const BANK: &str = "organization:estate_bank";
const BORROWER: &str = "organization:estate_company";
const FIRM: &str = "firm:estate_company";
const ESTATE_ACCOUNT: &str = "account:estate_company";
const INVESTOR: &str = "person:estate_bank_investor";
const CUSTOMER: &str = "person:estate_customer";
const SUPPLIER: &str = "person:estate_supplier";
const SHAREHOLDER_60: &str = "person:estate_shareholder_a";
const SHAREHOLDER_40: &str = "person:estate_shareholder_b";
const UNRELATED_PERSON: &str = "person:estate_unrelated_manager";
const LOAN: &str = "estate_loan";
const RESOLUTION_DAY: i64 = 365;

fn named_shares() -> BTreeMap<String, u16> {
    BTreeMap::from([(SHAREHOLDER_60.into(), 6_000), (SHAREHOLDER_40.into(), 4_000)])
}

fn cash(ledger: &Ledger, owner: &str) -> i64 {
    ledger.default_account(owner).unwrap().cash
}

fn customer_payment(ledger: &mut Ledger, id: &str, amount: i64, day: i64) {
    let from = ledger.default_account(CUSTOMER).unwrap().account_id.to_owned();
    ledger.transfer(id, &from, ESTATE_ACCOUNT, amount, day * MINUTES_PER_DAY,
        "asset_trade", BORROWER).unwrap();
}

// The financial history is real: the bank advances 100, a supplier receives it,
// and a customer pays 700 for the resolved plant. Only the completed physical
// disposal and the explicit share register are inputs to this finance unit test.
fn resolved_estate(shares: BTreeMap<String, u16>) -> (PrivateCredit, Ledger) {
    let mut ledger = Ledger::initialize_people([
        (INVESTOR, 1_000), (CUSTOMER, 25_000), (SUPPLIER, 0),
        (SHAREHOLDER_60, 0), (SHAREHOLDER_40, 0), (UNRELATED_PERSON, 0),
    ]).unwrap();
    let supply = ledger.cash_conservation();
    ledger.open_firm(FIRM, ESTATE_ACCOUNT, 0).unwrap();
    let mut credit = PrivateCredit::default();
    credit.register_bank(&mut ledger, BANK, BankPolicy::default()).unwrap();
    credit.fund(&mut ledger, "estate_bank_capital", BANK, INVESTOR, 1_000, 0, false, false).unwrap();
    let site: FinancedSite = serde_json::from_value(serde_json::json!({
        "organization": BORROWER, "firm": FIRM, "site": "site:estate_company",
        "operator": BORROWER, "settlement_account": ESTATE_ACCOUNT,
        "daily_capacity": 1, "peak_capacity": 1, "equipment_value": 1_000,
        "purchased_materials_milli": {}, "prepaid_materials_milli": {},
        "disposed_materials_milli": {}, "retained_workers_bp": 10_000,
        "employed": 0, "staffed_positions": 0, "original_equity_extinguished": false,
        "status": "operating", "illiquid_days": 0, "enrolled_day": 0, "baseline_batches": 0
    })).unwrap();
    credit.sites.insert(BORROWER.into(), site);
    credit.issue(&mut ledger, LoanOrder {
        id: LOAN.into(), lender: BANK.into(), borrower: BORROWER.into(), principal: 100,
        annual_rate_bp: 1_000, period_days: 73, periods: 5, purpose: LoanPurpose::WorkingCapital,
    }, 0).unwrap();
    let supplier = ledger.default_account(SUPPLIER).unwrap().account_id.to_owned();
    ledger.transfer("estate_operating_purchase", ESTATE_ACCOUNT, &supplier, 100, 0,
        "goods", BORROWER).unwrap();
    assert_eq!(cash(&ledger, FIRM), 0);

    credit.service(&mut ledger, 73).unwrap();
    for day in RESOLUTION_DAY - 29..RESOLUTION_DAY {
        credit.service(&mut ledger, day).unwrap();
        assert!(credit.filings_if_short(day).is_empty());
        assert!(credit.open_insolvencies(&ledger, day).is_empty());
    }
    credit.service(&mut ledger, RESOLUTION_DAY).unwrap();
    // A full year at 10% on the unpaid 100 contractually owes 10, independently
    // of the production interest/apportionment helpers.
    assert_eq!(credit.loans[LOAN].accrued_interest, 10);
    assert_eq!(credit.loans[LOAN].paid_interest, 0);
    assert_eq!(credit.loans[LOAN].remaining_principal, 100);
    assert!(credit.filings_if_short(RESOLUTION_DAY).iter().any(|id| id.as_str() == BORROWER));
    assert!(credit.filings_if_short(RESOLUTION_DAY + 1).is_empty());
    assert_eq!(credit.open_insolvencies(&ledger, RESOLUTION_DAY), vec![BORROWER.to_owned()]);
    customer_payment(&mut ledger, "estate_asset_sale", 700, RESOLUTION_DAY);
    let case = credit.cases.get_mut(BORROWER).unwrap();
    case.equity_snapshot = Some(shares);
    case.proceeds = 700;
    case.resolved_day = Some(RESOLUTION_DAY);
    let site = credit.sites.get_mut(BORROWER).unwrap();
    site.status = EnterpriseStatus::Closed;
    site.daily_capacity = 0;
    site.equipment_value = 0;
    site.original_equity_extinguished = true;
    assert_eq!(cash(&ledger, CUSTOMER), 24_300);
    assert_eq!(cash(&ledger, SUPPLIER), 100);
    assert_eq!(ledger.cash_conservation(), supply);
    (credit, ledger)
}

fn round_trip(credit: &PrivateCredit, ledger: &Ledger) -> (PrivateCredit, Ledger) {
    let credit_state = serde_json::to_value(credit).unwrap();
    let ledger_state = ledger.snapshot();
    let restored_credit: PrivateCredit = serde_json::from_value(credit_state.clone()).unwrap();
    let restored_ledger = Ledger::restore(&ledger_state, true).unwrap();
    assert_eq!(serde_json::to_value(&restored_credit).unwrap(), credit_state);
    assert_eq!(restored_ledger.snapshot(), ledger_state);
    (restored_credit, restored_ledger)
}

#[test]
fn mixed_estate_returns_only_the_anonymous_fraction_to_escrow() {
    use crate::formal_bootstrap::market_party::OrgId;
    let fund = OrgId::new("organization:estate_guild").unwrap();
    let (mut credit, mut ledger) = resolved_estate(BTreeMap::new());
    let supply = ledger.cash_conservation();
    ledger.open_org_fund(&fund).unwrap();
    credit.cases.get_mut(BORROWER).unwrap().par_subscriptions =
        Some((400, BTreeMap::from([(fund.as_str().to_owned(), 100)])));
    credit.distribute_estate(&mut ledger, BORROWER, RESOLUTION_DAY, true).unwrap();
    credit.sweep_resolved_estates(&mut ledger, RESOLUTION_DAY).unwrap();
    let (mut credit, mut ledger) = round_trip(&credit, &ledger);
    credit.sweep_resolved_estates(&mut ledger, RESOLUTION_DAY + 1).unwrap();
    // 700 in cash, less principal and interest 110. The association
    // subscribed 100 of 500, leaving four fifths for the historical pool.
    assert_eq!(credit.cases[BORROWER].unclaimed_equity, 472);
    assert_eq!(credit.cases[BORROWER].equity_returned, 118);
    assert_eq!(ledger.org_fund(&fund).unwrap().cash, 118);
    assert_eq!(cash(&ledger, &format!("firm:estate_equity:{BORROWER}")), 472);
    assert_eq!(cash(&ledger, UNRELATED_PERSON), 0);
    assert_eq!(ledger.cash_conservation(), supply);
}

#[test]
fn resolved_estate_pays_contractual_debt_then_exact_shareholder_residue_once() {
    let (mut credit, mut ledger) = resolved_estate(named_shares());
    let supply = ledger.cash_conservation();
    credit.distribute_estate(&mut ledger, BORROWER, RESOLUTION_DAY, true).unwrap();
    assert_eq!(credit.loans[LOAN].paid_principal, 100);
    assert_eq!(credit.loans[LOAN].paid_interest, 10);
    assert_eq!(credit.banks[BANK].interest_received, 10);
    assert_eq!(cash(&ledger, &credit.banks[BANK].owner()), 1_010);
    assert_eq!(cash(&ledger, FIRM), 590);
    assert_eq!(cash(&ledger, SHAREHOLDER_60), 0);
    assert_eq!(cash(&ledger, SHAREHOLDER_40), 0);

    credit.sweep_resolved_estates(&mut ledger, RESOLUTION_DAY).unwrap();
    assert_eq!(cash(&ledger, SHAREHOLDER_60), 354);
    assert_eq!(cash(&ledger, SHAREHOLDER_40), 236);
    assert_eq!(cash(&ledger, FIRM), 0);
    assert_eq!(credit.cases[BORROWER].equity_returned, 590);
    assert_eq!(credit.cases[BORROWER].unclaimed_equity, 0);
    assert_eq!(ledger.personal_receipts(SHAREHOLDER_60)
        .filter(|receipt| receipt.incoming && receipt.reference == BORROWER)
        .map(|receipt| receipt.amount).sum::<i64>(), 354);
    assert_eq!(ledger.personal_receipts(SHAREHOLDER_40)
        .filter(|receipt| receipt.incoming && receipt.reference == BORROWER)
        .map(|receipt| receipt.amount).sum::<i64>(), 236);
    assert_eq!(ledger.cash_conservation(), supply);

    let settled_ledger = ledger.snapshot();
    let settled_credit = serde_json::to_value(&credit).unwrap();
    for restored in [false, true] {
        if restored { (credit, ledger) = round_trip(&credit, &ledger); }
        for day in [RESOLUTION_DAY, RESOLUTION_DAY + 1] {
            credit.sweep_resolved_estates(&mut ledger, day).unwrap();
            assert_eq!(ledger.snapshot(), settled_ledger, "a replay cannot post another dividend");
            assert_eq!(serde_json::to_value(&credit).unwrap(), settled_credit);
        }
    }
}

#[test]
fn late_estate_cash_above_total_share_weights_is_paid_to_the_saved_owners() {
    let (mut credit, mut ledger) = resolved_estate(named_shares());
    credit.sweep_resolved_estates(&mut ledger, RESOLUTION_DAY).unwrap();
    let (mut credit, mut ledger) = round_trip(&credit, &ledger);
    let supply = ledger.cash_conservation();
    assert_eq!(credit.cases[BORROWER].equity_snapshot, Some(named_shares()));

    // 20,000 is greater than the combined 10,000 share weights: weights cannot
    // act as monetary claim limits. The independent expected split is 12,000/8,000.
    customer_payment(&mut ledger, "estate_late_collection", 20_000, RESOLUTION_DAY + 1);
    credit.sweep_resolved_estates(&mut ledger, RESOLUTION_DAY + 1).unwrap();
    assert_eq!(cash(&ledger, SHAREHOLDER_60), 12_354);
    assert_eq!(cash(&ledger, SHAREHOLDER_40), 8_236);
    assert_eq!(cash(&ledger, FIRM), 0);
    assert_eq!(cash(&ledger, CUSTOMER), 4_300);
    assert_eq!(cash(&ledger, &credit.banks[BANK].owner()), 1_010);
    assert_eq!(credit.loans[LOAN].paid_principal, 100);
    assert_eq!(credit.loans[LOAN].paid_interest, 10);
    assert_eq!(credit.cases[BORROWER].equity_returned, 20_590);
    assert_eq!(credit.cases[BORROWER].equity_snapshot, Some(named_shares()));
    assert_eq!(ledger.cash_conservation(), supply);

    let (mut credit, mut ledger) = round_trip(&credit, &ledger);
    let settled_ledger = ledger.snapshot();
    let settled_credit = serde_json::to_value(&credit).unwrap();
    credit.sweep_resolved_estates(&mut ledger, RESOLUTION_DAY + 1).unwrap();
    assert_eq!(ledger.snapshot(), settled_ledger);
    assert_eq!(serde_json::to_value(&credit).unwrap(), settled_credit);
}

#[test]
fn unnamed_estate_equity_has_a_funded_traceable_account_and_survives_restore() {
    let (mut credit, mut ledger) = resolved_estate(BTreeMap::new());
    let supply = ledger.cash_conservation();
    credit.sweep_resolved_estates(&mut ledger, RESOLUTION_DAY).unwrap();
    let pending_owner = format!("firm:estate_equity:{BORROWER}");
    let pending_account = format!("account:estate_equity:{BORROWER}");
    let balance = ledger.default_account(&pending_owner).unwrap();
    assert_eq!(balance.account_id, pending_account);
    assert_eq!(balance.cash, 590);
    assert_eq!(credit.cases[BORROWER].unclaimed_equity, 590);
    assert_eq!(credit.cases[BORROWER].equity_returned, 0);
    assert_eq!(cash(&ledger, FIRM), 0);
    assert_eq!(cash(&ledger, SHAREHOLDER_60), 0);
    assert_eq!(cash(&ledger, SHAREHOLDER_40), 0);
    assert_eq!(cash(&ledger, UNRELATED_PERSON), 0);
    assert_eq!(credit.flows.values().filter(|flow| flow.from == ESTATE_ACCOUNT
        && flow.to == pending_account && flow.reference == BORROWER)
        .map(|flow| flow.amount).sum::<i64>(), 590);
    assert_eq!(ledger.private_credit_receipts().filter(|(_, from, to, _, _, _)|
        *from == ESTATE_ACCOUNT && *to == pending_account)
        .map(|(_, _, _, _, _, amount)| amount).sum::<i64>(), 590);
    assert_eq!(ledger.cash_conservation(), supply);

    let (mut credit, mut ledger) = round_trip(&credit, &ledger);
    let settled_ledger = ledger.snapshot();
    let settled_credit = serde_json::to_value(&credit).unwrap();
    credit.sweep_resolved_estates(&mut ledger, RESOLUTION_DAY).unwrap();
    assert_eq!(ledger.snapshot(), settled_ledger);
    assert_eq!(serde_json::to_value(&credit).unwrap(), settled_credit);
    customer_payment(&mut ledger, "unnamed_estate_late_collection", 20_000, RESOLUTION_DAY + 1);
    credit.sweep_resolved_estates(&mut ledger, RESOLUTION_DAY + 1).unwrap();
    assert_eq!(cash(&ledger, &pending_owner), 20_590);
    assert_eq!(credit.cases[BORROWER].unclaimed_equity, 20_590);
    assert_eq!(credit.cases[BORROWER].equity_returned, 0);
    assert_eq!(cash(&ledger, FIRM), 0);
    assert_eq!(cash(&ledger, UNRELATED_PERSON), 0);
    assert_eq!(ledger.cash_conservation(), supply);
}

#[test]
fn estate_equity_pays_513_shareholders_atomically_and_restores_without_repayment() {
    const MAJORITY: &str = "person:estate_majority";
    let minority: Vec<_> = (0..512).map(|index| format!("person:estate_minority_{index:03}")).collect();
    let mut endowments: Vec<(&str, i64)> = minority.iter().map(|owner| (owner.as_str(), 0)).collect();
    endowments.extend([(MAJORITY, 0), (CUSTOMER, 10_000)]);
    let mut ledger = Ledger::initialize_people(endowments).unwrap();
    let supply = ledger.cash_conservation();
    ledger.open_firm(FIRM, ESTATE_ACCOUNT, 0).unwrap();
    let mut shares: BTreeMap<String, u16> = minority.iter().map(|owner| (owner.clone(), 1)).collect();
    shares.insert(MAJORITY.into(), 9_488);
    assert_eq!(shares.len(), 513);

    let mut credit = PrivateCredit::default();
    let site: FinancedSite = serde_json::from_value(serde_json::json!({
        "organization": BORROWER, "firm": FIRM, "site": "site:estate_company",
        "operator": BORROWER, "settlement_account": ESTATE_ACCOUNT,
        "daily_capacity": 0, "peak_capacity": 0, "equipment_value": 0,
        "purchased_materials_milli": {}, "prepaid_materials_milli": {},
        "disposed_materials_milli": {}, "retained_workers_bp": 0,
        "employed": 0, "staffed_positions": 0, "original_equity_extinguished": true,
        "status": "closed", "illiquid_days": 0, "enrolled_day": 0, "baseline_batches": 0
    })).unwrap();
    credit.sites.insert(BORROWER.into(), site);
    credit.cases.insert(BORROWER.into(), BankruptcyCase {
        organization: BORROWER.into(), opened_day: RESOLUTION_DAY,
        resolved_day: Some(RESOLUTION_DAY), proceeds: 10_000,
        equity_snapshot: Some(shares), ..BankruptcyCase::default()
    });
    customer_payment(&mut ledger, "widely_owned_estate_collection", 10_000, RESOLUTION_DAY);

    // All 513 owners must receive a positive amount in this one sweep; no
    // production allocation helper computes the independent 1/9,488 oracle.
    credit.sweep_resolved_estates(&mut ledger, RESOLUTION_DAY).unwrap();
    for owner in &minority {
        assert_eq!(cash(&ledger, owner), 1, "each 1bp owner must receive one monetary unit");
    }
    assert_eq!(cash(&ledger, MAJORITY), 9_488);
    assert_eq!(cash(&ledger, FIRM), 0);
    assert_eq!(cash(&ledger, CUSTOMER), 0);
    assert_eq!(credit.cases[BORROWER].equity_returned, 10_000);
    assert_eq!(credit.cases[BORROWER].unclaimed_equity, 0);
    assert_eq!(credit.flows.len(), 513);
    assert!(credit.flows.values().all(|flow| flow.amount > 0
        && flow.kind == "estate_equity_return" && flow.reference == BORROWER));
    assert_eq!(credit.flows.values().map(|flow| flow.amount).sum::<i64>(), 10_000);
    assert_eq!(ledger.cash_conservation(), supply);

    let (mut credit, mut ledger) = round_trip(&credit, &ledger);
    let settled_ledger = ledger.snapshot();
    let settled_credit = serde_json::to_value(&credit).unwrap();
    for day in [RESOLUTION_DAY, RESOLUTION_DAY + 1] {
        credit.sweep_resolved_estates(&mut ledger, day).unwrap();
        assert_eq!(ledger.snapshot(), settled_ledger);
        assert_eq!(serde_json::to_value(&credit).unwrap(), settled_credit);
    }
}

//! Funded private credit. All amounts are minor units; quantities use thousandths.
//! Policy constants are bounded simulation assumptions, not historical bank ratios.
use super::{fraction, invalid, BP, MINUTES_PER_DAY};
use crate::{formal_bootstrap::market_party::OrgId, formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT}};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

pub const DEFAULT_RESERVE_BP: u16 = 2_000;
pub const DEFAULT_SINGLE_BORROWER_BP: u16 = 2_000;
pub const COLLATERAL_LENDING_BP: i64 = 7_000;
pub const DEFAULT_PERIODS_IN_ARREARS: i64 = 3;
const INTEREST_DENOMINATOR: i128 = 365 * 10_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BankPolicy {
    pub reserve_bp: u16,
    pub single_borrower_bp: u16,
    pub minimum_cash: i64,
}
impl Default for BankPolicy {
    fn default() -> Self { Self { reserve_bp: DEFAULT_RESERVE_BP, single_borrower_bp: DEFAULT_SINGLE_BORROWER_BP, minimum_cash: 100 } }
}
impl BankPolicy {
    fn valid(self) -> bool {
        (2_000..=10_000).contains(&self.reserve_bp) && (1..=2_500).contains(&self.single_borrower_bp)
            && (1..=MAX_AMOUNT).contains(&self.minimum_cash)
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BankStatus { Operating, CreditRestricted, LiquidityCrisis, Insolvent, WindingDown, Closed }
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CommercialBank {
    pub organization: String,
    pub account: String,
    pub policy: BankPolicy,
    pub capital_paid: i64,
    pub interest_received: i64,
    #[serde(default, skip_serializing_if = "zero_fee")]
    pub remittance_fees: i64,
    #[serde(default, skip_serializing_if = "zero_fee")]
    pub(super) rediscount_charges: i64,
    #[serde(default, skip_serializing_if = "zero_fee")]
    pub(super) corridor_face:i64,
    #[serde(default, skip_serializing_if = "zero_fee")]
    pub(super) closed_corridor_coupons:i64,
    pub principal_written_off: i64,
    pub deposits: BTreeMap<String, i64>,
    pub withdrawal_requests: BTreeMap<String, i64>,
    #[serde(default)]
    pub(crate) withdrawal_batch: u64,
    pub deposit_haircuts: i64,
    pub deposit_haircut_claims: BTreeMap<String, i64>,
    pub equity_returned: i64,
    #[serde(default, skip_serializing_if = "zero_fee")]
    pub(super) dividends_paid: i64,
    #[serde(default, skip_serializing_if = "zero_fee")]
    pub(super) dividend_day: i64,
    pub status: BankStatus,
    pub ever_in_crisis: bool,
}
fn zero_fee(amount: &i64) -> bool { *amount == 0 }
impl CommercialBank {
    pub fn deposit_total(&self) -> i64 { self.deposits.values().sum() }
    pub fn capital(&self) -> i64 { self.capital_paid + self.interest_received + self.remittance_fees - self.principal_written_off + self.deposit_haircuts - self.equity_returned - self.rediscount_charges - self.dividends_paid }
    // The advance left cash on issue, losses reduce capital (and the single-name
    // limit), and available already excludes reserved cash. No second loss hold.
    pub(super) fn cash_for_new_risk(&self, available: i64) -> i64 {
        available.max(0)
    }
    pub(super) fn single_borrower_limit(&self) -> i64 {
        fraction(self.capital().max(0), i64::from(self.policy.single_borrower_bp), BP)
    }
    pub fn required_reserve(&self) -> i64 {
        self.policy.minimum_cash.max(ceil_fraction(self.deposit_total(), i64::from(self.policy.reserve_bp), BP))
    }
    pub(crate) fn reserve_commitment(&self) -> i64 {
        let requests: i64 = self.withdrawal_requests.values().sum();
        requests + self.policy.minimum_cash.max(ceil_fraction(self.deposit_total() - requests, i64::from(self.policy.reserve_bp), BP))
    }
    pub(crate) fn owner(&self) -> String { self.organization.clone() }
    pub(super) fn balance<'a>(&self, ledger: &'a Ledger) -> Option<crate::formal_ledger::Balance<'a>> {
        ledger.org_account(&OrgId::new(self.organization.as_str()).ok()?)
            .filter(|row| row.account_id == self.account)
    }
    fn hold(&self) -> String { format!("private_credit:reserve:{}", self.organization) }

    pub(super) fn check_reserve(&self, ledger: &Ledger) -> io::Result<()> {
        let balance = self.balance(ledger).ok_or_else(|| invalid("bank account missing"))?;
        if balance.account_id != self.account || !ledger.can_refresh_reserve(&self.hold(), &self.account) {
            return Err(invalid("inconsistent bank reserve hold"));
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LoanPurpose { Expansion, WorkingCapital }
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LoanOrder {
    pub id: String,
    pub lender: String,
    pub borrower: String,
    pub principal: i64,
    pub annual_rate_bp: u16,
    pub period_days: u32,
    pub periods: u32,
    pub purpose: LoanPurpose,
}
impl LoanOrder {
    /// Test the scheduled declining balances before offering an automatic loan.
    /// Sub-centime interest carries across coupons but is never rounded up.
    pub(super) fn earns_interest(&self) -> bool {
        let balances: i128 = (0..self.periods).map(|n| {
            i128::from(self.principal - fraction(self.principal, i64::from(n), i64::from(self.periods)))
        }).sum();
        balances * i128::from(self.period_days) * i128::from(self.annual_rate_bp) >= INTEREST_DENOMINATOR
    }
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EnterpriseLoan {
    pub order: LoanOrder,
    /// Absent for enterprise facilities, including all legacy slots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personal: Option<super::personal_market::PersonalSecurity>,
    pub borrower_account: String,
    pub issued_day: i64,
    pub issued_minute: i64,
    pub maturity_day: i64,
    pub remaining_principal: i64,
    pub paid_principal: i64,
    pub paid_interest: i64,
    pub written_off: i64,
    pub accrued_interest: i64,
    pub interest_remainder: i64,
    pub last_accrual_day: i64,
    pub first_overdue_day: Option<i64>,
    pub credit_rating: u16,
    pub collateral_coverage_bp: i64,
    pub closed: bool,
}
impl EnterpriseLoan {
    pub fn scheduled_principal(&self, day: i64) -> i64 {
        let periods = ((day - self.issued_day).max(0) / i64::from(self.order.period_days)).min(i64::from(self.order.periods));
        fraction(self.order.principal, periods, i64::from(self.order.periods))
    }
    pub(in crate::formal_bootstrap) fn payment_due(&self, day: i64) -> i64 {
        let due = self.scheduled_principal(day) - self.paid_principal;
        let coupon = (day - self.issued_day) % i64::from(self.order.period_days) == 0 || self.first_overdue_day.is_some();
        let interest = if coupon && day > self.issued_day { self.accrued_interest - self.paid_interest } else { 0 };
        due.max(0) + interest
    }
    pub fn overdue(&self, day: i64) -> bool {
        !self.closed && day >= self.issued_day + i64::from(self.order.period_days)
            && (self.scheduled_principal(day) > self.paid_principal || self.first_overdue_day.is_some())
    }
    pub(crate) fn accrue(&mut self, day: i64) {
        if self.closed { return; }
        let days = day - self.last_accrual_day;
        if days <= 0 { return; }
        let value = i128::from(self.remaining_principal) * i128::from(self.order.annual_rate_bp)
            * i128::from(days) + i128::from(self.interest_remainder);
        // Contract bounds guarantee the entire lifetime interest fits MAX_AMOUNT.
        self.accrued_interest += (value / INTEREST_DENOMINATOR) as i64;
        self.interest_remainder = (value % INTEREST_DENOMINATOR) as i64;
        self.last_accrual_day = day;
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EnterpriseStatus { Operating, Administration, Acquired, Liquidating, Closed }
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentDisposal {
    pub estate: String,
    pub quantity_milli: i64,
    pub unit_price: i64,
    pub book_value: i64,
    pub proceeds: i64,
    pub minute: i64,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FinancedSite {
    pub organization: String,
    pub firm: String,
    pub site: String,
    pub operator: String,
    pub settlement_account: String,
    pub daily_capacity: i64,
    pub peak_capacity: i64,
    pub equipment_value: i64,
    /// Installed machinery is separate from consumable machinery in input stock.
    #[serde(default)]
    pub equipment_disposals: BTreeMap<i64, EquipmentDisposal>,
    pub purchased_materials_milli: BTreeMap<String, i64>,
    pub prepaid_materials_milli: BTreeMap<String, i64>,
    /// Half a kilogram left on the shop floor from an issued, paid kilogram.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rubber_offcut: bool,
    pub disposed_materials_milli: BTreeMap<String, i64>,
    pub retained_workers_bp: u16,
    pub employed: i64,
    /// Last staffed positions; daily production may be idle during a supply interruption.
    pub staffed_positions: i64,
    pub original_equity_extinguished: bool,
    /// A previously acquired plant is liquidated for its failed operator's estate.
    #[serde(default)]
    pub liquidation_estate: Option<String>,
    pub status: EnterpriseStatus,
    pub illiquid_days: u32,
    pub enrolled_day: i64,
    pub baseline_batches: i64,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Investment {
    pub id: String, pub organization: String, pub commodity: String,
    pub quantity_milli: i64, pub unit_price: i64, pub amount: i64, pub minute: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_price_ticks: Option<i64>,
    pub expansion: bool,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Production {
    pub day: i64, pub organization: String, pub batches: i64,
    pub prepaid_used: BTreeMap<String, i64>, pub workers: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rubber_offcut: bool,
}
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BankruptcyCase {
    pub organization: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) dormant_filing: bool,
    pub opened_day: i64,
    pub resolved_day: Option<i64>,
    pub acquirer: Option<String>,
    pub proceeds: i64,
    pub principal_recovered: i64,
    pub principal_written_off: i64,
    #[serde(default)]
    pub recovery_batch: u64,
    pub workers_at_filing: i64,
    pub workers_retained: i64,
    pub workers_released: i64,
    /// None is a legacy record awaiting reconstruction; an empty map means unnamed owners.
    #[serde(default)]
    pub equity_snapshot: Option<BTreeMap<String, u16>>,
    /// Frozen at filing. Preserve minor-unit subscriptions exactly even when
    /// an investor's fraction would round to less than one basis point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub par_subscriptions: Option<(u64, BTreeMap<String, i64>)>,
    #[serde(default)]
    pub equity_returned: i64,
    #[serde(default)]
    pub unclaimed_equity: i64,
    #[serde(default)]
    pub controlled_sites: BTreeSet<String>,
    #[serde(default)]
    pub controlled_workers_released: i64,
    /// Preserve the old closure date when an old slot still contains unsold equipment.
    #[serde(default)]
    pub legacy_resolved_day: Option<i64>,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cashflow {
    pub id: String, pub from: String, pub to: String, pub amount: i64,
    pub kind: String, pub reference: String, pub minute: i64,
    /// Distinguishes new namespaced orders from legacy caller-supplied IDs.
    #[serde(default)]
    pub external_order: bool,
}
impl Cashflow {
    /// Receipt IDs already encode the instrument, including in legacy saves.
    /// The unqualified reference is caller supplied and is not a cross-book key.
    pub(super) fn institution_receipt(&self) -> bool {
        self.id.starts_with("private_credit:institution:")
    }
    pub(super) fn funded_loan_ref(&self) -> Option<&str> {
        (!self.institution_receipt() && !self.id.starts_with("private_credit:claim:")
            && matches!(self.kind.as_str(), "loan_issue" | "loan_repayment" | "private_loan_interest"))
            .then_some(self.reference.as_str())
    }
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SiteCarry {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rubber_offcut: bool,
    pub batches: i64,
    pub used: BTreeMap<String, i64>,
    pub purchased: BTreeMap<String, i64>,
    pub capacity: i64,
    pub equipment: i64,
    pub investments: usize,
    /// Peak immediately before the present takeover's first new installation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takeover_peak: Option<i64>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LoanCarry {
    pub principal: i128,
    pub interest: i64,
    // First order per borrower preserves the original creditor candidate ordering.
    pub borrowers: BTreeMap<String, String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PrivateCredit {
    #[serde(default)]
    pub(crate) liquidation_revision: u8,
    /// Derived ownership index; rebuilt from authoritative sites after restore.
    #[serde(skip)]
    pub(crate) operator_assets: BTreeMap<String, BTreeSet<String>>,
    // Drained at the enclosing world operation, including intraday reserve changes.
    #[serde(skip)]
    pub(crate) liquidity_notices: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) clearings: BTreeMap<String, super::institution_clearing::Contract>,
    #[serde(default, skip_serializing_if = "super::trade_bills::BillBook::empty")]
    pub(super) sea_bills: super::trade_bills::BillBook,
    #[serde(default)]
    pub(super) clearing_archive: super::institution_clearing::ClearingArchive,
    #[serde(skip)]
    pub(super) closed_clearing: BTreeSet<(i64,String)>,
    pub(crate) banks: BTreeMap<String, CommercialBank>,
    pub(crate) loans: BTreeMap<String, EnterpriseLoan>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) retrofits: BTreeMap<String, super::retrofit_loan::RetrofitLoan>,
    pub(crate) sites: BTreeMap<String, FinancedSite>,
    pub(crate) cases: BTreeMap<String, BankruptcyCase>,
    pub(crate) flows: BTreeMap<String, Cashflow>,
    /// Original external order IDs remain stable when a legacy receipt occupies the new namespace.
    #[serde(default)]
    pub(crate) external_orders: BTreeMap<String, String>,
    pub(crate) investments: BTreeMap<String, Investment>,
    pub(crate) production: Vec<Production>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) site_carry: BTreeMap<String, SiteCarry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) loan_carry: BTreeMap<String, LoanCarry>,
    pub(crate) settled_day: i64,
    #[serde(default)]
    pub(crate) insolvency_review_day: i64,
}
impl Default for PrivateCredit {
    fn default() -> Self {
        Self { clearing_archive: Default::default(), closed_clearing: Default::default(), sea_bills: Default::default(), clearings: Default::default(), site_carry: Default::default(), loan_carry: Default::default(), liquidation_revision: 1, operator_assets: BTreeMap::new(), liquidity_notices: Vec::new(),
            retrofits: BTreeMap::new(), banks: BTreeMap::new(), loans: BTreeMap::new(), sites: BTreeMap::new(), cases: BTreeMap::new(),
            flows: BTreeMap::new(), external_orders: BTreeMap::new(), investments: BTreeMap::new(), production: Vec::new(), settled_day: 0,
            insolvency_review_day: 0 }
    }
}
impl PrivateCredit {
    pub(crate) fn rebuild_operator_assets(&mut self) {
        self.operator_assets.clear();
        for (id, site) in &self.sites {
            self.operator_assets.entry(site.operator.clone()).or_default().insert(id.clone());
        }
    }
    pub(crate) fn active_operator<'a>(&'a self, mut operator: &'a str) -> Option<&'a str> {
        let mut seen = BTreeSet::new();
        while let Some(site) = self.sites.get(operator) {
            if !seen.insert(operator) { return None; }
            match site.status {
                EnterpriseStatus::Operating if site.operator == operator => return Some(operator),
                EnterpriseStatus::Acquired => operator = &site.operator,
                _ => return None,
            }
        }
        Some(operator)
    }
    pub fn banks(&self) -> impl Iterator<Item = &CommercialBank> { self.banks.values() }
    pub fn loans(&self) -> impl Iterator<Item = &EnterpriseLoan> { self.loans.values() }
    pub fn sites(&self) -> impl Iterator<Item = &FinancedSite> { self.sites.values() }
    pub fn bankruptcies(&self) -> impl Iterator<Item = &BankruptcyCase> { self.cases.values() }
    // Build once per review, then update after each funded purchase. An
    // operator may have many sites but it has only one operating cash wallet.
    pub(in crate::formal_bootstrap) fn unavailable_industrial_operators(&self, day: i64) -> BTreeSet<String> {
        self.loans().filter(|l| !l.closed).map(|l| l.order.borrower.clone())
            .chain(self.retrofit_loans().filter(|l| l.estate_day.is_none() && l.remaining_principal() > 0)
                .map(|l| l.borrower.clone()))
            .chain(self.investments.values().filter(|i| i.minute / MINUTES_PER_DAY == day)
                .filter_map(|i| self.sites.get(&i.organization).map(|s| s.operator.clone())))
            .collect()
    }

    pub fn investment_count(&self) -> usize {
        self.investments.len() + self.site_carry.values().map(|s| s.investments).sum::<usize>()
    }

    pub fn creditor_of(&self, bank: &str, borrower: &str) -> bool {
        self.loan_carry.get(bank).is_some_and(|c| c.borrowers.contains_key(borrower))
            || self.loans.values().any(|l| l.order.borrower == borrower && l.order.lender == bank)
    }

    pub(crate) fn close_history(&mut self, cutoff: i64, ledger: &Ledger, auctions:&super::auction::AuctionBook) {
        self.production.retain(|p| {
            if p.day * MINUTES_PER_DAY >= cutoff { return true; }
            let carry = self.site_carry.entry(p.organization.clone()).or_default();
            carry.batches += p.batches;
            carry.rubber_offcut = p.rubber_offcut;
            for (good, n) in &p.prepaid_used { *carry.used.entry(good.clone()).or_default() += n; }
            false
        });
        let mut closed: BTreeSet<_> = self.loans.iter().filter(|(id,l)| !auctions.archived_loan(id) && l.closed && l.written_off == 0
            && l.remaining_principal == 0 && l.paid_interest == l.accrued_interest
            && !self.cases.contains_key(&l.order.borrower)).map(|(id,_)| id.clone()).collect();
        for flow in self.flows.values() {
            let Some(contract) = flow.funded_loan_ref() else { continue };
            if flow.minute >= cutoff || ledger.disputed(&flow.id) || flow.id.starts_with("private_credit:recovery:") {
                closed.remove(contract);
            }
        }
        for id in &closed {
            let loan = self.loans.remove(id).unwrap();
            let c = self.loan_carry.entry(loan.order.lender).or_default();
            c.principal += i128::from(loan.paid_principal);
            c.interest += loan.paid_interest;
            let first = c.borrowers.entry(loan.order.borrower).or_insert_with(|| id.clone());
            if id < first { first.clone_from(id); }
        }
        self.flows.retain(|_,f| f.funded_loan_ref().is_none_or(|contract| !closed.contains(contract)));
        self.investments.retain(|id, inv| {
            let payment = format!("private_credit:investment:{id}");
            if id.starts_with("equipment-import:") || inv.minute >= cutoff || ledger.disputed(&payment) ||
                self.loans.values().any(|l| l.order.borrower == inv.organization && l.issued_minute == inv.minute) {
                return true;
            }
            let carry = self.site_carry.entry(inv.organization.clone()).or_default();
            if inv.expansion {
                carry.capacity += inv.quantity_milli / 1000;
                carry.equipment += inv.amount;
            } else {
                *carry.purchased.entry(inv.commodity.clone()).or_default() += inv.quantity_milli;
            }
            carry.investments += 1;
            self.flows.remove(&payment);
            false
        });
    }
    pub(crate) fn pay(&mut self, ledger: &mut Ledger, suffix: &str, from: &str, to: &str, amount: i64,
        minute: i64, kind: &str, reference: &str) -> io::Result<bool> {
        let id = format!("private_credit:{suffix}");
        self.post_payment(ledger, Cashflow { id, from: from.into(), to: to.into(), amount,
            minute, kind: kind.into(), reference: reference.into(), external_order: false })
    }
    pub(super) fn pay_reserved_machine(&mut self, ledger: &mut Ledger, hold: &str,
        from: &str, to: &str, amount: i64, minute: i64, reference: &str) -> io::Result<()> {
        let id = format!("private_credit:investment:{reference}");
        let Some((_, _, cap)) = ledger.machine_holds().find(|&(key, payer, _)| key == hold && payer == from)
            else { return Err(invalid("equipment order belongs to another account")); };
        if amount > cap || self.flows.contains_key(&id) {
            return Err(invalid("duplicate or over-limit equipment invoice"));
        }
        // Debit, full hold release (including any change), and seller credit
        // are one ledger commit. Never release first and then try to pay.
        let leg = PaymentLeg { id: &id, from, to, amount, kind: "capital_equipment", reference };
        ledger.batch_payment(hold, &[leg], minute, &BTreeMap::from([(hold, cap)]))?;
        self.flows.insert(id.clone(), Cashflow { id, from: from.into(), to: to.into(),
            amount, minute, kind: "capital_equipment".into(), reference: reference.into(), external_order: false });
        Ok(())
    }
    fn pay_external(&mut self, ledger: &mut Ledger, order: &str, from: &str, to: &str, amount: i64,
        minute: i64, kind: &str, reference: &str) -> io::Result<bool> {
        let mut flow = Cashflow { id: format!("private_credit:{order}"), from: from.into(), to: to.into(), amount,
            minute, kind: kind.into(), reference: reference.into(), external_order: false };
        if let Some(id) = self.external_orders.get(order) {
            flow.id = id.clone();
            flow.external_order = true;
            return if self.flows.get(id) == Some(&flow) { Ok(false) }
                else { Err(invalid("private credit payment ID conflict")) };
        }
        // Saved orders used the unqualified namespace. Preserve their replay
        // semantics without mistaking a new external-prefixed order for one.
        if let Some(old) = self.flows.get(&flow.id).filter(|old| !old.external_order
            && matches!(old.kind.as_str(), "bank_capital" | "bank_deposit" | "bank_rescue")) {
            return if old == &flow { Ok(false) } else { Err(invalid("private credit payment ID conflict")) };
        }
        let base = format!("private_credit:external:{order}");
        flow.id = base.clone();
        flow.external_order = true;
        let mut sequence = 0u64;
        while self.flows.contains_key(&flow.id) || ledger.payment_minute(&flow.id).is_some() {
            sequence = sequence.checked_add(1).ok_or_else(|| invalid("external receipt sequence exhausted"))?;
            flow.id = format!("{base}:{sequence}");
        }
        let id = flow.id.clone();
        let posted = self.post_payment(ledger, flow)?;
        self.external_orders.insert(order.into(), id);
        Ok(posted)
    }
    fn service_receipt_id(&self, suffix: &str) -> io::Result<String> {
        let base = format!("private_credit:system:{suffix}");
        let mut id = base.clone();
        let mut sequence = 0u64;
        while let Some(old) = self.flows.get(&id) {
            // Old callers could supply any ID. Leave their receipts untouched,
            // but never hide an actual repayment whose daily batch is missing.
            if old.external_order || !matches!(old.kind.as_str(), "bank_capital" | "bank_deposit" | "bank_rescue") {
                return Err(invalid("private credit service receipt already exists without its batch"));
            }
            sequence = sequence.checked_add(1).ok_or_else(|| invalid("service receipt sequence exhausted"))?;
            // A nonnumeric final component cannot overlap another loan's
            // ordinary receipt, whose final component is the settlement day.
            id = format!("{base}:legacy-{sequence}");
        }
        Ok(id)
    }
    fn post_payment(&mut self, ledger: &mut Ledger, flow: Cashflow) -> io::Result<bool> {
        if let Some(old) = self.flows.get(&flow.id) {
            return if old == &flow { Ok(false) } else { Err(invalid("private credit payment ID conflict")) };
        }
        let before = ledger.cash_conservation();
        if flow.from.starts_with("account:market_receipts:") && matches!(flow.kind.as_str(), "goods" | "asset_trade") {
            let leg = PaymentLeg { id: &flow.id, from: &flow.from, to: &flow.to,
                amount: flow.amount, kind: &flow.kind, reference: &flow.reference };
            ledger.checkout_counter(&flow.id, &[leg], flow.minute)?;
        } else {
            ledger.transfer(&flow.id, &flow.from, &flow.to, flow.amount, flow.minute, &flow.kind, &flow.reference)?;
        }
        debug_assert_eq!(before, ledger.cash_conservation(), "private credit must not capitalize reserves");
        self.flows.insert(flow.id.clone(), flow);
        Ok(true)
    }
    pub(crate) fn register_bank(&mut self, ledger: &mut Ledger, org: &str, policy: BankPolicy) -> io::Result<()> {
        if !policy.valid() || self.banks.contains_key(org) { return Err(invalid("invalid or duplicate commercial bank")); }
        let account = ledger.open_private_bank(org)?;
        self.install_new_bank(org, account, policy, 0);
        Ok(())
    }
    fn install_new_bank(&mut self, org: &str, account: String, policy: BankPolicy, capital: i64) {
        self.banks.insert(org.into(), CommercialBank { organization: org.into(), account, policy, capital_paid: capital,
            interest_received: 0, remittance_fees: 0, rediscount_charges: 0, corridor_face:0, closed_corridor_coupons:0, principal_written_off: 0, deposits: BTreeMap::new(), withdrawal_requests: BTreeMap::new(),
            withdrawal_batch: 0,
            deposit_haircuts: 0, deposit_haircut_claims: BTreeMap::new(), equity_returned: 0, dividends_paid: 0, dividend_day: 0,
            status: BankStatus::Operating, ever_in_crisis: false });
    }

    pub(super) fn register_subscribed_bank(&mut self, ledger: &mut Ledger, bank: &str, payer: &str,
        capital: i64, minute: i64) -> io::Result<()> {
        let policy = BankPolicy::default();
        let order = format!("ai_subscription:{bank}");
        if self.banks.contains_key(bank) || capital < policy.minimum_cash || capital > MAX_AMOUNT {
            return Err(invalid("invalid subscribed bank licence"));
        }
        if self.external_orders.contains_key(&order) || self.flows.get(&format!("private_credit:{order}"))
            .is_some_and(|f| matches!(f.kind.as_str(), "bank_capital" | "bank_deposit" | "bank_rescue")) {
            return Err(invalid("bank subscription order already claimed"));
        }
        let from = ledger.default_account(payer).ok_or_else(|| invalid("unknown founding subscriber"))?.account_id.to_owned();
        let base = format!("private_credit:external:{order}");
        let mut id = base.clone();
        let mut suffix = 0u64;
        while self.flows.contains_key(&id) || ledger.payment_minute(&id).is_some() {
            suffix = suffix.checked_add(1).ok_or_else(|| invalid("bank subscription order sequence exhausted"))?;
            id = format!("{base}:{suffix}");
        }
        let account = ledger.open_subscribed_bank(bank, &id, &from, capital, policy.minimum_cash, minute)?;
        self.external_orders.insert(order, id.clone());
        self.flows.insert(id.clone(), Cashflow { id, from, to: account.clone(), amount: capital,
            minute, kind: "bank_capital".into(), reference: bank.into(), external_order: true });
        self.install_new_bank(bank, account, policy, capital);
        Ok(())
    }
    pub(crate) fn update_reserve(&mut self, ledger: &mut Ledger, bank: &str) -> io::Result<()> {
        let (portfolio, overdue) = self.portfolio(bank);
        let impaired = portfolio > 0 && overdue * 10_000 > portfolio * 2_500;
        let row = &self.banks[bank];
        let balance = row.balance(ledger).ok_or_else(|| invalid("bank account missing"))?;
        let cash = balance.cash;
        let hold = row.hold();
        // Reserve is recomputed only inside bank operations; other buyers cannot spend it.
        if balance.reserved > 0 { ledger.release(&hold, balance.reserved)?; }
        let amount = row.reserve_commitment().min(cash);
        if amount > 0 && row.status != BankStatus::Closed { ledger.reserve(&hold, &row.account, amount)?; }
        let row = self.banks.get_mut(bank).unwrap();
        let before = row.status;
        if !matches!(row.status, BankStatus::WindingDown | BankStatus::Closed) {
            row.status = if row.capital() < 0 { BankStatus::Insolvent }
                else if cash < row.reserve_commitment() { BankStatus::LiquidityCrisis }
                else if impaired { BankStatus::CreditRestricted }
                else { BankStatus::Operating };
        }
        if before != BankStatus::LiquidityCrisis && row.status == BankStatus::LiquidityCrisis {
            self.liquidity_notices.push(bank.to_owned());
        }
        row.ever_in_crisis |= row.status != BankStatus::Operating;
        Ok(())
    }
    pub(crate) fn fund(&mut self, ledger: &mut Ledger, id: &str, bank: &str, payer: &str, amount: i64,
        minute: i64, deposit: bool, rescue: bool) -> io::Result<()> {
        if !(1..=MAX_AMOUNT).contains(&amount) { return Err(invalid("invalid bank funding amount")); }
        let row = self.banks.get(bank).ok_or_else(|| invalid("unregistered bank"))?;
        if matches!(row.status, BankStatus::Closed | BankStatus::WindingDown) || deposit && row.status != BankStatus::Operating {
            return Err(invalid("bank is not accepting new funds"));
        }
        let from = ledger.default_account(payer).ok_or_else(|| invalid("unfunded depositor"))?.account_id.to_owned();
        let account = row.account.clone();
        let current = if deposit { row.deposit_total() } else { row.capital_paid };
        if current > MAX_AMOUNT - amount { return Err(invalid("bank funding exceeds bounds")); }
        let kind = if deposit { "bank_deposit" } else if rescue { "bank_rescue" } else { "bank_capital" };
        if self.pay_external(ledger, id, &from, &account, amount, minute, kind, bank)? {
            let row = self.banks.get_mut(bank).unwrap();
            if deposit { *row.deposits.entry(payer.into()).or_default() += amount; }
            else { row.capital_paid += amount; }
        }
        self.update_reserve(ledger, bank)
    }
    pub(crate) fn issue(&mut self, ledger: &mut Ledger, order: LoanOrder, minute: i64) -> io::Result<()> {
        if let Some(old) = self.loans.get(&order.id) {
            return if old.order == order && old.personal.is_none() { Ok(()) } else { Err(invalid("loan ID conflict")) };
        }
        let site = self.sites.get(&order.borrower).ok_or_else(|| invalid("unregistered borrowing site"))?;
        if site.status != EnterpriseStatus::Operating || site.operator != order.borrower
            || site.liquidation_estate.is_some() || !site.equipment_disposals.is_empty() {
            return Err(invalid("borrowing site is ineligible"));
        }
        if self.retrofit_loans().any(|loan| {
            loan.borrower == order.borrower && loan.equipment_pledge.is_some()
                && loan.estate_day.is_none() && loan.remaining_principal() > 0
        }) {
            return Err(invalid("plant equipment is already pledged to a retrofit"));
        }
        self.issue_funded(ledger, order, minute, site.settlement_account.clone(), Some(site.equipment_value), None)
    }

    /// One lender limit, reserve check, issue receipt and portfolio for both borrower classes.
    pub(super) fn issue_funded(&mut self, ledger: &mut Ledger, order: LoanOrder, minute: i64,
        account: String, collateral: Option<i64>, personal: Option<super::personal_market::PersonalSecurity>) -> io::Result<()> {
        let day = minute / MINUTES_PER_DAY;
        let bank = self.banks.get(&order.lender).ok_or_else(|| invalid("unknown lending bank"))?;
        let duration = i64::from(order.period_days) * i64::from(order.periods);
        if !super::super::local_id(&order.id) || order.id.len() > 160 || !(1..=MAX_AMOUNT / 4).contains(&order.principal)
            || !(1..=3_000).contains(&order.annual_rate_bp) || !(1..=90).contains(&order.period_days)
            || !(1..=120).contains(&order.periods) || duration > 3_650 || day + duration > i64::from(u32::MAX)
            || bank.status != BankStatus::Operating || self.loans.contains_key(&order.id)
            || self.cases.contains_key(&order.borrower)
            || self.banks.contains_key(&order.borrower) || order.borrower == order.lender {
            return Err(invalid("loan terms, bank or borrower are ineligible"));
        }
        let exposure: i64 = self.loans.values().filter(|l| l.order.borrower == order.borrower && !l.closed)
            .map(|l| l.remaining_principal).sum();
        let own_exposure: i64 = self.loans.values().filter(|l| l.order.borrower == order.borrower && l.order.lender == order.lender && !l.closed)
            .map(|l| l.remaining_principal).sum();
        bank.check_reserve(ledger)?;
        let balance = bank.balance(ledger).unwrap();
        let limit = bank.single_borrower_limit();
        if own_exposure + self.retrofit_exposure(&order.lender, &order.borrower) + order.principal > limit
            || collateral.is_some_and(|value| exposure + order.principal > fraction(value, COLLATERAL_LENDING_BP, BP))
            || order.principal > bank.cash_for_new_risk(balance.available) { return Err(invalid("loan exceeds cash reserve, single-name or collateral limit")); }
        let value = collateral.unwrap_or(0);
        let loan = EnterpriseLoan { borrower_account: account, personal, issued_day: day, issued_minute: minute,
            maturity_day: day + duration, remaining_principal: order.principal, paid_principal: 0, paid_interest: 0, written_off: 0,
            accrued_interest: 0, interest_remainder: 0, last_accrual_day: day, first_overdue_day: None,
            credit_rating: if exposure + order.principal <= value / 2 { 800 } else { 600 },
            collateral_coverage_bp: (i128::from(value) * i128::from(BP) / i128::from(exposure + order.principal))
                .min(i128::from(MAX_AMOUNT)) as i64, closed: false, order: order.clone() };
        let from = bank.account.clone();
        self.pay(ledger, &format!("issue:{}", order.id), &from, &loan.borrower_account,
            order.principal, minute, "loan_issue", &order.id)?;
        self.loans.insert(order.id.clone(), loan);
        self.update_reserve(ledger, &order.lender)
    }
    pub(crate) fn service(&mut self, ledger: &mut Ledger, day: i64) -> io::Result<()> {
        if day <= self.settled_day || self.banks.is_empty() { return Ok(()); }
        let batch = format!("private_credit:service:{day}");
        if ledger.has_payment_batch(&batch) {
            // Later insolvency work may have failed after this phase committed.
            // Its paid receipt, including an empty batch, makes retry harmless.
            let banks: Vec<_> = self.banks.keys().cloned().collect();
            for bank in banks { self.update_reserve(ledger, &bank)?; }
            return Ok(());
        }
        let minute = ledger.last_minute().max(day * MINUTES_PER_DAY);
        // Stage contract counters, never the historical ledger. A
        // rejected payment must leave accrual dates and principal untouched.
        let mut loans = self.loans.clone();
        for loan in loans.values_mut() { loan.accrue(day.min(loan.maturity_day + 3 * i64::from(loan.order.period_days))); }
        let borrowers: BTreeMap<_, _> = loans.values().filter(|l| !l.closed)
            .map(|l| (l.order.borrower.clone(), l.personal.is_some())).collect();
        let mut flows = Vec::new();
        let mut bank_interest = BTreeMap::<String, i64>::new();
        for (borrower, personal) in borrowers {
            let owner = if personal {
                &borrower
            } else {
                let site = self.sites.get(&borrower).ok_or_else(|| invalid("missing loan borrower"))?;
                if site.status != EnterpriseStatus::Operating { continue; }
                &site.firm
            };
            let available = ledger.default_account(owner).ok_or_else(|| invalid("missing borrower account"))?.available;
            let dues: BTreeMap<_, _> = loans.iter().filter(|(_, l)| l.order.borrower == borrower && !l.closed)
                .filter_map(|(id, l)| {
                    let due = l.payment_due(day);
                    (due > 0).then_some((id.clone(), due))
                }).collect();
            for (id, amount) in apportion(&dues, available) {
                if amount == 0 { continue; }
                let loan = &loans[&id];
                let interest = amount.min(loan.accrued_interest - loan.paid_interest);
                let principal = amount - interest;
                let from = loan.borrower_account.clone();
                let lender = loan.order.lender.clone();
                let to = self.banks[&lender].account.clone();
                if interest > 0 {
                    flows.push(Cashflow { id: self.service_receipt_id(&format!("interest:{id}:{day}"))?,
                        from: from.clone(), to: to.clone(), amount: interest, minute,
                        kind: "private_loan_interest".into(), reference: id.clone(), external_order: false });
                    loans.get_mut(&id).unwrap().paid_interest += interest;
                    let received = bank_interest.entry(lender.clone()).or_default();
                    *received = received.checked_add(interest)
                        .filter(|n| *n <= MAX_AMOUNT - self.banks[&lender].interest_received)
                        .ok_or_else(|| invalid("bank interest exceeds fixed-point bounds"))?;
                }
                if principal > 0 {
                    flows.push(Cashflow { id: self.service_receipt_id(&format!("principal:{id}:{day}"))?,
                        from, to, amount: principal, minute,
                        kind: "loan_repayment".into(), reference: id.clone(), external_order: false });
                    let row = loans.get_mut(&id).unwrap();
                    row.paid_principal += principal;
                    row.remaining_principal -= principal;
                }
                let row = loans.get_mut(&id).unwrap();
                row.closed = row.remaining_principal == 0 && row.accrued_interest == row.paid_interest;
            }
            for loan in loans.values_mut().filter(|l| l.order.borrower == borrower && !l.closed) {
                // Between coupons, newly accrued interest is not past due.
                if loan.scheduled_principal(day) > loan.paid_principal
                    || (day - loan.issued_day) % i64::from(loan.order.period_days) == 0 && loan.accrued_interest > loan.paid_interest {
                    loan.first_overdue_day.get_or_insert(day);
                } else if loan.paid_principal >= loan.scheduled_principal(day) && loan.paid_interest == loan.accrued_interest {
                    loan.first_overdue_day = None;
                }
            }
        }
        if flows.iter().any(|flow| self.flows.contains_key(&flow.id)) {
            return Err(invalid("private credit service receipt already exists without its batch"));
        }
        let legs: Vec<_> = flows.iter().map(|flow| PaymentLeg { id: &flow.id, from: &flow.from, to: &flow.to,
            amount: flow.amount, kind: &flow.kind, reference: &flow.reference }).collect();
        ledger.batch_payment(&batch, &legs, minute, &BTreeMap::new())?;
        self.loans = loans;
        for (bank, interest) in bank_interest { self.banks.get_mut(&bank).unwrap().interest_received += interest; }
        for flow in flows { self.flows.insert(flow.id.clone(), flow); }
        let banks: Vec<_> = self.banks.keys().cloned().collect();
        for bank in banks { self.update_reserve(ledger, &bank)?; }
        // The enclosing dispatcher commits settled_day after insolvency and
        // recovery have also completed successfully.
        Ok(())
    }
}
pub(crate) fn ceil_fraction(value: i64, numerator: i64, denominator: i64) -> i64 {
    ((i128::from(value) * i128::from(numerator) + i128::from(denominator) - 1) / i128::from(denominator)) as i64
}
/// Largest remainders, stable ID tie-break: never destroys the last minor unit.
pub(crate) fn apportion(claims: &BTreeMap<String, i64>, available: i64) -> BTreeMap<String, i64> {
    let total: i128 = claims.values().map(|&n| i128::from(n)).sum();
    weighted_split(claims, i128::from(available.max(0)).min(total) as i64)
}
pub(crate) fn weighted_split(claims: &BTreeMap<String, i64>, available: i64) -> BTreeMap<String, i64> {
    let total: i128 = claims.values().map(|&n| i128::from(n)).sum();
    if total == 0 { return claims.keys().map(|id| (id.clone(), 0)).collect(); }
    let budget = i128::from(available.max(0));
    let mut result = BTreeMap::new();
    let mut remainders = Vec::new();
    for (id, &claim) in claims {
        let value = budget * i128::from(claim);
        result.insert(id.clone(), (value / total) as i64);
        remainders.push((std::cmp::Reverse(value % total), id));
    }
    remainders.sort();
    let left = budget as i64 - result.values().sum::<i64>();
    for (_, id) in remainders.into_iter().take(left as usize) { *result.get_mut(id).unwrap() += 1; }
    result
}

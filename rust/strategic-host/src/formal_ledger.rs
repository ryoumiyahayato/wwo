use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, io};
use crate::formal_save::{field, integer, invalid, lookup, map, tagged, typed_int, typed_map};

pub(crate) mod producer_clearing;
mod finality;
mod firm_budget;
pub(crate) use firm_budget::allocate as split_budget;
mod destination_order;
mod import_duty;
mod market_budget;

fn protected_payment(id: &str) -> bool {
    firm_budget::restricted(id) || destination_order::restricted(id)
        || import_duty::restricted(id) || market_budget::restricted(id) || id.starts_with("covered-draft:")
}
pub use finality::Exception;
pub(crate) use finality::{Retention, WINDOW};
use finality::{Carry, FirmSummary};
#[path = "formal_enterprise/production_subsidy.rs"]
mod production_subsidy;

pub(crate) const CURRENCY: &str = "denomination:formal_simulation_minor_v1";
pub(crate) const SOURCE: &str = "account:scenario_livelihood_r1";
const SOURCE_OWNER: &str = "scenario:livelihood_r1";
pub(crate) const MAX_AMOUNT: i64 = 9_007_199_254_740_991;
const PERSONAL_ROLE: &str = "personal_cash";
const MARKET_ROLE: &str = "market_receipts";
pub(crate) const TRANSPORT_ACCOUNT: &str = "account:transport_receipts";
const TRANSPORT_OWNER: &str = "service:formal_transport";
const TRANSPORT_ROLE: &str = "transport_receipts";
pub(crate) const MARINE_MUTUAL: &str = "account:marine_mutual";
const MUTUAL_OWNER: &str = "service:marine_mutual";
const MUTUAL_ROLE: &str = "marine_mutual";

use crate::formal_bootstrap::market_party::OrgId;

const CIVIC_FUND_ROLE: &str = "organization_fund";

fn payment_batch_limit(id: &str, account_count: usize) -> usize {
    // Each beneficiary owns at least one of the estate's 10,000 basis points.
    if id.starts_with("estate_equity:") { 10_000 }
    // A day's funded coupons must commit together, regardless of loan count.
    else if id.starts_with("private_credit:service:") { usize::MAX }
    // The market's close has one debit source and one leg per distinct
    // treasury or military fund; its maximum is derived from actual accounts.
    else if id.starts_with("domestic-levy-close:") { account_count.saturating_sub(1) }
    // One aggregate leg per receiving wallet, including individual workers.
    else if ["producer-payout:","retail-income:","factory-own:","factory-premium:"]
        .iter().any(|prefix| id.starts_with(*prefix)) { account_count.max(512) }
    else { 512 }
}

fn valid_batch_kind(id: &str, kind: &str) -> bool {
    if id.starts_with("arrival-duty:") { kind == "import_duty" }
    else if id.starts_with("domestic-levy-close:") { kind == "market_levy" }
    else if id.starts_with("estate_equity:") { kind == "estate_equity_return" }
    else if id.starts_with("private_credit:service:estate:") {
        matches!(kind, "loan_repayment" | "private_loan_interest" | "goods" | "wage" | "market_levy")
    }
    else if id.starts_with("private_credit:service:") { matches!(kind, "loan_repayment" | "private_loan_interest") }
    else { true }
}

struct Account {
    owner: String,
    denomination: String,
    role: String,
    balance: i64,
    reserved: i64,
    receipts: Vec<usize>,
    summary: FirmSummary,
}

type OwnerAccounts = BTreeMap<String, BTreeMap<String, BTreeSet<String>>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonetaryVoucherKind {
    CurrencyIssuance,
    CurrencyRetirement,
    BankDepositCreation,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MonetaryVoucher {
    pub id: String,
    pub kind: MonetaryVoucherKind,
    pub account: String,
    pub amount: i64,
    pub minute: i64,
    // A minute can contain several payments and indivisible batches.
    after_payments: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bank: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct MonetaryJournal {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    monetary_vouchers: Vec<MonetaryVoucher>,
    // Freeze the legacy budget at the first voucher. The existing scenario_budget
    // field remains the closing base, independently checked against replay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    opening_base: Option<i64>,
    // Rebuilt from the ordered journal. Never trust saved balances as authorization.
    #[serde(skip)]
    ids: BTreeSet<String>,
    #[serde(skip)]
    liabilities: BTreeMap<String, i64>,
}

impl MonetaryJournal {
    // The v1 ledger uses tagged maps and integers, including in native slots.
    fn snapshot(&self) -> Option<(Value, Value)> {
        let mut extension = json!(self);
        let opening = typed_int(extension.get("opening_base")?.as_i64().unwrap());
        let rows = extension.get_mut("monetary_vouchers")?.as_array_mut().unwrap();
        for row in rows.iter_mut() {
            let Value::Object(fields) = row.take() else { unreachable!() };
            *row = typed_map(fields.into_iter().map(|(k, v)| {
                let value = v.as_i64().map(typed_int).unwrap_or(v);
                (k, value)
            }));
        }
        Some((opening, Value::Array(vec![json!("array"), std::mem::take(rows).into()])))
    }

    fn read(saved: Option<&Value>, opening: Option<&Value>) -> io::Result<Self> {
        if saved.is_some() != opening.is_some() { return Err(invalid("incomplete monetary journal")); }
        let mut extension = json!({});
        if let (Some(value), Some(base)) = (saved, opening) {
            extension["opening_base"] = json!(amount(base)?);
            let mut rows = Vec::new();
            for row in tagged(value, "array")? {
                let mut fields = serde_json::Map::new();
                for pair in map(row)? {
                    let key = pair[0].as_str().filter(|_| pair.as_array().is_some_and(|p| p.len() == 2))
                        .ok_or_else(|| invalid("invalid monetary voucher field"))?;
                    let value = match key {
                        "after_payments" | "minute" | "amount" => json!(amount(&pair[1])?),
                        _ => json!(pair[1].as_str().ok_or_else(|| invalid("invalid monetary voucher string"))?),
                    };
                    if fields.insert(key.into(), value).is_some() { return Err(invalid("duplicate monetary voucher field")); }
                }
                rows.push(Value::Object(fields));
            }
            if rows.is_empty() { return Err(invalid("empty monetary journal")); }
            extension["monetary_vouchers"] = Value::Array(rows);
        }
        Ok(serde_json::from_value(extension)?)
    }
}

pub struct Ledger {
    carry: Option<Carry>,
    exceptions: BTreeMap<String, BTreeSet<Exception>>,
    accounts: BTreeMap<String, Account>,
    // Derived from the same postings on live settlement and native replay.
    producer_clearing: producer_clearing::Positions,
    factory: firm_budget::Book,
    owner_accounts: OwnerAccounts,
    transaction_indexes: BTreeMap<String, usize>,
    last_minute: i64,
    budget: i64,
    money: MonetaryJournal,
    transactions: Vec<PostedReceipt>,
    regional: Option<RegionalLedger>,
}

// Store the journal in posting order, independently of the current account
// balances. Tagged JSON is a wire format, not a runtime payment record.
#[derive(Debug, PartialEq)]
struct PostedReceipt {
    id: Box<str>,
    from: Box<str>,
    to: Box<str>,
    currency: Box<str>,
    amount: i64,
    minute: i64,
    kind: Box<str>,
    reference: Box<str>,
    // Imported tagged maps can have a different field order or integer spelling.
    original: Option<Box<Value>>,
}

impl PostedReceipt {
    fn new(r: &Receipt<'_>, kind: &str, reference: &str) -> Self {
        Self {
            id: r.id.into(), from: r.from.into(), to: r.to.into(), currency: r.currency.into(),
            amount: r.amount, minute: r.minute, kind: kind.into(), reference: reference.into(),
            original: None,
        }
    }

    fn receipt(&self) -> Receipt<'_> {
        Receipt { id: &self.id, from: &self.from, to: &self.to, currency: &self.currency,
            amount: self.amount, minute: self.minute }
    }

    fn snapshot(&self) -> Value {
        self.original.as_deref().cloned()
            .unwrap_or_else(|| self.receipt().snapshot(&self.kind, &self.reference))
    }
}

struct RegionalLedger {
    reservations: BTreeMap<String, Reservation>,
    currency_budgets: Option<Value>,
    payment_batches: BTreeMap<String, Value>,
}

struct Reservation {
    account_id: String,
    amount: i64,
}

#[derive(Serialize)]
pub struct Balance<'a> {
    pub account_id: &'a str,
    pub denomination: &'a str,
    pub cash: i64,
    pub available: i64,
    pub reserved: i64,
}

pub struct PaymentLeg<'a> {
    pub id: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub amount: i64,
    pub kind: &'a str,
    pub reference: &'a str,
}

pub struct PersonalReceipt<'a> {
    pub id: &'a str,
    pub reference: &'a str,
    pub incoming: bool,
    pub kind: &'a str,
    pub minute: i64,
    pub amount: i64,
}

pub struct LedgerPayment<'a> {
    pub id: &'a str,
    pub denomination: &'a str,
    pub minute: i64,
    pub amount: i64,
}

struct Batch<'a> {
    ids: Vec<&'a str>,
    minute: i64,
}

#[derive(PartialEq)]
struct Receipt<'a> {
    id: &'a str,
    from: &'a str,
    to: &'a str,
    currency: &'a str,
    amount: i64,
    minute: i64,
}

impl Ledger {
    #[cfg(test)]
    pub(crate) fn posting_count(&self) -> usize { self.transactions.len() }

    #[cfg(test)]
    pub(crate) fn p73_consumables(&self, day: i64) -> ([i64; 2], [u64; 3]) {
        let minute = day * crate::formal_clock::MINUTES_PER_DAY;
        let mut cost = [0; 2];
        let mut deliveries = [0; 3];
        for r in self.transactions.iter().rev().take_while(|r| r.minute == minute) {
            let payer = if r.id.starts_with("facility-service:") { 0 }
                else if r.id.starts_with("line-service:") { 1 } else { continue };
            let good = match r.reference.as_ref() {
                "steel" => 0, "machinery" => 1, "railway_equipment" => 2,
                _ => panic!("unexpected maintenance input"),
            };
            assert!(r.amount > 0 && r.to.starts_with("account:market_receipts:"));
            cost[payer] += r.amount;
            deliveries[good] += 1;
        }
        (cost, deliveries)
    }

    #[cfg(test)]
    pub(crate) fn p73_reorders(&self, day: i64) -> BTreeMap<String, i64> {
        let minute = day * crate::formal_clock::MINUTES_PER_DAY;
        let mut spent = BTreeMap::new();
        for r in self.transactions.iter().rev().take_while(|r| r.minute == minute) {
            let Some(id) = r.id.strip_prefix("reorder:formal_shipment:") else { continue };
            assert_eq!(r.from.as_ref(), SOURCE);
            assert!(r.amount > 0 && self.has_payment_batch(&format!("formal_shipment:{id}")));
            *spent.entry(r.reference.to_string()).or_default() += r.amount;
        }
        spent
    }

    /// P70 audit definition: actual receipts to the manual wallet. A settlement
    /// boundary can share its timestamp with the following day's first posting.
    #[cfg(test)]
    pub(crate) fn p73_manual_receipts(&self, day: i64, skip: usize) -> (usize, i64) {
        let end = day * crate::formal_clock::MINUTES_PER_DAY;
        let start = self.transactions.partition_point(|r| r.minute < end - crate::formal_clock::MINUTES_PER_DAY);
        let amount = self.transactions.iter().skip(start + skip).filter(|r| {
            r.currency.as_ref() == CURRENCY && r.to.starts_with("account:cohort:producers:")
                && r.to.ends_with(":0") && matches!(r.kind.as_ref(), "wage" | "dividend" | "producer_receipts")
        }).map(|r| r.amount).sum();
        (self.transactions.iter().rev().take_while(|r| r.minute == end).count(), amount)
    }

    /// Account-only reads must not materialize the historical journal.
    pub(crate) fn cash_accounts(&self) -> impl Iterator<Item = (&str, &str, i64)> {
        self.accounts.iter().filter(|(_, a)| a.denomination == CURRENCY)
            .map(|(id, a)| (id.as_str(), a.role.as_str(), a.balance))
    }

    fn index_account(index: &mut OwnerAccounts, id: &str, account: &Account) {
        index.entry(account.owner.clone()).or_default()
            .entry(account.denomination.clone()).or_default().insert(id.to_owned());
    }

    fn insert_account(&mut self, id: String, account: Account) {
        debug_assert!(!self.accounts.contains_key(&id));
        Self::index_account(&mut self.owner_accounts, &id, &account);
        self.accounts.insert(id, account);
    }

    fn remove_account(&mut self, id: &str) {
        let Some(account) = self.accounts.remove(id) else { return; };
        let currencies = self.owner_accounts.get_mut(&account.owner).expect("indexed account owner");
        let ids = currencies.get_mut(&account.denomination).expect("indexed account currency");
        ids.remove(id);
        if ids.is_empty() {
            currencies.remove(&account.denomination);
        }
        if currencies.is_empty() {
            self.owner_accounts.remove(&account.owner);
        }
    }

    /// Open related zero-balance accounts together after checking their identifiers.
    pub(crate) fn open_merchant_accounts<'a>(
        &mut self, firm: &str, account: &str, residents: impl Iterator<Item = &'a str>,
    ) -> io::Result<()> {
        let mut personal = BTreeMap::new();
        for owner in residents {
            let key = self.new_personal_account(owner)?;
            if key == account || personal.insert(key, owner).is_some() { return Err(invalid("duplicate merchant account")); }
        }
        self.open_firm(firm, account, 0)?;
        for (id, owner) in personal { self.insert_account(id, Account::new(owner, PERSONAL_ROLE, 0)); }
        Ok(())
    }

    pub(crate) fn open_person_cash(&mut self, owner: &str) -> io::Result<()> {
        let account = self.new_personal_account(owner)?;
        self.insert_account(account, Account::new(owner, PERSONAL_ROLE, 0));
        Ok(())
    }

    fn new_personal_account(&self, owner: &str) -> io::Result<String> {
        let id = owner.strip_prefix("person:").filter(|id| !id.is_empty())
            .ok_or_else(|| invalid("invalid runtime personal account owner"))?;
        let account = format!("account:personal:{id}");
        if self.accounts.contains_key(&account) || self.default_account(owner).is_some() {
            return Err(invalid("personal account is already open"));
        }
        Ok(account)
    }

    pub(crate) fn open_firm(&mut self, owner: &str, account: &str, cash: i64) -> io::Result<()> {
        if !owner.starts_with("firm:") || !account.starts_with("account:")
            || self.accounts.contains_key(account) || self.default_account(owner).is_some()
            || !(0..=MAX_AMOUNT - self.base_money()).contains(&cash) || (cash != 0 && self.last_minute != 0)
        {
            return Err(invalid("invalid opening firm account"));
        }
        self.regional.get_or_insert_with(|| RegionalLedger {
            reservations: BTreeMap::new(), currency_budgets: None, payment_batches: BTreeMap::new(),
        });
        self.insert_account(account.to_owned(), Account::new(owner, "r1_firm", 0));
        if cash > 0 {
            if let Err(err) = self.fund_from_issue(&format!("opening:{owner}"), account, cash, 0, "opening_cash", owner) {
                self.remove_account(account);
                return Err(err);
            }
        }
        Ok(())
    }
    /// A new collective and its first settlement form a single operation.
    pub(crate) fn open_org_fund_with_payment(
        &mut self, organization: &OrgId, batch: &str, legs: &[PaymentLeg<'_>], minute: i64,
    ) -> io::Result<()> {
        let had_regional = self.regional.is_some();
        let account = self.open_org_fund(organization)?;
        if let Err(error) = self.batch_payment(batch, legs, minute, &BTreeMap::new()) {
            self.remove_account(&account);
            if !had_regional { self.regional = None; }
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn open_private_bank(&mut self, organization: &str) -> io::Result<String> {
        let org = OrgId::new(organization)?;
        if !organization.strip_prefix("organization:").is_some_and(|key| !key.is_empty()) {
            return Err(invalid("invalid commercial bank organization"));
        }
        self.open_special_org_account(&org, "commercial_bank")
    }

    /// A new institution cannot leave an empty licence behind if its subscriber
    /// cannot settle. The reserve is booked only against this same cash receipt.
    pub(crate) fn open_subscribed_bank(&mut self, organization: &str, payment: &str, payer: &str,
        capital: i64, reserve: i64, minute: i64) -> io::Result<String> {
        let hold = format!("private_credit:reserve:{organization}");
        if !(1..=capital).contains(&reserve) || self.regional.as_ref().is_some_and(|r| r.reservations.contains_key(&hold)) {
            return Err(invalid("invalid opening reserve for a subscribed bank"));
        }
        let had_regional = self.regional.is_some();
        let account = self.open_private_bank(organization)?;
        if let Err(error) = self.transfer(payment, payer, &account, capital, minute, "bank_capital", organization) {
            self.remove_account(&account);
            if !had_regional { self.regional = None; }
            return Err(error);
        }
        self.reserve_checked(&hold, &account, reserve)
            .expect("new bank account and fresh reserve key are funded by the posted subscription");
        Ok(account)
    }

    pub(crate) fn is_corridor_bank(&self,id:&str)->bool {self.accounts.get(id).is_some_and(|a|a.role=="commercial_bank")}

    pub(crate) fn private_bank_owners(&self) -> impl Iterator<Item = &str> {
        self.accounts.values().filter(|a| a.role == "commercial_bank").map(|a| a.owner.as_str())
    }

    pub(crate) fn open_org_fund(&mut self, org: &OrgId) -> io::Result<String> {
        let id = Self::org_fund_account_id(org);
        if self.accounts.contains_key(&id)
            || self.default_account(org.as_str()).is_some_and(|a| self.accounts[a.account_id].role != "commercial_bank") {
            return Err(invalid("organization civic fund already open or incompatible"));
        }
        self.regional.get_or_insert_with(|| RegionalLedger {
            reservations: BTreeMap::new(), currency_budgets: None, payment_batches: BTreeMap::new(),
        });
        self.insert_account(id.clone(), Account::new(org.as_str(), CIVIC_FUND_ROLE, 0));
        Ok(id)
    }

    pub(crate) fn org_fund_account_id(org: &OrgId) -> String {
        format!("account:org_civic:{}", org.as_str())
    }

    pub(crate) fn buy_for_org_fund(&mut self, org: &OrgId, market: &str, reference: &str, amount: i64, minute: i64) -> io::Result<()> {
        let from = self.org_fund(org).ok_or_else(|| invalid("missing civic fund"))?.account_id.to_owned();
        self.buy_from_account(&from, market, reference, amount, minute)
    }

    fn open_special_org_account(&mut self, org: &OrgId, role: &str) -> io::Result<String> {
        if self.default_account(org.as_str()).is_some_and(|a| self.accounts[a.account_id].role != CIVIC_FUND_ROLE) {
            return Err(invalid("organization account already open"));
        }
        let id = Self::org_account_id(org, false);
        if self.accounts.contains_key(&id) { return Err(invalid("organization account already open")); }
        self.regional.get_or_insert_with(|| RegionalLedger {
            reservations: BTreeMap::new(), currency_budgets: None, payment_batches: BTreeMap::new(),
        });
        self.insert_account(id.clone(), Account::new(org.as_str(), role, 0));
        Ok(id)
    }

    pub(crate) fn org_fund(&self, org: &OrgId) -> Option<Balance<'_>> {
        let (id, a) = self.accounts.get_key_value(&Self::org_fund_account_id(org))?;
        (a.owner == org.as_str() && a.role == CIVIC_FUND_ROLE && a.denomination == CURRENCY)
            .then_some(Balance { account_id: id, denomination: &a.denomination,
                cash: a.balance, reserved: a.reserved, available: a.balance - a.reserved })
    }

    pub(crate) fn org_fund_receipts(&self, org: &OrgId) -> impl Iterator<Item = PersonalReceipt<'_>> {
        self.receipts_for_account(self.org_fund(org).map(|a| a.account_id))
    }

    pub(crate) fn organization_fund_ids(&self) -> impl Iterator<Item = &str> {
        self.accounts.values().filter(|a| a.role == CIVIC_FUND_ROLE).map(|a| a.owner.as_str())
    }

    pub fn personal_receipts(&self, owner: &str) -> impl Iterator<Item = PersonalReceipt<'_>> {
        self.receipts_for_account(self.default_account(owner).map(|balance| balance.account_id))
    }

    pub(crate) fn account_receipts<'a>(&'a self, balance: &Balance<'a>) -> impl Iterator<Item = PersonalReceipt<'a>> {
        self.receipts_for_account(Some(balance.account_id))
    }

    pub(crate) fn account_holds<'a>(&'a self, balance: &Balance<'a>) -> impl Iterator<Item = (&'a str, i64)> {
        let id = balance.account_id;
        self.regional.iter().flat_map(|r| r.reservations.iter())
            .filter(move |(_, row)| row.account_id == id)
            .map(|(key, row)| (key.as_str(), row.amount))
    }

    fn receipts_for_account<'a>(&'a self, account: Option<&'a str>) -> impl Iterator<Item = PersonalReceipt<'a>> {
        let indices = account.map_or(&[][..], |id| self.accounts[id].receipts.as_slice());
        indices.iter().rev().map(move |&index| {
            let row = &self.transactions[index];
            PersonalReceipt {
                id: &row.id, reference: &row.reference, incoming: Some(&*row.to) == account,
                kind: &row.kind, minute: row.minute, amount: row.amount,
            }
        })
    }

    pub(crate) fn last_minute(&self) -> i64 { self.last_minute }

    pub fn monetary_vouchers(&self) -> &[MonetaryVoucher] { &self.money.monetary_vouchers }

    pub fn base_money(&self) -> i64 { self.budget }

    /// The monitor only needs to revisit the account balances after a posting,
    /// a change to the account directory, a voucher or a clock step.
    pub fn cash_book_position(&self) -> (usize, usize, usize, i64, i64) {
        (self.accounts.len(), self.transactions.len(), self.monetary_vouchers().len(), self.last_minute, self.budget)
    }

    pub fn cash_difference_centimes(&self) -> i128 {
        let (net, authorized) = self.cash_conservation();
        net - authorized
    }

    pub fn derived_deposits(&self, bank: &str) -> i64 {
        self.money.liabilities.get(bank).copied().unwrap_or(0)
    }

    /// Transferable balances include deposits. Net out the issuing banks' matching liabilities.
    pub(crate) fn cash_conservation(&self) -> (i128, i128) {
        let balances: i128 = self.accounts.values().filter(|a| a.denomination == CURRENCY)
            .map(|a| i128::from(a.balance)).sum();
        let deposits: i128 = self.money.liabilities.values().copied().map(i128::from).sum();
        let opening = self.money.opening_base.unwrap_or(self.budget);
        let authorized = self.monetary_vouchers().iter().fold(i128::from(opening), |base, entry| {
            match entry.kind {
                MonetaryVoucherKind::CurrencyIssuance => base + i128::from(entry.amount),
                MonetaryVoucherKind::CurrencyRetirement => base - i128::from(entry.amount),
                MonetaryVoucherKind::BankDepositCreation => base,
            }
        });
        (balances - deposits, authorized)
    }

    #[cfg(test)]
    pub(crate) fn cash_by_other_currency(&self) -> BTreeMap<&str, i128> {
        let mut totals = BTreeMap::new();
        for account in self.accounts.values().filter(|row| row.denomination != CURRENCY) {
            *totals.entry(account.denomination.as_str()).or_default() += i128::from(account.balance);
        }
        totals
    }

    pub fn issue_currency(&mut self, id: &str, to: &str, amount: i64, minute: i64) -> io::Result<()> {
        self.post_money(id, MonetaryVoucherKind::CurrencyIssuance, to, None, amount, minute)
    }

    pub fn retire_currency(&mut self, id: &str, from: &str, amount: i64, minute: i64) -> io::Result<()> {
        self.post_money(id, MonetaryVoucherKind::CurrencyRetirement, from, None, amount, minute)
    }

    pub fn create_bank_deposit(&mut self, id: &str, bank: &str, to: &str, amount: i64, minute: i64) -> io::Result<()> {
        self.post_money(id, MonetaryVoucherKind::BankDepositCreation, to, Some(bank), amount, minute)
    }

    fn post_money(&mut self, id: &str, kind: MonetaryVoucherKind, account: &str, bank: Option<&str>,
        amount: i64, minute: i64) -> io::Result<()> {
        self.apply_voucher(MonetaryVoucher {
            id: id.into(), kind, account: account.into(), bank: bank.map(str::to_owned),
            amount, minute, after_payments: self.transactions.len(),
        })
    }

    fn apply_voucher(&mut self, voucher: MonetaryVoucher) -> io::Result<()> {
        use MonetaryVoucherKind::*;
        let amount = voucher.amount;
        if voucher.id.trim().is_empty() || self.transaction_indexes.contains_key(&voucher.id)
            || self.money.ids.contains(&voucher.id) || !(1..=MAX_AMOUNT).contains(&amount)
            || !(self.last_minute..=MAX_AMOUNT).contains(&voucher.minute)
            || self.carry.as_ref().is_some_and(|c| voucher.minute < c.cutoff)
            || voucher.bank.is_some() != (voucher.kind == BankDepositCreation)
        {
            return Err(invalid("invalid or repeated monetary voucher"));
        }
        let account = self.accounts.get(&voucher.account).filter(|a| a.denomination == CURRENCY)
            .ok_or_else(|| invalid("invalid monetary account"))?;
        if voucher.kind != CurrencyRetirement && account.balance > MAX_AMOUNT - amount {
            return Err(invalid("monetary credit exceeds account limit"));
        }
        let previous_base = self.budget;
        let delta = match voucher.kind {
            CurrencyIssuance => {
                if self.base_money() > MAX_AMOUNT - amount { return Err(invalid("currency issuance exceeds limit")); }
                self.budget += amount;
                amount
            }
            CurrencyRetirement => {
                if amount > self.base_money() || amount > account.balance - account.reserved {
                    return Err(invalid("insufficient unreserved currency for retirement"));
                }
                self.budget -= amount;
                -amount
            }
            BankDepositCreation => {
                let bank = voucher.bank.as_deref().unwrap();
                if !self.accounts.get(bank).is_some_and(|a| a.role == "commercial_bank" && a.denomination == CURRENCY)
                    || matches!(account.role.as_str(), "commercial_bank" | "opening_source")
                    || self.derived_deposits(bank) > MAX_AMOUNT - amount
                {
                    return Err(invalid("invalid deposit issuer, beneficiary or liability"));
                }
                *self.money.liabilities.entry(bank.into()).or_default() += amount;
                amount
            }
        };
        self.money.opening_base.get_or_insert(previous_base);
        self.accounts.get_mut(&voucher.account).unwrap().balance += delta;
        self.last_minute = voucher.minute;
        self.money.ids.insert(voucher.id.clone());
        self.money.monetary_vouchers.push(voucher);
        Ok(())
    }

    pub(crate) fn private_credit_receipts(&self) -> impl Iterator<Item = (&str, &str, &str, &str, i64, i64)> {
        self.transactions.iter().filter(|r| r.id.starts_with("private_credit:"))
            .map(|r| (&*r.id, &*r.from, &*r.to, &*r.kind, r.minute, r.amount))
    }

    // Only posted merchandise principal participates in issuer clearing.
    pub(crate) fn bullion_invoices(&self, start: i64, end: i64) -> impl Iterator<Item=(&str, &str, &str, i64)> {
        let first = self.transactions.partition_point(|r| r.minute < start);
        self.transactions[first..].iter().take_while(move |r| r.minute < end)
            .filter(|r| (r.kind.as_ref() == "goods" && r.id.starts_with("goods:formal_shipment:"))
                || (r.kind.as_ref() == "freight_sale" && r.id.starts_with("sale:freight-lot:")))
            .map(|r| (&*r.id, self.accounts[&*r.from].owner.as_str(), self.accounts[&*r.to].owner.as_str(), r.amount))
    }

    pub(crate) fn registered_account_owner(&self, account: &str) -> Option<&str> {
        Some(&self.accounts.get(account)?.owner)
    }

    pub(crate) fn payment_party(&self, id: &str, sender: bool) -> Option<&str> {
        let account: &str = if let Some(index) = self.transaction_indexes.get(id) {
            let r = &self.transactions[*index];
            if sender { &r.from } else { &r.to }
        } else {
            let (payer, firm, _, _) = self.partnership(id)?;
            if sender { payer } else { firm }
        };
        self.registered_account_owner(account)
    }

    pub(crate) fn has_purchase(&self, owner: &str, record: &str) -> bool {
        let account = self.default_account(owner).map(|balance| balance.account_id);
        self.transaction_indexes.get(&format!("purchase:{record}"))
            .is_some_and(|index| Some(&*self.transactions[*index].from) == account)
    }

    pub(crate) fn initialize_people<'a>(endowments: impl IntoIterator<Item = (&'a str, i64)>) -> io::Result<Self> {
        let mut ledger = Self {
            accounts: BTreeMap::new(),
            carry: None,
            exceptions: Default::default(),
            producer_clearing: Default::default(),
            factory: Default::default(),
            owner_accounts: OwnerAccounts::new(),
            transaction_indexes: BTreeMap::new(),
            last_minute: 0,
            budget: 0,
            money: MonetaryJournal::default(),
            transactions: Vec::new(),
            regional: None,
        };
        ledger.insert_account(SOURCE.to_owned(), Account::new(SOURCE_OWNER, "opening_source", 0));
        let mut people = Vec::new();
        let mut total = 0;
        for (person, cash) in endowments {
            let person_key = person.strip_prefix("person:").filter(|key| !key.is_empty())
                .ok_or_else(|| invalid("invalid opening person ID"))?;
            let account_id = format!("account:personal:{person_key}");
            if !(0..=MAX_AMOUNT - total).contains(&cash)
                || ledger.accounts.contains_key(&account_id)
            {
                return Err(invalid("invalid endowment or repeated opening person"));
            }
            ledger.insert_account(account_id.clone(), Account::new(person, PERSONAL_ROLE, 0));
            total += cash;
            people.push((person, account_id, cash));
        }
        if total > 0 { ledger.issue_currency("issuance:opening:people", SOURCE, total, 0)?; }
        for (person, account_id, cash) in people {
            if cash > 0 {
                let id = format!("opening:{person}");
                ledger.transfer(&id, SOURCE, &account_id, cash, 0, "opening_cash", person)?;
            }
        }
        Ok(ledger)
    }

    pub(crate) fn buy_from_market(
        &mut self, buyer: &str, market: &str, reference: &str, amount: i64, minute: i64,
    ) -> io::Result<()> {
        let account = self.default_account(buyer).ok_or_else(|| invalid("missing personal cash account"))?;
        let from = account.account_id.to_owned();
        self.buy_from_account(&from, market, reference, amount, minute)
    }

    fn buy_from_account(
        &mut self, from: &str, market: &str, reference: &str, amount: i64, minute: i64,
    ) -> io::Result<()> {
        if !matches!(self.accounts[from].role.as_str(), PERSONAL_ROLE | "r1_firm" | CIVIC_FUND_ROLE) {
            return Err(invalid("buyer lacks a spending account"));
        }
        let (to, created) = self.market_receipts_account(market)?;
        let id = format!("purchase:{reference}");
        let result = self.transfer(&id, from, &to, amount, minute, "purchase", reference);
        if result.is_err() && created {
            self.remove_account(&to);
        }
        result
    }

    pub(crate) fn market_account_id(market: &str) -> String { format!("account:market_receipts:{market}") }

    fn market_receipts_account(&mut self, market: &str) -> io::Result<(String, bool)> {
        let to = Self::market_account_id(market);
        let created = !self.accounts.contains_key(&to);
        if created {
            if self.default_account(market).is_some() {
                return Err(invalid("market already has a different account"));
            }
            self.insert_account(to.clone(), Account::new(market, MARKET_ROLE, 0));
        } else {
            let seller = &self.accounts[&to];
            if seller.role != MARKET_ROLE || seller.owner != market || seller.denomination != CURRENCY {
                return Err(invalid("invalid market receipt account"));
            }
        }
        Ok((to, created))
    }

    pub(crate) fn covered_draft_holds(&self) -> impl Iterator<Item = (&str, &str, i64)> {
        self.regional.iter().flat_map(|r| r.reservations.range("covered-draft:".to_owned()..))
            .take_while(|(id, _)| id.starts_with("covered-draft:"))
            .map(|(id, row)| (id.as_str(), row.account_id.as_str(), row.amount))
    }

    pub(crate) fn buy_covered_draft(&mut self, id: &str, acceptor: &str, face: i64,
        advance: &PaymentLeg<'_>, minute: i64) -> io::Result<()> {
        let hold = format!("covered-draft:{id}");
        if self.regional.as_ref().is_none_or(|r| r.reservations.contains_key(&hold)) {
            return Err(invalid("duplicate covered acceptance"));
        }
        self.reserve_checked(&hold, acceptor, face)?;
        if let Err(e) = self.transfer(advance.id, advance.from, advance.to, advance.amount, minute,
            advance.kind, advance.reference) {
            self.release_checked(&hold, face)?;
            return Err(e);
        }
        Ok(())
    }

    pub(crate) fn collect_covered_draft(&mut self, id: &str, face: i64, legs: &[PaymentLeg<'_>],
        minute: i64) -> io::Result<()> {
        let hold = format!("covered-draft:{id}");
        if !self.regional.as_ref().and_then(|r| r.reservations.get(&hold)).is_some_and(|r|
            r.amount == face && legs.iter().all(|leg| leg.from == r.account_id)
            && legs.iter().map(|leg| i128::from(leg.amount)).sum::<i128>() == i128::from(face)) {
            return Err(invalid("acceptance cover differs from its collection"));
        }
        self.commit_batch(&hold, legs, minute, &BTreeMap::from([(hold.as_str(), face)]))
    }

    pub(crate) fn worker_guarantees(&self)->impl Iterator<Item=&str>{
        self.regional.iter().flat_map(|r|r.reservations.keys())
            .filter(|k|k.starts_with("worker-guarantee:")).map(String::as_str)
    }

    pub(crate) fn consumer_batch(&self,id:&str,minute:i64,tickets:&[String],releases:&BTreeMap<String,i64>)->bool{
        let expected=typed_map([
            ("transactions", json!(["array", tickets])),
            ("releases", typed_map(releases.iter().map(|(id,amount)|(id.as_str(),typed_int(*amount))))),
            ("minute", typed_int(minute)),
        ]);
        self.regional.as_ref().and_then(|r|r.payment_batches.get(id))==Some(&expected)
    }

    pub(crate) fn consumer_hold_keys(&self)->impl Iterator<Item=&str>{
        self.regional.iter().flat_map(|r|r.reservations.keys())
            .filter(|k|k.starts_with("consumer-capital:")).map(String::as_str)
    }

    pub(crate) fn pension_hold_keys(&self)->impl Iterator<Item=&str>{
        self.regional.iter().flat_map(|r|r.reservations.keys())
            .filter(|k|k.starts_with("pension-saving:")).map(String::as_str)
    }

    pub(crate) fn character_action_holds(&self) -> impl Iterator<Item = (&str, &str, i64)> {
        self.regional.iter().flat_map(|r| r.reservations.iter())
            .filter(|(id, _)| id.starts_with("character-action-capital:"))
            .map(|(id, row)| (id.as_str(), row.account_id.as_str(), row.amount))
    }

    // The ledger hold is the only persistent equipment request. It carries
    // a buyer budget, not a claim on any seller's stock or cargo capacity.
    pub(crate) fn machine_holds(&self) -> impl Iterator<Item = (&str, &str, i64)> {
        self.regional.iter().flat_map(|r| r.reservations.range("machine-order:".to_owned()..))
            .take_while(|(id, _)| id.starts_with("machine-order:"))
            .map(|(id, row)| (id.as_str(), row.account_id.as_str(), row.amount))
    }

    pub(crate) fn counter_holds(&self) -> impl Iterator<Item = (&str, &str, i64)> {
        self.regional.iter().flat_map(|r| r.reservations.range("counter:".to_owned()..))
            .take_while(|(id, _)| id.starts_with("counter:"))
            .map(|(id, row)| (id.as_str(), row.account_id.as_str(), row.amount))
    }

    /// Release the entire order hold and settle both the market's goods and the shop's labor.
    pub(crate) fn settle_counter_purchase(
        &mut self, person: &str, market: &str, firm: &str, hold: &str, reference: &str,
        goods: i64, fee: i64, minute: i64,
    ) -> io::Result<()> {
        let payer = self.default_account(person).ok_or_else(|| invalid("缺少订货人账户。"))?.account_id.to_owned();
        let merchant = self.default_account(firm).ok_or_else(|| invalid("缺少商号账户。"))?.account_id.to_owned();
        let reserved = self.regional.as_ref().and_then(|r| r.reservations.get(hold))
            .filter(|r| r.account_id == payer && goods.checked_add(fee).is_some_and(|cost| cost <= r.amount))
            .ok_or_else(|| invalid("订货准备金不足。"))?.amount;
        let (seller, created) = self.market_receipts_account(market)?;
        let result = self.batch_payment(hold, &[
            PaymentLeg { id: &format!("purchase:{reference}"), from: &payer, to: &seller, amount: goods, kind: "purchase", reference },
            PaymentLeg { id: &format!("service:{hold}"), from: &payer, to: &merchant, amount: fee, kind: "service_fee", reference: hold },
        ], minute, &BTreeMap::from([(hold, reserved)]));
        if result.is_err() && created { self.remove_account(&seller); }
        result
    }

    // Keep the distribution receipt for payment history. Only its preceding voucher
    // creates money, and neither leg survives a failed distribution.
    fn fund_from_issue(&mut self, id: &str, to: &str, amount: i64, minute: i64,
        kind: &str, reference: &str) -> io::Result<()> {
        if self.transaction_indexes.contains_key(id) { return Err(invalid("duplicate distribution")); }
        let previous = self.last_minute;
        self.issue_currency(&format!("issuance:{id}"), SOURCE, amount, minute)?;
        if let Err(err) = self.transfer(id, SOURCE, to, amount, minute, kind, reference) {
            self.rollback_issue(SOURCE, previous);
            return Err(err);
        }
        Ok(())
    }

    fn rollback_issue(&mut self, credited: &str, previous: i64) {
        let issue = self.money.monetary_vouchers.pop().unwrap();
        debug_assert_eq!(issue.kind, MonetaryVoucherKind::CurrencyIssuance);
        self.money.ids.remove(&issue.id);
        self.budget -= issue.amount;
        if self.money.monetary_vouchers.is_empty() { self.money.opening_base = None; }
        self.accounts.get_mut(credited).unwrap().balance -= issue.amount;
        self.last_minute = previous;
    }

    /// Whole-world initialization only. The subscription converts a specific
    /// opening endowment; it is not an ongoing line of wholesale credit.
    pub(crate) fn subscribe_opening_capital(&mut self, market: &str, till: &mut f64, amount: i64,
        reference: &str, pay: impl FnOnce(&mut Self, &str) -> io::Result<()>) -> io::Result<()> {
        if self.last_minute != 0 || !reference.starts_with("market_subscription:firm:market_opening_")
            || !(1..=MAX_AMOUNT).contains(&amount) || !till.is_finite() || *till < amount as f64 {
            return Err(invalid("insufficient or invalid opening capital"));
        }
        self.post_conversion(market, amount, reference, 0, "opening_cash", pay)?;
        *till -= amount as f64;
        Ok(())
    }

    /// The callback must leave the ledger unchanged on failure. Never debit
    /// backing until both the issuance and the actual payment have succeeded.
    pub(crate) fn pay_with_market_reserve(
        &mut self, market: &str, stock: &mut crate::formal_macro::Redeemable, reserve: i64,
        reference: &str, minute: i64, pay: impl FnOnce(&mut Self, &str) -> io::Result<()>,
    ) -> io::Result<()> {
        if !(0..=stock.amount().min(MAX_AMOUNT)).contains(&reserve) {
            return Err(invalid("insufficient redeemable wholesale reserve"));
        }
        if reserve == 0 { return pay(self, market); }
        self.post_conversion(market, reserve, reference, minute, "reserve_conversion", pay)?;
        stock.spend(reserve);
        Ok(())
    }

    fn post_conversion(&mut self, market: &str, reserve: i64, reference: &str, minute: i64,
        kind: &str, pay: impl FnOnce(&mut Self, &str) -> io::Result<()>) -> io::Result<()> {
        let id = format!("{kind}:{market}:{reference}");
        let (account, created) = self.market_receipts_account(market)?;
        let previous_minute = self.last_minute;
        if let Err(error) = self.fund_from_issue(&id, &account, reserve, minute, kind, market) {
            if created { self.remove_account(&account); }
            return Err(error);
        }
        if let Err(error) = pay(self, market) {
            self.transactions.pop();
            self.accounts.get_mut(SOURCE).unwrap().receipts.pop();
            self.accounts.get_mut(&account).unwrap().receipts.pop();
            self.transaction_indexes.remove(&id);
            self.rollback_issue(&account, previous_minute);
            if created { self.remove_account(&account); }
            return Err(error);
        }
        Ok(())
    }

    /// Redeem posted market receipts into the background producers' physical cashbook.
    /// The scenario clearing account holds the matching ledger leg.
    pub(crate) fn redeem_producer_receipts(&mut self, market:&str, center:&str, due:i64, minute:i64) -> io::Result<i64> {
        let paid = due.min(self.market_cash(market));
        if paid > 0 {
            self.transfer(&format!("producer-receipts:{center}:{minute}"), &Self::market_account_id(market),
                SOURCE,paid,minute,"producer_receipts",center)?;
        }
        Ok(paid)
    }

    pub(crate) fn ensure_market_seller(&mut self, market: &str) -> io::Result<()> {
        self.market_receipts_account(market).map(|_| ())
    }

    /// Opening a previously unused seller is part of the payment. A refused
    /// batch must not leave even an empty account or an owner index behind.
    pub(crate) fn with_market_seller(&mut self, market: &str,
        post: impl FnOnce(&mut Self) -> io::Result<()>) -> io::Result<()> {
        let (account, created) = self.market_receipts_account(market)?;
        let result = post(self);
        if created && result.is_err() { self.remove_account(&account); }
        result
    }

    /// This fiscal signal uses actual debits from the sales collector,
    /// not statutory rates, forecasts, or an inferred household tax receipt.
    pub(crate) fn settled_market_levy(&self, market: &str, from: i64, to: i64) -> i64 {
        let id = Self::market_account_id(market);
        self.receipts_for_account(self.accounts.contains_key(&id).then_some(id.as_str()))
            .take_while(|r| r.minute >= from).filter(|r| r.minute < to && !r.incoming && r.kind == "market_levy")
            .fold(0_i64, |sum, r| sum.saturating_add(r.amount))
    }

    pub(crate) fn unremitted_sales_tax(&self, market: &str, minute: i64) -> i64 {
        let collector = Self::market_account_id(market);
        let net = self.receipts_for_account(self.accounts.contains_key(&collector).then_some(collector.as_str()))
            .take_while(|r| r.minute == minute).fold(0_i128, |sum, r| {
                if r.incoming && r.kind == "producer_receipts" && r.id.starts_with("sale-levy-funding:") {
                    sum + i128::from(r.amount)
                } else if !r.incoming && r.kind == "market_levy" && r.id.starts_with("levy:") {
                    sum - i128::from(r.amount)
                } else { sum }
            });
        net.clamp(0, i128::from(self.market_cash(market))) as i64
    }

    pub(crate) fn room_for_receipt(&self, account: &str) -> Option<i64> {
        self.accounts.get(account).map(|a| MAX_AMOUNT - a.balance)
    }

    pub(crate) fn market_cash(&self, market: &str) -> i64 {
        self.accounts.get(&Self::market_account_id(market))
            .filter(|a| a.owner == market && a.role == MARKET_ROLE)
            .map_or(0, |a| a.balance - a.reserved)
    }

    pub(crate) fn treasury_account(&mut self, government: &str) -> io::Result<String> {
        let id = format!("account:treasury:{government}");
        if !self.accounts.contains_key(&id) {
            self.insert_account(id.clone(), Account::new(government, "public_treasury", 0));
        }
        let account = &self.accounts[&id];
        if account.owner != government || account.role != "public_treasury" { return Err(invalid("invalid treasury")); }
        Ok(id)
    }

    /// Validate a single funded, same-currency treasury debit without creating
    /// an account or posting a receipt; the associated cession may still fail.
    pub(crate) fn preflight_peace_payment(&self, id: &str, payer: &str, payee: &str, centimes: i64, minute: i64) -> io::Result<()> {
        let payer_id = format!("account:treasury:{payer}");
        let payee_id = format!("account:treasury:{payee}");
        let funded = self.accounts.get(&payer_id).is_some_and(|a| a.owner == payer
            && a.role == "public_treasury" && a.denomination == CURRENCY
            && a.balance - a.reserved >= centimes);
        let recipient = self.accounts.get(&payee_id).is_none_or(|a| a.owner == payee
            && a.role == "public_treasury" && a.denomination == CURRENCY
            && a.balance.checked_add(centimes).is_some_and(|next| next <= MAX_AMOUNT));
        if payer == payee || !funded || !recipient || !(1..=MAX_AMOUNT).contains(&centimes)
            || self.regional.is_none() || self.money.ids.contains(id) || self.transaction_indexes.contains_key(id)
            || minute < self.last_minute || self.carry.as_ref().is_some_and(|carry| minute < carry.cutoff)
        {
            return Err(invalid("一次性和平赔款须由国库足额支付"));
        }
        Ok(())
    }

    pub(crate) fn bond_investor(&self, owner: &str) -> Option<Balance<'_>> {
        self.default_account(owner).filter(|a| matches!(self.accounts[a.account_id].role.as_str(),
            PERSONAL_ROLE | "r1_firm" | CIVIC_FUND_ROLE | "public_treasury"))
    }

    pub(crate) fn debt_receipts(&self) -> impl Iterator<Item = (&str, &str, &str, &str, &str, i64, i64)> {
        self.transactions.iter().filter(|r| matches!(&*r.kind,
            "bond_issue" | "bond_interest" | "bond_principal" | "war_reparations"))
            .map(|r| (&*r.reference, &*r.kind, &*r.id, &*r.from, &*r.to, r.minute, r.amount))
    }

    pub(crate) fn treasuries(&self) -> impl Iterator<Item = &str> {
        self.accounts.values().filter(|a| a.role == "public_treasury").map(|a| a.owner.as_str())
    }

    pub(crate) fn counter_only(&self, account: &str) -> bool {
        self.accounts.get(account).is_some_and(|a| !a.summary.non_counter_funding)
    }

    pub(crate) fn retained_for_dividend(&self, account: &str, minute: i64) -> i128 {
        let a = &self.accounts[account];
        if a.summary.last_dividend == Some(minute) { 0 } else { a.summary.retained }
    }

    pub(crate) fn operating_result(&self, account: &str, since: i64) -> i128 {
        self.accounts.get(account).map_or(0, |a| a.summary.operating.range(since..).map(|(_, value)| value).sum())
    }

    pub(crate) fn ensure_transport_account(&mut self) -> io::Result<()> {
        if let Some(account) = self.accounts.get(TRANSPORT_ACCOUNT) {
            return if account.owner == TRANSPORT_OWNER && account.role == TRANSPORT_ROLE && account.denomination == CURRENCY {
                Ok(())
            } else {
                Err(invalid("运输收款账户身份不符。"))
            };
        }
        if self.default_account(TRANSPORT_OWNER).is_some() {
            return Err(invalid("运输收款方已绑定其他账户。"));
        }
        self.insert_account(TRANSPORT_ACCOUNT.to_owned(), Account::new(TRANSPORT_OWNER, TRANSPORT_ROLE, 0));
        Ok(())
    }

    pub(crate) fn is_carrier_account(&self, id: &str) -> bool {
        self.accounts.get(id).is_some_and(|account| account.denomination == CURRENCY
            && matches!(account.role.as_str(), "r1_carrier" | "r1_firm" | CIVIC_FUND_ROLE | PERSONAL_ROLE))
    }

    pub(crate) fn posted_amount(&self, id: &str, from: &str, to: &str, kind: &str, reference: &str) -> Option<i64> {
        let row = self.transactions.get(*self.transaction_indexes.get(id)?)?;
        (&*row.from == from && &*row.to == to && &*row.currency == CURRENCY
            && &*row.kind == kind && &*row.reference == reference).then_some(row.amount)
    }

    pub(crate) fn has_payment(&self, id: &str, from: &str, to: &str, amount: i64, kind: &str, reference: &str) -> bool {
        self.posted_amount(id, from, to, kind, reference) == Some(amount)
            || kind == "equity_issue" && id.strip_prefix("partnership:") == Some(reference)
                && self.partnership(id).is_some_and(|(payer, firm, stake, _)|
                    payer == from && firm == to && *stake == amount)
    }

    pub(crate) fn material_receipt_count(&self) -> usize {
        self.transaction_indexes.range("material:".to_owned()..)
            .take_while(|(id, _)| id.starts_with("material:")).count()
    }

    pub(crate) fn payment_minute(&self, id: &str) -> Option<i64> {
        self.payment(id).map(|payment| payment.minute).or_else(|| self.partnership(id).map(|row| row.3))
    }

    pub(crate) fn has_payment_batch(&self, id: &str) -> bool {
        self.regional.as_ref().is_some_and(|regional| regional.payment_batches.contains_key(id))
    }

    pub(crate) fn retrofit_batches(&self) -> impl Iterator<Item = &str> {
        self.regional.iter().flat_map(|r| r.payment_batches.range("pm-order:".to_owned()..)
            .take_while(|(id, _)| id.starts_with("pm-order:"))
            .map(|(id, _)| id.as_str()))
    }

    pub(crate) fn payment_batch_ids(&self, id: &str) -> Option<&[Value]> {
        let batch = self.regional.as_ref()?.payment_batches.get(id)?;
        tagged(lookup(map(batch).ok()?, "transactions")?, "array").ok()
    }

    pub(crate) fn payment(&self, id: &str) -> Option<LedgerPayment<'_>> {
        let row = &self.transactions[*self.transaction_indexes.get(id)?];
        Some(LedgerPayment {
            id: &row.id, denomination: &row.currency, minute: row.minute, amount: row.amount,
        })
    }

    pub(crate) fn freight_transaction_counts(&self) -> (usize, usize, usize) {
        let count = |prefix: &str| self.transaction_indexes.range(prefix.to_owned()..)
            .take_while(|(id, _)| id.starts_with(prefix)).count();
        (count("purchase:freight-lot:"), count("sale:freight-lot:"), count("transport:carrier:"))
    }

    pub(crate) fn pay_market_bid(&mut self, market: &str, seller: &str, reference: &str, amount: i64, minute: i64) -> io::Result<()> {
        let id = format!("sale:{reference}");
        if self.transaction_indexes.contains_key(&id) {
            return Err(invalid("freight sale has already been settled"));
        }
        let from = Self::market_account_id(market);
        let market_account = self.accounts.get(&from).filter(|a| a.role == MARKET_ROLE && a.owner == market && a.denomination == CURRENCY)
            .ok_or_else(|| invalid("目的地市场尚无实收资金。"))?;
        if amount > market_account.balance - market_account.reserved {
            return Err(invalid("目的地市场的可用实收资金不足。"));
        }
        let to = self.default_account(seller).map(|balance| balance.account_id.to_owned())
            .filter(|id| matches!(self.accounts[id].role.as_str(), PERSONAL_ROLE | "r1_firm" | CIVIC_FUND_ROLE))
            .ok_or_else(|| invalid("货主缺少个人现金账户。"))?;
        // Non-regional legacy ledgers have no reservation book.
        if self.regional.is_none() {
            return self.transfer(&id, &from, &to, amount, minute, "freight_sale", reference);
        }
        let leg = PaymentLeg { id: &id, from: &from, to: &to, amount, kind: "freight_sale", reference };
        self.checkout_counter(&id, &[leg], minute)
    }

    fn post(&mut self, receipt: Receipt<'_>, kind: &str, reference: &str) -> io::Result<()> {
        if let Some(&index) = self.transaction_indexes.get(receipt.id) {
            let old = &self.transactions[index];
            if old.receipt() == receipt && &*old.kind == kind && &*old.reference == reference {
                return Ok(());
            }
            return Err(invalid("formal transaction ID conflicts with a recorded payment"));
        }
        if receipt.id.is_empty() || self.money.ids.contains(receipt.id) || reference.is_empty() || !valid_kind(kind, self.regional.is_some())
            || receipt.minute < self.last_minute || self.carry.as_ref().is_some_and(|c| receipt.minute < c.cutoff)
            || !(1..=MAX_AMOUNT).contains(&receipt.amount)
        {
            return Err(invalid("invalid or out-of-order formal transaction"));
        }
        self.apply_receipts(std::slice::from_ref(&receipt), &BTreeMap::new())?;
        let factory_cash = self.factory.tracks(receipt.from).then(|| self.accounts[receipt.from].balance);
        self.append_receipt(receipt, kind, reference, factory_cash);
        Ok(())
    }

    fn index_receipt(&mut self, receipt: &Receipt<'_>, index: usize, kind: &str, reference: &str) {
        for (id, incoming) in [(receipt.from, false), (receipt.to, true)] {
            let account = self.accounts.get_mut(id).unwrap();
            account.receipts.push(index);
            if account.firm_role() {
                account.summary.record(receipt, kind, reference, incoming);
            }
        }
        self.producer_clearing.record(receipt, kind, reference);
    }

    fn append_receipt(
        &mut self, receipt: Receipt<'_>, kind: &str, reference: &str, factory_cash: Option<i64>,
    ) {
        if let Some(closing) = factory_cash {
            self.factory.debit(&receipt, reference, closing);
        }
        self.index_receipt(&receipt, self.transactions.len(), kind, reference);
        self.transaction_indexes.insert(receipt.id.to_owned(), self.transactions.len());
        self.last_minute = receipt.minute;
        self.transactions.push(PostedReceipt::new(&receipt, kind, reference));
    }

    pub fn transfer(
        &mut self, id: &str, from: &str, to: &str, amount: i64, minute: i64, kind: &str, reference: &str,
    ) -> io::Result<()> {
        let currency = self.accounts.get(from).ok_or_else(|| invalid("missing source account"))?.denomination.clone();
        if protected_payment(id) { return Err(invalid("protected payment requires voucher")); }
        self.post(Receipt { id, from, to, amount, minute, currency: &currency }, kind, reference)
    }

    /// A bank can only refresh a reserve if it owns the entire old hold.
    /// Check before a principal/interest batch, not after posting the cash.
    pub(crate) fn add_corridor_security(&mut self,id:&str,account:&str,amount:i64)->io::Result<()> {
        let current=self.regional.as_ref().and_then(|r|r.reservations.get(id));
        if current.is_none(){return self.reserve(id,account,amount)}
        let old=current.unwrap();
        let row=self.accounts.get(account).ok_or_else(||invalid("线路抵押收款账户缺失。"))?;
        if old.account_id!=account || amount<=0 || amount>row.balance-row.reserved {return Err(invalid("线路抵押收款不足。"));}
        self.regional.as_mut().unwrap().reservations.get_mut(id).unwrap().amount+=amount;
        self.accounts.get_mut(account).unwrap().reserved+=amount;
        Ok(())
    }
    pub(crate) fn corridor_payroll_reserved(&self, id:&str, account:&str, amount:i64)->bool {
        self.regional.as_ref().and_then(|r|r.reservations.get(id)).map_or(amount==0,|h|h.account_id==account && h.amount==amount)
    }

    pub(crate) fn corridor_shift_ids(&self, serial:u64) -> impl Iterator<Item=&str> {
        let prefix = format!("corridor-shift:{serial}:");
        self.transaction_indexes.range(prefix.clone()..)
            .take_while(move |(id,_)| id.starts_with(&prefix)).map(|(id,_)| id.as_str())
    }

    pub(crate) fn public_transport_operating_cash(&self, hold: &str) -> i64 {
        self.regional.as_ref().and_then(|r| r.reservations.get(hold))
            .filter(|h| h.account_id == TRANSPORT_ACCOUNT).map_or(0, |h| h.amount)
    }

    /// Collect proven operating income into the existing transport account,
    /// then earmark just that posting. Freight refunds cannot draw this hold.
    pub(crate) fn collect_transport_operating_cash(&mut self, receipt: &str, payer: &str,
        hold: &str, amount: i64, minute: i64, reference: &str,
    ) -> io::Result<()> {
        if protected_payment(hold) || hold.is_empty() || payer == TRANSPORT_ACCOUNT
            || self.regional.as_ref().is_none_or(|r|
                r.reservations.get(hold).is_some_and(|h| h.account_id != TRANSPORT_ACCOUNT))
            || self.transaction_indexes.contains_key(receipt)
        {
            return Err(invalid("invalid or repeated transport operating receipt"));
        }
        self.transfer(receipt, payer, TRANSPORT_ACCOUNT, amount, minute, "service_fee", reference)?;
        // The new cash has already passed the receipt-cap, account and
        // currency validations. Booking this exact credit cannot consume
        // a pre-existing free centime or touch a different hold.
        self.add_corridor_security(hold, TRANSPORT_ACCOUNT, amount)
            .expect("new transport operating proceeds fund the new hold");
        Ok(())
    }

    pub(crate) fn can_refresh_reserve(&self, id: &str, account: &str) -> bool {
        let (Some(regional), Some(row)) = (&self.regional, self.accounts.get(account)) else { return false };
        match regional.reservations.get(id) {
            Some(hold) => hold.account_id == account && hold.amount == row.reserved,
            None => row.reserved == 0,
        }
    }

    pub fn reserve(&mut self, id: &str, account_id: &str, amount: i64) -> io::Result<()> {
        if protected_payment(id) { return Err(invalid("protected budget hold")); }
        self.reserve_checked(id, account_id, amount)
    }

    fn reserve_checked(&mut self, id: &str, account_id: &str, amount: i64) -> io::Result<()> {
        let regional = self.regional.as_mut().ok_or_else(|| invalid("regional ledger support is unavailable"))?;
        if id.is_empty() || !(1..=MAX_AMOUNT).contains(&amount) {
            return Err(invalid("invalid reservation"));
        }
        if let Some(existing) = regional.reservations.get(id) {
            return if existing.account_id == account_id && existing.amount == amount {
                Ok(())
            } else {
                Err(invalid("reservation ID conflicts with an existing hold"))
            };
        }
        let account = self.accounts.get_mut(account_id).ok_or_else(|| invalid("unknown reserved account"))?;
        if amount > account.balance - account.reserved {
            return Err(invalid("reservation exceeds available funds"));
        }
        account.reserved += amount;
        regional.reservations.insert(id.to_owned(), Reservation { account_id: account_id.to_owned(), amount });
        Ok(())
    }

    pub fn release(&mut self, id: &str, amount: i64) -> io::Result<()> {
        if protected_payment(id) { return Err(invalid("protected budget hold")); }
        self.release_checked(id, amount)
    }

    fn release_checked(&mut self, id: &str, amount: i64) -> io::Result<()> {
        let regional = self.regional.as_mut().ok_or_else(|| invalid("regional ledger support is unavailable"))?;
        let reservation = regional.reservations.get_mut(id).ok_or_else(|| invalid("unknown reservation"))?;
        if !(1..=reservation.amount).contains(&amount) {
            return Err(invalid("invalid reservation release"));
        }
        self.accounts.get_mut(&reservation.account_id).unwrap().reserved -= amount;
        reservation.amount -= amount;
        if reservation.amount == 0 {
            regional.reservations.remove(id);
        }
        Ok(())
    }

    /// Commit all debits, credits and releases together. Incoming funds cannot
    /// cover a debit in the same settlement.
    pub fn batch_payment(
        &mut self, id: &str, legs: &[PaymentLeg<'_>], minute: i64, releases: &BTreeMap<&str, i64>,
    ) -> io::Result<()> {
        if protected_payment(id) || legs.iter().any(|l| protected_payment(l.id)) || releases.keys().any(|key| protected_payment(key)) {
            return Err(invalid("protected budget payment"));
        }
        self.commit_batch(id, legs, minute, releases)
    }

    fn commit_batch(
        &mut self, id: &str, legs: &[PaymentLeg<'_>], minute: i64, releases: &BTreeMap<&str, i64>,
    ) -> io::Result<()> {
        let regional = self.regional.as_ref().ok_or_else(|| invalid("regional ledger support is unavailable"))?;
        if id.is_empty() || self.carry.as_ref().is_some_and(|c| minute < c.cutoff)
            || self.retired_order(id) || regional.payment_batches.contains_key(id) || legs.len() > payment_batch_limit(id, self.accounts.len())
            || legs.iter().any(|leg| !valid_batch_kind(id, leg.kind))
            || (legs.is_empty() && !releases.is_empty()) || !(self.last_minute..=MAX_AMOUNT).contains(&minute)
        {
            return Err(invalid("invalid or repeated regional payment batch"));
        }
        let mut released_by_account = BTreeMap::new();
        for (&key, &amount) in releases {
            let reservation = regional.reservations.get(key).ok_or_else(|| invalid("unknown reservation"))?;
            if !(1..=reservation.amount).contains(&amount) {
                return Err(invalid("invalid payment reservation release"));
            }
            let total = released_by_account.entry(reservation.account_id.clone()).or_insert(0_i64);
            *total = total.checked_add(amount).filter(|&n| n <= MAX_AMOUNT)
                .ok_or_else(|| invalid("payment reservation release exceeds amount limit"))?;
        }
        let mut ids = BTreeSet::new();
        let receipts = legs.iter().map(|leg| {
            if leg.id.is_empty() || !ids.insert(leg.id) || self.transaction_indexes.contains_key(leg.id)
                || self.money.ids.contains(leg.id)
                || leg.reference.is_empty() || !valid_kind(leg.kind, true) || !(1..=MAX_AMOUNT).contains(&leg.amount)
            {
                return Err(invalid("invalid or repeated regional payment leg"));
            }
            let source = self.accounts.get(leg.from).ok_or_else(|| invalid("missing source account"))?;
            Ok((leg, source.denomination.clone()))
        }).collect::<io::Result<Vec<_>>>()?;
        let receipts = receipts.iter().map(|(leg, currency)| Receipt {
            id: leg.id, from: leg.from, to: leg.to, amount: leg.amount, minute, currency,
        }).collect::<Vec<_>>();
        // A cash batch posts atomically, but its attributed outflows must
        // see only the debits already visited. The all-batch ending balance
        // would pre-charge sibling income, while incoming legs would hide
        // money already spent. Neither is an eligible source for a debit.
        let mut factory_cash = BTreeMap::new();
        if !firm_budget::restricted(id) {
            for receipt in &receipts {
                if self.factory.tracks(receipt.from) {
                    factory_cash.entry(receipt.from).or_insert(self.accounts[receipt.from].balance);
                }
            }
        }
        self.apply_receipts(&receipts, &released_by_account)?;
        for (&key, &amount) in releases {
            self.release_checked(key, amount).expect("payment preparation checked all releases");
        }
        let regional = self.regional.as_mut().unwrap();
        regional.payment_batches.insert(id.to_owned(), typed_map([
            ("transactions", json!(["array", legs.iter().map(|leg| leg.id).collect::<Vec<_>>()])),
            ("releases", typed_map(releases.iter().map(|(id, amount)| (id, typed_int(*amount))))),
            ("minute", typed_int(minute)),
        ]));
        for (receipt, leg) in receipts.into_iter().zip(legs) {
            let closing = factory_cash.get_mut(receipt.from).map(|cash| {
                *cash -= receipt.amount;
                *cash
            });
            self.append_receipt(receipt, leg.kind, leg.reference, closing);
        }
        Ok(())
    }

    pub fn snapshot(&self) -> Value {
        let accounts = self.accounts.iter().map(|(id, account)| typed_map([
            ("account_id", json!(id)),
            ("owner_id", json!(account.owner)),
            ("denomination", json!(account.denomination)),
            ("role", json!(account.role)),
            ("balance", typed_int(account.balance)),
        ])).collect::<Vec<_>>();
        let mut fields = vec![
            ("schema_id", json!("formal_ledger_state_v1")),
            ("denomination", json!(CURRENCY)),
            ("scenario_budget", typed_int(self.budget)),
            ("accounts", json!(["array", accounts])),
            ("transactions", Value::Array(vec![json!("array"),
                Value::Array(self.transactions.iter().map(PostedReceipt::snapshot).collect())])),
        ];
        if !self.factory.is_empty() { fields.push(("factory_budgets", json!(self.factory))); }
        if let Some(carry) = &self.carry {
            fields.push(("carried_forward", json!(carry)));
        }
        if !self.exceptions.is_empty() {
            fields.push(("exceptions", json!(self.exceptions)));
        }
        if let Some((opening, rows)) = self.money.snapshot() {
            fields.push(("opening_base", opening));
            fields.push(("monetary_vouchers", rows));
        }
        if let Some(regional) = &self.regional {
            let reservations = regional.reservations.iter().map(|(id, reservation)| {
                (id, typed_map([
                    ("account_id", json!(reservation.account_id)),
                    ("amount", typed_int(reservation.amount)),
                ]))
            });
            fields.push(("r1_reservations", typed_map(reservations)));
            if let Some(budgets) = &regional.currency_budgets {
                fields.push(("currency_budgets", budgets.clone()));
            }
            if !regional.payment_batches.is_empty() {
                fields.push(("payment_batches", typed_map(regional.payment_batches.iter()
                    .map(|(id, row)| (id, row.clone())))));
            }
        }
        typed_map(fields)
    }

    pub(crate) fn restore(value: &Value, native: bool) -> io::Result<Self> {
        let header = map(value)?;
        let carry = lookup(header, "carried_forward");
        let exceptions = lookup(header, "exceptions");
        let reservations = lookup(header, "r1_reservations");
        let factory = lookup(header, "factory_budgets");
        let budgets = lookup(header, "currency_budgets");
        let batches = lookup(header, "payment_batches");
        let vouchers = lookup(header, "monetary_vouchers");
        let opening = lookup(header, "opening_base");
        if string(header, "schema_id")? != "formal_ledger_state_v1" || string(header, "denomination")? != CURRENCY
            || factory.is_some() && !native || reservations.is_some() != native || (!native && (budgets.is_some() || batches.is_some()))
            || header.len() != 5 + usize::from(factory.is_some()) + usize::from(carry.is_some()) + usize::from(exceptions.is_some()) + usize::from(native) + usize::from(budgets.is_some())
                + usize::from(batches.is_some()) + usize::from(vouchers.is_some()) + usize::from(opening.is_some())
        {
            return Err(invalid("invalid ledger snapshot header"));
        }
        let journal = MonetaryJournal::read(vouchers, opening)?;
        let closing_base = amount(field(header, "scenario_budget")?)?;
        let mut sources = BTreeMap::from([(CURRENCY, (SOURCE.to_owned(), journal.opening_base.unwrap_or(closing_base)))]);
        for pair in optional_map(budgets)? {
            let currency = pair[0].as_str().filter(|id| id.starts_with("denomination:") && id.len() > 13)
                .ok_or_else(|| invalid("invalid foreign currency ID"))?;
            if sources.insert(currency, (format!("account:scenario_currency:{currency}"), amount(&pair[1])?)).is_some() {
                return Err(invalid("duplicate currency in ledger"));
            }
        }
        let mut accounts = BTreeMap::new();
        let mut saved_balances = BTreeMap::new();
        let mut owners = BTreeSet::new();
        for row in tagged(field(header, "accounts")?, "array")? {
            let row = map(row)?;
            let id = string(row, "account_id")?;
            let owner = string(row, "owner_id")?;
            let currency = string(row, "denomination")?;
            let role = string(row, "role")?;
            let saved = amount(field(row, "balance")?)?;
            let (source, budget) = sources.get(currency).ok_or_else(|| invalid("unknown ledger denomination"))?;
            if row.len() != 5 || !id.starts_with("account:") || id.len() <= 8
                || !owners.insert((owner, currency, role == CIVIC_FUND_ROLE)) || saved_balances.insert(id, saved).is_some()
            {
                return Err(invalid("invalid or duplicate account"));
            }
            let balance = if id == source {
                if owner != SOURCE_OWNER || role != "opening_source" { return Err(invalid("invalid scenario source account")); }
                *budget
            } else {
                if !(matches!(role, "personal_cash" | "background_payer" | "market_receipts")
                    || role == TRANSPORT_ROLE && id == TRANSPORT_ACCOUNT && owner == TRANSPORT_OWNER && currency == CURRENCY
                    || native && role == MUTUAL_ROLE && id == MARINE_MUTUAL && owner == MUTUAL_OWNER && currency == CURRENCY
                    || native && role == "public_treasury" && currency == CURRENCY && id == format!("account:treasury:{owner}")
                    || native && role == "commercial_bank" && currency == CURRENCY
                        && owner.strip_prefix("organization:").is_some_and(|key| !key.is_empty())
                        && id == Self::org_account_id(&OrgId::new(owner)?, false)
                    || native && role == CIVIC_FUND_ROLE && currency == CURRENCY
                        && owner.strip_prefix("organization:").is_some_and(|key| !key.is_empty())
                        && id == Self::org_fund_account_id(&OrgId::new(owner)?)
                    || native && matches!(role, "r1_firm" | "r1_cohort" | "r1_carrier"))
                {
                    return Err(invalid("unknown ledger account role"));
                }
                0
            };
            accounts.insert(id.to_owned(), Account {
                owner: owner.to_owned(), denomination: currency.to_owned(), role: role.to_owned(), balance, reserved: 0, receipts: Vec::new(), summary: FirmSummary::default(),
            });
        }
        if accounts.values().any(|a| a.role == CIVIC_FUND_ROLE
            && owners.contains(&(a.owner.as_str(), CURRENCY, false))
            && !accounts.get(&Self::org_account_id(&OrgId::new(a.owner.as_str()).expect("validated civic ID"), false))
                .is_some_and(|bank| bank.role == "commercial_bank" && bank.owner == a.owner)) {
            return Err(invalid("invalid civic and commercial account pairing"));
        }
        if sources.values().any(|(id, _)| !accounts.contains_key(id)) { return Err(invalid("missing scenario source account")); }

        let mut owner_accounts = OwnerAccounts::new();
        for (id, account) in &accounts {
            Self::index_account(&mut owner_accounts, id, account);
        }
        let mut ledger = Self {
            accounts,
            carry: None,
            exceptions: Default::default(),
            producer_clearing: Default::default(),
            factory: Default::default(),
            owner_accounts,
            transaction_indexes: BTreeMap::new(),
            last_minute: 0,
            budget: sources[CURRENCY].1,
            money: MonetaryJournal::default(),
            transactions: Vec::new(),
            regional: native.then(|| RegionalLedger {
                reservations: BTreeMap::new(),
                currency_budgets: budgets.cloned(),
                payment_batches: BTreeMap::new(),
            }),
        };
        if let Some(saved) = carry {
            ledger.restore_carry(serde_json::from_value(saved.clone())?)?;
        }
        let cutoff = ledger.carry.as_ref().map_or(0, |c| c.cutoff);
        let mut batch_by_receipt = BTreeMap::new();
        let mut remaining_batches = BTreeMap::new();
        for pair in optional_map(batches)? {
            let id = pair[0].as_str().filter(|s| !s.is_empty()).ok_or_else(|| invalid("invalid ledger batch ID"))?;
            let row = map(&pair[1])?;
            let ids = tagged(field(row, "transactions")?, "array")?.iter().map(|value| {
                let tx = value.as_str().ok_or_else(|| invalid("invalid batch receipt ID"))?;
                if batch_by_receipt.insert(tx, id).is_some() { return Err(invalid("duplicate batch receipt ID")); }
                Ok(tx)
            }).collect::<io::Result<Vec<_>>>()?;
            let releases = map(field(row, "releases")?)?;
            let minute = amount(field(row, "minute")?)?;
            if row.len() != 3 || ids.len() > payment_batch_limit(id, ledger.accounts.len()) || ids.is_empty() && !releases.is_empty() {
                return Err(invalid("invalid ledger batch fields"));
            }
            for release in releases {
                if !release[0].is_string() || amount(&release[1])? == 0 {
                    return Err(invalid("invalid batch reservation release"));
                }
            }
            if !ids.is_empty() { remaining_batches.insert(id, Batch { ids, minute }); }
            if ledger.regional.as_mut().unwrap().payment_batches.insert(id.to_owned(), pair[1].clone()).is_some() {
                return Err(invalid("duplicate ledger batch ID"));
            }
        }
        let mut previous_minute = 0;
        let transactions = tagged(field(header, "transactions")?, "array")?;
        let receipts = transactions.iter().enumerate().map(|(index, row)| {
            let receipt = Receipt::read(row, native)?;
            if let Some(id) = batch_by_receipt.get(receipt.id) {
                if !valid_batch_kind(id, string(map(row)?, "kind")?) {
                    return Err(invalid("restricted payment batch contains a different payment kind"));
                }
            }
            if ledger.transaction_indexes.insert(receipt.id.to_owned(), index).is_some() || previous_minute > receipt.minute {
                return Err(invalid("duplicate or out-of-order ledger receipt"));
            }
            previous_minute = receipt.minute;
            Ok(receipt)
        }).collect::<io::Result<Vec<_>>>()?;
        if let Some(saved) = exceptions {
            ledger.exceptions = serde_json::from_value(saved.clone())?;
            if ledger.exceptions.iter().any(|(id, set)| set.is_empty() || !ledger.transaction_indexes.contains_key(id)) {
                return Err(invalid("orphaned payment exception"));
            }
        }
        let mut index = 0;
        let no_releases = BTreeMap::new();
        if journal.monetary_vouchers.iter().any(|v| v.minute < cutoff) {
            return Err(invalid("voucher predates carried balance"));
        }
        let mut pending = journal.monetary_vouchers.into_iter().peekable();
        let mut opening_checked = cutoff == 0;
        loop {
            if !opening_checked && receipts.get(index).is_none_or(|r| r.minute >= cutoff) {
                if ledger.accounts.values().any(|a| !(0..=MAX_AMOUNT).contains(&a.balance)) {
                    return Err(invalid("invalid account balance at the posting horizon"));
                }
                opening_checked = true;
            }
            while pending.peek().is_some_and(|v| v.after_payments == index) {
                ledger.apply_voucher(pending.next().unwrap())?;
            }
            let Some(receipt) = receipts.get(index) else { break };
            if receipt.minute < ledger.last_minute { return Err(invalid("payment precedes monetary voucher")); }
            let count = if let Some(id) = batch_by_receipt.get(receipt.id) {
                let batch = remaining_batches.remove(id).ok_or_else(|| invalid("repeated payment batch"))?;
                let same = receipts.get(index..index + batch.ids.len()).is_some_and(|rows| {
                    rows.iter().zip(&batch.ids).all(|(row, id)| row.id == *id && row.minute == batch.minute)
                });
                if !same { return Err(invalid("noncontiguous or missing atomic payment legs")); }
                batch.ids.len()
            } else { 1 };
            if receipt.minute < cutoff {
                ledger.replay_exception(&receipts[index..index + count])?;
            } else {
                ledger.apply_receipts(&receipts[index..index + count], &no_releases)?;
            }
            ledger.last_minute = receipt.minute;
            index += count;
        }
        if let Some(c) = &ledger.carry {
            ledger.last_minute = ledger.last_minute.max(c.last_minute);
        }
        if pending.next().is_some() { return Err(invalid("misplaced monetary voucher")); }
        if !remaining_batches.is_empty() { return Err(invalid("missing atomic payment")); }
        for pair in optional_map(reservations)? {
            let key = pair[0].as_str().filter(|key| !key.is_empty()).ok_or_else(|| invalid("invalid reservation ID"))?;
            let row = map(&pair[1])?;
            if row.len() != 2 { return Err(invalid("invalid reservation")); }
            let id = string(row, "account_id")?;
            let reserved = amount(field(row, "amount")?)?;
            if market_budget::restricted(key) { return Err(invalid("unfinished market checkout")); }
            ledger.reserve_checked(key, id, reserved)?;
        }
        if saved_balances.into_iter().any(|(id, saved)| ledger.accounts[id].balance != saved) {
            return Err(invalid("balances do not match recorded transactions"));
        }
        let (cash, base) = ledger.cash_conservation();
        if cash != base || base != i128::from(closing_base) {
            return Err(invalid("monetary vouchers do not reconcile"));
        }
        for (i, (row, receipt)) in transactions.iter().zip(&receipts).enumerate() {
            let fields = map(row)?;
            let kind = string(fields, "kind")?;
            let reference = string(fields, "reference_id")?;
            if receipt.minute < cutoff {
                for id in [receipt.from, receipt.to] {
                    ledger.accounts.get_mut(id).unwrap().receipts.push(i);
                }
            } else {
                ledger.index_receipt(receipt, i, kind, reference);
            }
            let mut posted = PostedReceipt::new(receipt, kind, reference);
            if posted.snapshot() != *row { posted.original = Some(Box::new(row.clone())); }
            ledger.transactions.push(posted);
        }
        // The journal has already been replayed. Never infer per-site
        // ownership from aggregate closing cash in a pre-budget save.
        ledger.restore_factory_book(factory)?;
        Ok(ledger)
    }

    /// An investor association and its licensed bank can coexist. Equity
    /// belongs to the funded association, never to depositors of its bank.
    pub(crate) fn equity_account(&self, owner: &str) -> Option<Balance<'_>> {
        if owner.starts_with("organization:") {
            if let Ok(org) = OrgId::new(owner) {
                if let Some(fund) = self.org_fund(&org) { return Some(fund); }
            }
        }
        self.default_account(owner)
    }

    pub fn default_account(&self, owner: &str) -> Option<Balance<'_>> {
        self.account_for(owner, CURRENCY)
    }

    pub fn account_for(&self, owner: &str, denomination: &str) -> Option<Balance<'_>> {
        // Match the first ID from the original ordered account scan.
        let id = self.owner_accounts.get(owner)?.get(denomination)?.first()?;
        let account = &self.accounts[id];
        Some(Balance { account_id: id, denomination: &account.denomination, cash: account.balance,
            reserved: account.reserved, available: account.balance - account.reserved })
    }

    pub fn org_account_id(org_id: &crate::formal_bootstrap::market_party::OrgId, is_government: bool) -> String {
        if is_government {
            format!("account:treasury:{}", org_id.as_str())
        } else {
            format!("account:org:{}", org_id.as_str())
        }
    }

    pub fn org_account(&self, org_id: &crate::formal_bootstrap::market_party::OrgId) -> Option<Balance<'_>> {
        for is_government in [false, true] {
            let candidate = Self::org_account_id(org_id, is_government);
            if let Some((key, account)) = self.accounts.get_key_value(&candidate) {
                if account.owner == org_id.as_str() && account.denomination == CURRENCY {
                    return Some(Balance {
                        account_id: key.as_str(),
                        denomination: &account.denomination,
                        cash: account.balance,
                        reserved: account.reserved,
                        available: account.balance - account.reserved,
                    });
                }
            }
        }
        self.org_fund(org_id)
    }

    pub fn open_org_account(
        &mut self,
        org_id: &crate::formal_bootstrap::market_party::OrgId,
        is_government: bool,
    ) -> io::Result<String> {
        let owner = org_id.as_str();
        if owner.trim().is_empty() || owner.starts_with("person:") {
            return Err(invalid("invalid organization ID"));
        }
        let account_id = Self::org_account_id(org_id, is_government);
        let role = if is_government { "public_treasury" } else { "r1_firm" };
        if let Some(existing) = self.accounts.get(&account_id) {
            if existing.owner != owner || existing.role != role || existing.denomination != CURRENCY {
                return Err(invalid("organization account mismatch"));
            }
            return Ok(account_id);
        }
        if self.default_account(owner).is_some() {
            return Err(invalid("organization already owns another default account"));
        }
        if !is_government {
            self.regional.get_or_insert_with(|| RegionalLedger {
                reservations: BTreeMap::new(),
                currency_budgets: None,
                payment_batches: BTreeMap::new(),
            });
        }
        self.insert_account(account_id.clone(), Account::new(owner, role, 0));
        Ok(account_id)
    }

    pub(crate) fn validate_wage_history<'a>(
        &self, claims: impl Iterator<Item = (&'a str, &'a str, &'a str, i64, i64)>, through: i64,
    ) -> io::Result<()> {
        let mut claims: BTreeMap<_, _> = claims.map(|(id, from, to, maturity, paid)| {
            (id, (from, to, maturity, paid))
        }).collect();
        for row in &self.transactions {
            let id = &*row.reference;
            if &*row.kind != "wage" || !id.starts_with("work:") { continue; }
            let (from, to, maturity, unpaid) = claims.get_mut(id)
                .ok_or_else(|| invalid("wage payment has no completed work"))?;
            let receipt = row.receipt();
            if receipt.from != *from || receipt.to != *to || receipt.minute < *maturity
                || receipt.minute > through || receipt.amount > *unpaid
            {
                return Err(invalid("wage payment differs from its claim"));
            }
            *unpaid -= receipt.amount;
        }
        if claims.values().any(|(_, _, _, remaining)| *remaining != 0) {
            return Err(invalid("recorded wage payment is absent from the ledger"));
        }
        Ok(())
    }

    fn apply_receipts(&mut self, rows: &[Receipt<'_>], releases: &BTreeMap<String, i64>) -> io::Result<()> {
        let mut totals = BTreeMap::<&str, (i64, i64)>::new();
        // Bound gross debits and credits independently before posting any leg.
        let add = |sum: &mut i64, amount: i64| -> io::Result<()> {
            *sum = sum.checked_add(amount).filter(|&n| n <= MAX_AMOUNT)
                .ok_or_else(|| invalid("payment batch total exceeds amount limit"))?;
            Ok(())
        };
        for row in rows {
            let source = self.accounts.get(row.from).ok_or_else(|| invalid("missing source account"))?;
            let target = self.accounts.get(row.to).ok_or_else(|| invalid("missing destination account"))?;
            if row.from == row.to || source.denomination != row.currency || target.denomination != row.currency {
                return Err(invalid("incompatible payment accounts"));
            }
            add(&mut totals.entry(row.from).or_default().0, row.amount)?;
            add(&mut totals.entry(row.to).or_default().1, row.amount)?;
        }
        for (&id, &(debit, credit)) in &totals {
            let account = &self.accounts[id];
            let freed = releases.get(id).copied().unwrap_or(0);
            if debit > account.balance - account.reserved + freed || credit > MAX_AMOUNT
                || account.balance - debit > MAX_AMOUNT - credit
            {
                return Err(invalid("insufficient funds or payment bounds exceeded"));
            }
        }
        for (id, (debit, credit)) in totals {
            self.accounts.get_mut(id).unwrap().balance += credit - debit;
        }
        Ok(())
    }
}

impl Account {
    fn firm_role(&self) -> bool { matches!(self.role.as_str(), "r1_firm" | CIVIC_FUND_ROLE) }

    fn new(owner: &str, role: &str, balance: i64) -> Self {
        Self { owner: owner.to_owned(), denomination: CURRENCY.to_owned(), role: role.to_owned(), balance, reserved: 0, receipts: Vec::new(), summary: FirmSummary::default() }
    }
}

impl<'a> Receipt<'a> {
    fn snapshot(&self, kind: &str, reference: &str) -> Value {
        typed_map([
            ("transaction_id", json!(self.id)),
            ("from_account_id", json!(self.from)),
            ("to_account_id", json!(self.to)),
            ("denomination", json!(self.currency)),
            ("amount", typed_int(self.amount)),
            ("effective_minute", typed_int(self.minute)),
            ("kind", json!(kind)),
            ("reference_id", json!(reference)),
            ("basis", json!("GENERATED_SIMULATION_ASSUMPTION")),
        ])
    }

    fn read(value: &'a Value, native: bool) -> io::Result<Self> {
        let row = map(value)?;
        let kind = string(row, "kind")?;
        let amount = amount(field(row, "amount")?)?;
        let minute = integer(field(row, "effective_minute")?)?;
        if row.len() != 9 || string(row, "basis")? != "GENERATED_SIMULATION_ASSUMPTION" || !valid_kind(kind, native) || amount == 0 || minute < 0 {
            return Err(invalid("invalid ledger receipt"));
        }
        let id = string(row, "transaction_id")?;
        if id.is_empty() || string(row, "reference_id")?.is_empty() {
            return Err(invalid("missing ledger receipt identity"));
        }
        Ok(Self { id, from: string(row, "from_account_id")?,
            to: string(row, "to_account_id")?, currency: string(row, "denomination")?, amount, minute })
    }
}

fn valid_kind(kind: &str, regional: bool) -> bool {
    matches!(kind, "inheritance" | "reserve_conversion" | "opening_cash" | "employer_reserve" | "wage" | "purchase" | "transport_fare" | "transport_refund" | "freight_sale")
        || regional && matches!(kind, "marine_premium" | "marine_claim" | "insurance_contribution" | "social_benefit" | "producer_receipts" | "cohort_migration" | "goods" | "freight" | "cargo_refund" | "cargo_damages" | "cargo_extra_freight"
            | "loan_issue" | "loan_repayment" | "fx_principal" | "fx_target" | "fx_fee" | "asset_trade"
            | "dividend" | "equity_issue" | "person_travel" | "service_fee" | "lease_rent" | "capital_equipment" | "market_levy" | "imperial_remittance" | "import_duty" | "bond_issue" | "bond_interest" | "bond_principal" | "war_reparations" | "research" | "public_construction"
            | "crisis_relief" | "crisis_enforcement" | "crisis_charter" | "production_subsidy"
            | "bank_capital" | "bank_deposit" | "bank_withdrawal" | "private_loan_interest" | "bill_discount_interest" | "bank_rescue" | "bank_liquidation" | "bank_equity_return" | "estate_equity_return")
}

fn amount(value: &Value) -> io::Result<i64> {
    let value = integer(value)?;
    if (0..=MAX_AMOUNT).contains(&value) { Ok(value) } else { Err(invalid("ledger amount outside bounds")) }
}

fn string<'a>(row: &'a [Value], name: &str) -> io::Result<&'a str> {
    field(row, name)?.as_str().filter(|value| !value.is_empty()).ok_or_else(|| invalid(format!("invalid ledger {name}")))
}

fn optional_map(value: Option<&Value>) -> io::Result<&[Value]> {
    value.map_or(Ok(&[]), map)
}

#[cfg(test)]
mod batch_limits;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_credit_batch_checks_gross_totals_before_posting() {
        const A: &str = "account:personal:a";
        const B: &str = "account:personal:b";
        const C: &str = "account:personal:c";
        const BATCH: &str = "private_credit:service:limits";
        let mut ledger = Ledger::initialize_people([("person:a", MAX_AMOUNT), ("person:b", 0), ("person:c", 0)]).unwrap();
        ledger.open_firm("firm:test", "account:test", 0).unwrap();
        ledger.reserve("hold", A, 1).unwrap();
        let releases = BTreeMap::from([("hold", 1)]);
        let before = ledger.snapshot();
        let ids: Vec<_> = (0..2049).map(|n| format!("loan:{n}")).collect();
        let mut legs: Vec<_> = ids.iter().map(|id| PaymentLeg {
            id, from: A, to: C, amount: MAX_AMOUNT, kind: "loan_repayment", reference: "schedule",
        }).collect();

        // First exercise a single payer, then split the debits so the
        // destination's gross sum exceeds i64 first. Neither attempt consumes the hold or IDs.
        for split in [false, true] {
            for (i, leg) in legs.iter_mut().enumerate() {
                leg.from = if split && i % 2 == 1 { B } else { A };
            }
            assert_eq!(ledger.batch_payment(BATCH, &legs, 1, &releases).unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert_eq!(ledger.snapshot(), before);
        }
        // Same batch and receipt IDs: exactly MAX_AMOUNT remains a valid total,
        // including when spread over more than 1,024 small payments.
        for leg in &mut legs {
            leg.from = A;
            leg.amount = 1;
        }
        legs[0].amount = MAX_AMOUNT - (legs.len() as i64 - 1);
        ledger.batch_payment(BATCH, &legs, 1, &releases).unwrap();
        let payer = ledger.default_account("person:a").unwrap();
        assert_eq!((payer.cash, payer.reserved), (0, 0));
        assert_eq!(ledger.default_account("person:c").unwrap().cash, MAX_AMOUNT);
    }


    const HOLDER: &str = "account:personal:holder";
    const BANK: &str = "account:org:organization:test";

    fn saved_field<'a>(value: &'a mut Value, key: &str) -> &'a mut Value {
        &mut value[1].as_array_mut().unwrap().iter_mut().find(|pair| pair[0] == key).unwrap()[1]
    }

    #[test]
    fn finality_window_and_multiple_exceptions_survive_native_replay() -> io::Result<()> {
        use crate::formal_clock::MINUTES_PER_DAY as D;
        let mut ledger = Ledger::initialize_people([("person:holder", 100)])?;
        ledger.open_firm("firm:test", "account:test", 0)?;
        let firm = "account:test";
        ledger.transfer("old", HOLDER, firm, 20, D - 1, "purchase", "sale")?;
        ledger.transfer("case", HOLDER, firm, 5, D - 1, "purchase", "case")?;
        for reason in [Exception::Dispute, Exception::Freeze, Exception::Arbitration,
            Exception::Default, Exception::RefundPending, Exception::Detention] {
            ledger.mark_exception("case", reason)?;
        }
        ledger.transfer("edge", HOLDER, firm, 6, D, "purchase", "edge")?;
        ledger.transfer("recent", firm, HOLDER, 3, 8*D, "dividend", "test")?;
        ledger.close_history(8*D, Retention::default())?;
        assert_eq!(ledger.cash_conservation(), (100,100));
        assert_eq!(ledger.carried_forward(firm), Some(20));
        assert_eq!(ledger.carried_forward(HOLDER), Some(80));
        assert!(ledger.payment("old").is_none());
        for id in ["case","recent","edge"] { assert!(ledger.payment(id).is_some()); }
        let mut saved = ledger.snapshot();
        let mut ledger = Ledger::restore(&saved,true)?;
        assert_eq!(ledger.snapshot(), saved);
        saved_field(&mut saved, "carried_forward")["balances"][firm] = json!(21);
        assert!(Ledger::restore(&saved,true).is_err());
        for reason in [Exception::Freeze, Exception::Arbitration, Exception::Default, Exception::RefundPending, Exception::Detention] {
            ledger.resolve_exception("case", reason)?;
        }
        ledger.close_history(9*D, Retention::default())?;
        assert!(ledger.payment("case").is_some());
        assert_eq!(ledger.carried_forward(firm), Some(26));
        ledger.resolve_exception("case", Exception::Dispute)?;
        ledger.close_history(16*D, Retention::default())?;
        assert_eq!(ledger.posting_count(), 0);
        let ledger = Ledger::restore(&ledger.snapshot(),true)?;
        assert_eq!(ledger.cash_conservation(), (100,100));
        assert_eq!(ledger.carried_forward(firm), Some(28));
        assert_eq!(ledger.retained_for_dividend(firm, 8*D), 0);
        assert_eq!(ledger.retained_for_dividend(firm, 16*D), 28);
        assert_eq!(ledger.operating_result(firm,0),31);
        assert_eq!(ledger.last_minute(),8*D);
        Ok(())
    }

    #[test]
    fn finality_keeps_atomic_claim_and_rebases_money_and_deposits() -> io::Result<()> {
        let mut ledger = Ledger::initialize_people([("person:holder", 30)])?;
        ledger.open_private_bank("organization:test")?;
        ledger.create_bank_deposit("deposit", BANK, HOLDER, 10, 2)?;
        let leg = |id| PaymentLeg { id, from: HOLDER, to: BANK, amount: 5, kind: "goods", reference: "formal_shipment:1" };
        ledger.batch_payment("pair",&[leg("first"),leg("second")],3,&BTreeMap::new())?;
        ledger.mark_exception("second",Exception::Detention)?;
        ledger.issue_currency("late", HOLDER, 7, WINDOW)?;
        ledger.reserve("hold", HOLDER, 4)?;
        ledger.close_history(WINDOW+5, Retention::default())?;
        let mut ledger = Ledger::restore(&ledger.snapshot(),true)?;
        assert!(ledger.has_payment_batch("pair") && ledger.payment("first").is_some());
        assert_eq!(ledger.derived_deposits(BANK),10);
        assert_eq!(ledger.cash_conservation(),(37,37));
        ledger.resolve_exception("second",Exception::Detention)?;
        ledger.close_history(WINDOW+6, Retention::default())?;
        let ledger = Ledger::restore(&ledger.snapshot(),true)?;
        assert_eq!(ledger.cash_conservation(),(37,37));
        assert!(!ledger.has_payment_batch("pair"));
        assert_eq!(ledger.posting_count(),0);
        assert_eq!(ledger.default_account("person:holder").unwrap().available,33);
        Ok(())
    }

    #[test]
    fn issuance_and_retirement_reconcile_in_payment_order_and_respect_holds() {
        let mut book = Ledger::initialize_people([("person:holder", 0)]).unwrap();
        book.open_firm("firm:payer", "account:payer", 0).unwrap();
        book.issue_currency("issue", "account:payer", 100, 5).unwrap();
        assert_eq!(book.cash_conservation(), (100, 100));
        book.transfer("pay", "account:payer", HOLDER, 80, 5, "wage", "shift").unwrap();
        book.reserve("hold", HOLDER, 50).unwrap();
        assert!(book.retire_currency("burn", HOLDER, 31, 6).is_err());
        book.retire_currency("burn", HOLDER, 30, 6).unwrap();
        assert_eq!(book.cash_conservation(), (70, 70));
        assert!(book.issue_currency("pay", HOLDER, 1, 7).is_err());
        assert!(book.issue_currency("issue", HOLDER, 100, 7).is_err());
        assert!(book.transfer("burn", "account:payer", HOLDER, 1, 7, "wage", "shift").is_err());
        let mut saved = book.snapshot();
        let restored = Ledger::restore(&saved, true).unwrap();
        assert_eq!(restored.snapshot(), saved);
        assert_eq!(restored.last_minute(), 6);
        assert_eq!(restored.cash_conservation(), (70, 70));
        assert_eq!(restored.default_account("person:holder").unwrap().available, 0);
        // An issue after the wage must not retroactively cover it, even in the same minute.
        let first = &mut saved_field(&mut saved, "monetary_vouchers")[1][0];
        *saved_field(first, "after_payments") = typed_int(1);
        assert!(Ledger::restore(&saved, true).is_err());
    }

    #[test]
    fn derived_deposits_are_bank_liabilities_and_never_base_issuance() {
        let mut book = Ledger::initialize_people([("person:holder", 20)]).unwrap();
        book.open_private_bank("organization:test").unwrap();
        assert!(book.create_bank_deposit("credit", HOLDER, HOLDER, 80, 1).is_err());
        book.create_bank_deposit("credit", BANK, HOLDER, 80, 1).unwrap();
        assert_eq!(book.monetary_vouchers()[1].kind, MonetaryVoucherKind::BankDepositCreation);
        assert_eq!(book.default_account("person:holder").unwrap().cash, 100);
        assert_eq!(book.accounts[BANK].balance, 0);
        assert!(book.retire_currency("burn", HOLDER, 21, 2).is_err());
        book.transfer("funded", HOLDER, BANK, 10, 2, "bank_deposit", "savings").unwrap();
        let restored = Ledger::restore(&book.snapshot(), true).unwrap();
        for ledger in [&book, &restored] {
            assert_eq!(ledger.cash_conservation(), (20, 20));
            assert_eq!(ledger.derived_deposits(BANK), 80);
            assert_eq!(ledger.monetary_vouchers().len(), 2);
        }
    }

    #[test]
    fn unvouchered_assets_and_forged_issuance_are_rejected() {
        let mut book = Ledger::initialize_people([("person:holder", 20)]).unwrap();
        book.open_firm("firm:seller", "account:seller", 0).unwrap();
        assert!(book.transfer("fake", HOLDER, "account:seller", 1, 1, "currency_issuance", "fake").is_err());
        book.transfer("sale", HOLDER, "account:seller", 1, 1, "asset_trade", "sale").unwrap();
        book.accounts.get_mut(HOLDER).unwrap().balance += 1;
        assert_eq!(book.cash_conservation(), (21, 20));
        assert!(Ledger::restore(&book.snapshot(), true).is_err());
        book.accounts.get_mut(HOLDER).unwrap().balance -= 1;
        book.issue_currency("extra", HOLDER, 10, 2).unwrap();
        let mut inflated = book.snapshot();
        *saved_field(&mut inflated, "scenario_budget") = typed_int(31);
        let source = saved_field(&mut inflated, "accounts")[1].as_array_mut().unwrap().iter_mut()
            .find(|row| string(map(row).unwrap(), "account_id").unwrap() == SOURCE).unwrap();
        *saved_field(source, "balance") = typed_int(1);
        assert!(Ledger::restore(&inflated, true).is_err());
        let mut saved = book.snapshot();
        let voucher = &mut saved_field(&mut saved, "monetary_vouchers")[1][1];
        *saved_field(voucher, "id") = json!("sale");
        assert!(Ledger::restore(&saved, true).is_err());
        saved_field(&mut saved, "monetary_vouchers")[1].as_array_mut().unwrap().pop();
        assert!(Ledger::restore(&saved, true).is_err());
    }

    #[test]
    fn legacy_budget_without_vouchers_round_trips_and_accepts_new_issues() {
        let mut old = Ledger::initialize_people([("person:holder", 40)]).unwrap().snapshot();
        old[1].as_array_mut().unwrap().retain(|pair| pair[0] != "monetary_vouchers" && pair[0] != "opening_base");
        let mut ledger = Ledger::restore(&old, false).unwrap();
        assert_eq!(ledger.snapshot(), old);
        assert!(ledger.monetary_vouchers().is_empty());
        ledger.issue_currency("new", HOLDER, 8, 1).unwrap();
        let restored = Ledger::restore(&ledger.snapshot(), false).unwrap();
        assert_eq!(restored.cash_conservation(), (48, 48));
        assert_eq!(restored.monetary_vouchers().len(), 1);
    }

    #[test]
    fn historical_native_ledger_preserves_all_pre_voucher_payments() {
        let bytes = zstd::stream::decode_all(&include_bytes!("fixtures/a85d2404-day1.native.json.zst")[..]).unwrap();
        let header = bytes.iter().position(|&b| b == b'\n').unwrap();
        let world: Value = serde_json::from_slice(&bytes[header + 1..]).unwrap();
        let saved = &world["ledger"];
        let mut book = Ledger::restore(saved, true).unwrap();
        assert_eq!(book.snapshot(), *saved);
        assert!(book.monetary_vouchers().is_empty());
        let old = book.base_money();
        book.issue_currency("new", SOURCE, 1, book.last_minute()).unwrap();
        let restored = Ledger::restore(&book.snapshot(), true).unwrap();
        assert_eq!(restored.base_money(), old + 1);
        assert_eq!(restored.transactions, book.transactions);
    }

    #[test]
    fn account_index_rejects_a_second_market_account_before_reserve_conversion() {
        let mut ledger = Ledger::initialize_people([("person:buyer", 0)]).unwrap();
        let owner = "organization:index_test";
        let treasury = ledger.treasury_account(owner).unwrap();
        let market = format!("account:market_receipts:{owner}");
        assert_eq!(ledger.default_account(owner).unwrap().account_id, treasury);
        assert!(ledger.ensure_market_seller(owner).is_err());
        assert!(ledger.pay_with_market_reserve(owner, &mut crate::formal_macro::Redeemable::fixture(1), 1, "account_index", 0, |_, _| {
            panic!("ambiguous owner reached settlement")
        }).is_err());
        assert_eq!(ledger.default_account(owner).unwrap().account_id, treasury);
        assert!(!ledger.accounts.contains_key(&market));
    }

    #[test]
    fn crisis_payments_debit_real_balances_round_trip_and_reject_unknown_kinds() {
        let mut legacy = Ledger::initialize_people([("person:payer", 100), ("person:payee", 0)]).unwrap();
        let legacy_before = legacy.snapshot();
        assert!(legacy.transfer("legacy_crisis", "account:personal:payer", "account:personal:payee",
            1, 1, "crisis_relief", "dynamic_crisis:1").is_err());
        assert_eq!(legacy.snapshot(), legacy_before, "crisis kinds are restricted to regional ledgers");

        let mut ledger = Ledger::initialize_people(std::iter::empty()).unwrap();
        ledger.open_firm("firm:crisis_sponsor", "account:crisis_sponsor", 2000).unwrap();
        let treasury = ledger.treasury_account("organization:crisis_government").unwrap();
        ledger.transfer("crisis_test_budget", "account:crisis_sponsor", &treasury,
            2000, 0, "opening_cash", "organization:crisis_government").unwrap();
        ledger.ensure_market_seller("market:crisis_supplier").unwrap();
        let supplier = "account:market_receipts:market:crisis_supplier";
        ledger.transfer("dynamic_crisis:1", &treasury, supplier, 300, 1,
            "crisis_relief", "dynamic_crisis:1").unwrap();
        ledger.transfer("dynamic_crisis:2", &treasury, supplier, 500, 2,
            "crisis_enforcement", "dynamic_crisis:2").unwrap();
        ledger.transfer("dynamic_crisis:3", supplier, &treasury, 200, 3,
            "crisis_charter", "dynamic_crisis:3").unwrap();
        assert_eq!(ledger.default_account("organization:crisis_government").unwrap().cash, 1400);
        assert_eq!(ledger.accounts[supplier].balance, 600);
        assert_eq!(ledger.cash_conservation(), (2000, 2000));
        let snapshot = ledger.snapshot();
        let mut restored = Ledger::restore(&snapshot, true).unwrap();
        restored.transfer("dynamic_crisis:3", supplier, &treasury, 200, 3,
            "crisis_charter", "dynamic_crisis:3").unwrap();
        assert!(restored.transfer("unknown_crisis_kind", &treasury, supplier, 1, 4,
            "crisis_invented", "dynamic_crisis:4").is_err());
        assert_eq!(restored.snapshot(), snapshot);
        let mut fields = map(&snapshot).unwrap().to_vec();
        let receipts = fields.iter_mut().find(|entry| entry[0] == "transactions").unwrap()[1][1].as_array_mut().unwrap();
        let receipt = receipts.last_mut().unwrap()[1].as_array_mut().unwrap();
        receipt.iter_mut().find(|entry| entry[0] == "kind").unwrap()[1] = json!("crisis_invented");
        assert!(Ledger::restore(&json!(["map", fields]), true).is_err());
    }

    #[test]
    fn trailing_operating_results_keep_both_reviews_and_rebuild_on_load() {
        let mut ledger = Ledger::initialize_people([("person:worker", 0)]).unwrap();
        ledger.open_firm("firm:test", "account:test", 100).unwrap();
        let to = ledger.default_account("person:worker").unwrap().account_id.to_owned();
        for (day, amount) in [(1, 8), (28, 4), (56, 3)] {
            ledger.transfer(&format!("pay:{day}"), "account:test", &to, amount,
                day * crate::formal_clock::MINUTES_PER_DAY, "wage", "shift").unwrap();
        }
        let restored = Ledger::restore(&ledger.snapshot(), true).unwrap();
        for book in [&ledger, &restored] {
            assert_eq!(book.operating_result("account:test", 1), -15);
            assert_eq!(book.operating_result("account:test", 29), -3);
            assert_eq!(book.retained_for_dividend("account:test", 56 * crate::formal_clock::MINUTES_PER_DAY), -15);
            assert!(!book.counter_only("account:test"));
        }
    }

    #[test]
    fn failed_market_payment_releases_reserve_and_can_retry() {
        let mut ledger = Ledger::initialize_people([("person:seller", 20)]).unwrap();
        let before = ledger.snapshot();
        let market = "market:destination";
        let reference = "freight-lot:1:destination";
        let mut stock = crate::formal_macro::Redeemable::fixture(100);
        assert!(ledger.pay_with_market_reserve(market, &mut stock, 100, reference, 10, |ledger, market| {
            ledger.pay_market_bid(market, "person:unknown", reference, 100, 10)
        }).is_err());
        assert_eq!(ledger.snapshot(), before);

        assert_eq!(stock.amount(),100);
        ledger.pay_with_market_reserve(market, &mut stock, 100, reference, 10, |ledger, market| {
            ledger.pay_market_bid(market, "person:seller", reference, 100, 10)
        }).unwrap();
        assert_eq!(stock.amount(),0);
        assert!(ledger.pay_with_market_reserve(market, &mut stock, 1, "next", 11,
            |_, _| panic!("no backing")).is_err());
        assert_eq!(ledger.default_account("person:seller").unwrap().cash, 120);
        let after = ledger.snapshot();
        assert_eq!(Ledger::restore(&after, false).unwrap().cash_conservation(), (120, 120));
        assert!(ledger.pay_market_bid(market, "person:seller", reference, 100, 10).is_err());
        assert_eq!(ledger.snapshot(), after);
    }

    #[test]
    fn restored_regional_ledger_uses_existing_reservations_and_atomic_payments() {
        const PERSON: &str = "person:formal_generated_country_fra_0001";
        const BUYER: &str = "account:personal:formal_generated_country_fra_0001";
        const FARM: &str = "cohort:opening:rouen_farm";
        const CARRIER: &str = "carrier:opening_french_rail";
        const SELLER_ACCOUNT: &str = "account:cohort:opening:rouen_farm";
        const FREIGHT_ACCOUNT: &str = "account:opening_french_rail";
        const FRANC: &str = "denomination:franc_1900_centime";
        const FRANC_SOURCE: &str = "account:scenario_currency:denomination:franc_1900_centime";
        let seed = Ledger::initialize_people([(PERSON, 2500)]).unwrap().snapshot();
        let mut fields = map(&seed).unwrap().to_vec();
        fields.push(json!(["r1_reservations", typed_map([
            ("order:1", typed_map([("account_id", json!(BUYER)), ("amount", typed_int(2000))])),
        ])]));
        fields.push(json!(["currency_budgets", typed_map([(FRANC, typed_int(75))])]));
        let accounts = fields.iter_mut().find(|row| row[0] == "accounts").unwrap()[1][1].as_array_mut().unwrap();
        for (id, owner, denomination, role, balance) in [
            (SELLER_ACCOUNT, FARM, CURRENCY, "r1_cohort", 0),
            (FREIGHT_ACCOUNT, CARRIER, CURRENCY, "r1_carrier", 0),
            (FRANC_SOURCE, SOURCE_OWNER, FRANC, "opening_source", 75),
            ("account:personal:francs", PERSON, FRANC, PERSONAL_ROLE, 0),
        ] {
            accounts.push(typed_map([
                ("account_id", json!(id)),
                ("owner_id", json!(owner)),
                ("denomination", json!(denomination)),
                ("role", json!(role)),
                ("balance", typed_int(balance)),
            ]));
        }
        let mut ledger = Ledger::restore(&json!(["map", fields]), true).unwrap();
        let goods = PaymentLeg {
            id: "r1:goods:1", from: BUYER, to: SELLER_ACCOUNT, amount: 1700, kind: "goods", reference: "order:1",
        };
        let freight = PaymentLeg {
            id: "r1:freight:1", from: BUYER, to: FREIGHT_ACCOUNT, amount: 300, kind: "freight", reference: "order:1",
        };
        let unsettled = ledger.snapshot();
        let legs = [goods, freight];
        let releases = BTreeMap::from([("order:1", 2000)]);
        assert!(ledger.batch_payment("delivery:1", &legs, 60, &BTreeMap::new()).is_err());
        assert_eq!(ledger.snapshot(), unsettled);
        ledger.batch_payment("delivery:1", &legs, 60, &releases).unwrap();
        assert!(ledger.batch_payment("delivery:1", &legs, 60, &releases).is_err());
        assert_eq!(ledger.default_account(PERSON).unwrap().available, 500);
        assert_eq!(ledger.default_account(PERSON).unwrap().reserved, 0);
        assert_eq!(ledger.default_account(FARM).unwrap().cash, 1700);
        assert_eq!(ledger.default_account(CARRIER).unwrap().cash, 300);
        ledger.transfer("wage:1", SELLER_ACCOUNT, BUYER, 100, 120, "wage", "work:1").unwrap();
        ledger.transfer("r1:opening:francs", FRANC_SOURCE, "account:personal:francs", 75, 120, "opening_cash", PERSON).unwrap();
        let snapshot = ledger.snapshot();
        let mut restored = Ledger::restore(&snapshot, true).unwrap();
        restored.transfer("wage:1", SELLER_ACCOUNT, BUYER, 100, 120, "wage", "work:1").unwrap();
        assert!(restored.transfer("wage:1", SELLER_ACCOUNT, BUYER, 200, 120, "wage", "work:1").is_err());
        assert_eq!(restored.default_account(PERSON).unwrap().cash, 600);
        assert_eq!(restored.account_for(PERSON, FRANC).unwrap().cash, 75);
        assert_eq!(restored.snapshot(), snapshot);
    }
}

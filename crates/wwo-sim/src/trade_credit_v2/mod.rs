#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// The enclosing host authenticates all parties before submitting an instruction.
// Credit is a score, not a cash source. Cash values are in integer minor units.
pub const MIN_CREDIT: u16 = 60;
const VERSION: u16 = 1;

/// Commercial discount on the remaining term, on a 360-day basis, rounded down once.
pub fn discount_amount(face: u64, days: u32, annual_bp: u16) -> Result<u64, Error> {
    if face == 0 || days == 0 || annual_bp > 10_000 { return Err(Error::BadInput); }
    u64::try_from(u128::from(face) * u128::from(days) * u128::from(annual_bp) / 3_600_000)
        .map_err(|_| Error::Overflow)
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub bank: bool,
    pub credit: u16,
    pub cash: BTreeMap<String, u64>,
    pub reserve_floor: BTreeMap<String, u64>,
    pub goods: BTreeMap<String, u64>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    BadInput, BadAccount, BadDay, BadTerm, LowCredit, UnknownBill, AlreadyExists,
    Replay, BadState, NotDue, InsufficientStock, InsufficientReserves, Overflow, BadSave,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub id: String,
    pub buyer: String,
    pub acceptor: String,
    pub seller: String,
    pub currency: String,
    pub good: String,
    pub units: u64,
    pub face: u64,
    pub term_days: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Instruction {
    Issue(Issue),
    Discount { bill: String, holder: String, bank: String, annual_bp: u16 },
    Settle { bill: String },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    pub receipt: String,
    pub day: u32,
    pub instruction: Instruction,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    pub obligor: String,
    pub amount: u64,
    pub currency: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Issued { due: u32 },
    Discounted { proceeds: u64, discount: u64 },
    Settled { payments: Vec<(String, u64)>, dishonored: bool, claim: Option<Claim> },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bill {
    pub terms: Issue,
    pub due: u32,
    pub holder: String,
    pub endorsers: Vec<String>,
    pub outcome: Option<Outcome>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ledger {
    accounts: BTreeMap<String, Account>,
    initial: BTreeMap<String, Account>,
    bills: BTreeMap<String, Bill>,
    receipts: BTreeSet<String>,
    history: Vec<Order>,
    day: u32,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    version: u16,
    initial: BTreeMap<String, Account>,
    history: Vec<Order>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
}
fn good_id(id: &str) -> bool {
    super::standard_goods::IDS.contains(&id)
}
fn cash(account: &Account, currency: &str) -> u64 {
    account.cash.get(currency).copied().unwrap_or(0)
}
fn spare(account: &Account, currency: &str) -> u64 {
    cash(account, currency).saturating_sub(account.reserve_floor.get(currency).copied().unwrap_or(0))
}
impl Ledger {
    pub fn new(accounts: BTreeMap<String, Account>) -> Result<Self, Error> {
        if accounts.iter().any(|(id,a)| !valid_id(id) || a.credit > 100
            || a.cash.keys().any(|id| !valid_id(id))
            || a.goods.keys().any(|id| !good_id(id))
            || a.reserve_floor.iter().any(|(id,n)| !a.bank || !valid_id(id) || *n > cash(a,id))) {
            return Err(Error::BadAccount);
        }
        Ok(Self { initial: accounts.clone(), accounts, bills: BTreeMap::new(),
            receipts: BTreeSet::new(), history: Vec::new(), day: 0 })
    }
    pub fn account(&self, id: &str) -> Option<&Account> { self.accounts.get(id) }
    pub fn bill(&self, id: &str) -> Option<&Bill> { self.bills.get(id) }
    pub fn day(&self) -> u32 { self.day }
    pub fn save(&self) -> Result<Vec<u8>, Error> {
        serde_json::to_vec(&Archive { version: VERSION, initial: self.initial.clone(), history: self.history.clone() })
            .map_err(|_| Error::BadSave)
    }
    pub fn restore(bytes: &[u8]) -> Result<Self, Error> {
        let archive: Archive = serde_json::from_slice(bytes).map_err(|_| Error::BadSave)?;
        if archive.version != VERSION { return Err(Error::BadSave); }
        let mut book = Self::new(archive.initial).map_err(|_| Error::BadSave)?;
        for order in archive.history { book.apply(order).map_err(|_| Error::BadSave)?; }
        if book.save()?.as_slice() != bytes { return Err(Error::BadSave); }
        Ok(book)
    }
    pub fn apply(&mut self, order: Order) -> Result<Outcome, Error> {
        if !valid_id(&order.receipt) { return Err(Error::BadInput); }
        if self.receipts.contains(&order.receipt) { return Err(Error::Replay); }
        if order.day < self.day { return Err(Error::BadDay); }
        let mut next = self.clone();
        let outcome = match &order.instruction {
            Instruction::Issue(terms) => next.issue(order.day, terms)?,
            Instruction::Discount { bill, holder, bank, annual_bp } => next.discount(order.day, bill, holder, bank, *annual_bp)?,
            Instruction::Settle { bill } => next.settle(order.day, bill)?,
        };
        next.day = order.day;
        next.receipts.insert(order.receipt.clone());
        next.history.push(order);
        *self = next;
        Ok(outcome)
    }
    fn issue(&mut self, day: u32, terms: &Issue) -> Result<Outcome, Error> {
        if !valid_id(&terms.id) || !valid_id(&terms.currency) || !good_id(&terms.good)
            || terms.face == 0 || terms.units == 0 || terms.buyer == terms.seller || terms.acceptor == terms.seller {
            return Err(Error::BadInput);
        }
        if self.bills.contains_key(&terms.id) { return Err(Error::AlreadyExists); }
        if !matches!(terms.term_days, 30 | 60 | 90) { return Err(Error::BadTerm); }
        let due = day.checked_add(terms.term_days).ok_or(Error::Overflow)?;
        let buyer = self.accounts.get(&terms.buyer).ok_or(Error::BadAccount)?;
        let acceptor = self.accounts.get(&terms.acceptor).ok_or(Error::BadAccount)?;
        let seller = self.accounts.get(&terms.seller).ok_or(Error::BadAccount)?;
        if buyer.credit < MIN_CREDIT || acceptor.credit < MIN_CREDIT { return Err(Error::LowCredit); }
        let stock = seller.goods.get(&terms.good).copied().unwrap_or(0).checked_sub(terms.units).ok_or(Error::InsufficientStock)?;
        let delivered = buyer.goods.get(&terms.good).copied().unwrap_or(0).checked_add(terms.units).ok_or(Error::Overflow)?;
        self.accounts.get_mut(&terms.seller).ok_or(Error::BadAccount)?.goods.insert(terms.good.clone(), stock);
        self.accounts.get_mut(&terms.buyer).ok_or(Error::BadAccount)?.goods.insert(terms.good.clone(), delivered);
        self.bills.insert(terms.id.clone(), Bill { terms: terms.clone(), due, holder: terms.seller.clone(),
            endorsers: Vec::new(), outcome: None });
        Ok(Outcome::Issued { due })
    }
    fn transfer(&mut self, from: &str, to: &str, currency: &str, amount: u64) -> Result<(), Error> {
        if from == to || amount == 0 { return Err(Error::BadInput); }
        let payer = self.accounts.get(from).ok_or(Error::BadAccount)?;
        let payee = self.accounts.get(to).ok_or(Error::BadAccount)?;
        if spare(payer, currency) < amount { return Err(Error::InsufficientReserves); }
        let debit = cash(payer, currency) - amount;
        let credit = cash(payee, currency).checked_add(amount).ok_or(Error::Overflow)?;
        self.accounts.get_mut(from).ok_or(Error::BadAccount)?.cash.insert(currency.to_owned(), debit);
        self.accounts.get_mut(to).ok_or(Error::BadAccount)?.cash.insert(currency.to_owned(), credit);
        Ok(())
    }
    fn discount(&mut self, day: u32, id: &str, holder: &str, bank: &str, annual_bp: u16) -> Result<Outcome, Error> {
        let bill = self.bills.get(id).ok_or(Error::UnknownBill)?.clone();
        if bill.outcome.is_some() || !bill.endorsers.is_empty() || day >= bill.due || holder != bill.holder
            || bank == holder || bank == bill.terms.buyer || bank == bill.terms.acceptor {
            return Err(Error::BadState);
        }
        if annual_bp > 10_000 || !self.accounts.get(bank).ok_or(Error::BadAccount)?.bank { return Err(Error::BadInput); }
        let discount = discount_amount(bill.terms.face, bill.due - day, annual_bp)?;
        let proceeds = bill.terms.face.checked_sub(discount).ok_or(Error::Overflow)?;
        self.transfer(bank, holder, &bill.terms.currency, proceeds)?;
        let open = self.bills.get_mut(id).ok_or(Error::UnknownBill)?;
        open.endorsers.push(holder.to_owned());
        open.holder = bank.to_owned();
        Ok(Outcome::Discounted { proceeds, discount })
    }
    fn settle(&mut self, day: u32, id: &str) -> Result<Outcome, Error> {
        let bill = self.bills.get(id).ok_or(Error::UnknownBill)?.clone();
        if bill.outcome.is_some() { return Err(Error::BadState); }
        if day < bill.due { return Err(Error::NotDue); }
        let mut remaining = bill.terms.face;
        let mut payments = Vec::new();
        let mut seen = BTreeSet::new();
        let mut dishonored = false;
        for debtor in std::iter::once(&bill.terms.acceptor).chain(bill.endorsers.iter().rev()).chain(std::iter::once(&bill.terms.buyer)) {
            if remaining == 0 { break; }
            if debtor == &bill.holder || !seen.insert(debtor.clone()) { continue; }
            let a = self.accounts.get(debtor).ok_or(Error::BadAccount)?;
            let paid = remaining.min(spare(a, &bill.terms.currency));
            if paid < remaining {
                if debtor == &bill.terms.acceptor { dishonored = true; }
                let credit = a.credit.saturating_sub(20);
                self.accounts.get_mut(debtor).ok_or(Error::BadAccount)?.credit = credit;
            }
            if paid != 0 {
                self.transfer(debtor, &bill.holder, &bill.terms.currency, paid)?;
                payments.push((debtor.clone(), paid));
                remaining -= paid;
            }
        }
        let claim = (remaining != 0).then(|| Claim { obligor: bill.terms.acceptor, amount: remaining, currency: bill.terms.currency });
        let outcome = Outcome::Settled { payments, dishonored, claim };
        self.bills.get_mut(id).ok_or(Error::UnknownBill)?.outcome = Some(outcome.clone());
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests;

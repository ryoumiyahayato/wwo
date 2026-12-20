//! Opt-in account book for customs dues and funded sovereign borrowing.
//! Amounts are indivisible minor units of the stated instrument; claims are not cash.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod debt;
pub use debt::*;

pub type Id = String;
pub type Result<T> = std::result::Result<T, Error>;
type Balances = BTreeMap<String, u64>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Identity,
    Instrument,
    Terms,
    Unknown,
    Duplicate,
    ReplayConflict,
    NotCrossBorder,
    InsufficientCash,
    OutsideDeficit,
    NotSubscribed,
    Overflow,
    Clock,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Money {
    Gold,
    Silver,
    Notes(Id),
}
impl Money {
    fn key(&self) -> Result<String> {
        Ok(match self {
            Self::Gold => "gold".into(),
            Self::Silver => "silver".into(),
            Self::Notes(i) if !i.trim().is_empty() => format!("note:{i}"),
            _ => return Err(Error::Instrument),
        })
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Role {
    Treasury,
    Bank,
    Capitalist,
    Syndicate,
    Merchant,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Account {
    polity: Id,
    role: Role,
    balances: Balances,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CustomsSide {
    Import,
    Export,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CustomsEntry {
    pub shipment: Id,
    pub origin: Id,
    pub destination: Id,
    pub side: CustomsSide,
    pub payer: Id,
    pub good: Id,
    pub invoice_value: u64,
    pub duty_bp: u16,
    pub money: Money,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FiscalOutlay {
    /// Stable ID of the authorized fiscal obligation, not a bond or payment ID.
    pub id: Id,
    pub polity: Id,
    pub payee: Id,
    pub money: Money,
    pub limit: u64,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OutlayState {
    pub terms: FiscalOutlay,
    pub paid: u64,
    /// Actual treasury cash restricted to disbursements on this obligation.
    pub reserved: u64,
}
impl OutlayState {
    fn unfunded(&self) -> Result<u64> {
        self.terms
            .limit
            .checked_sub(self.paid)
            .and_then(|left| left.checked_sub(self.reserved))
            .ok_or(Error::Terms)
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FiscalPayment {
    /// Stable receipt ID for this installment; a single obligation can have several receipts.
    pub voucher: Id,
    pub outlay: Id,
    pub units: u64,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Purpose {
    Expenditure { voucher: Id, outlay: Id },
    Customs { shipment: Id, side: CustomsSide },
    BondSubscription { bond: Id },
    Interest { bond: Id, period: u16 },
    Redemption { bond: Id },
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Posting {
    pub day: u32,
    pub debit_from: Id,
    pub credit_to: Id,
    pub money: Money,
    pub units: u64,
    pub purpose: Purpose,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FinanceBook {
    pub(super) day: u32,
    accounts: BTreeMap<Id, Account>,
    pub(super) treasuries: BTreeMap<Id, Id>,
    pub(super) credit: BTreeMap<Id, Credit>,
    pub(super) bonds: BTreeMap<Id, Bond>,
    outlays: BTreeMap<Id, OutlayState>,
    expenditures: BTreeMap<Id, FiscalPayment>,
    imports: BTreeMap<Id, CustomsEntry>,
    exports: BTreeMap<Id, CustomsEntry>,
    pub(super) journal: Vec<Posting>,
}
pub struct OpeningAccount {
    pub id: Id,
    pub polity: Id,
    pub role: Role,
    pub balances: Vec<(Money, u64)>,
}
impl FinanceBook {
    /// Snapshot the actual opening wallets once; there is no runtime mint or overdraft API.
    pub fn open(
        day: u32,
        accounts: Vec<OpeningAccount>,
        grades: BTreeMap<Id, Grade>,
    ) -> Result<Self> {
        let mut b = Self {
            day,
            accounts: BTreeMap::new(),
            treasuries: BTreeMap::new(),
            credit: grades
                .into_iter()
                .map(|(k, grade)| (k, Credit { grade, defaults: 0 }))
                .collect(),
            bonds: BTreeMap::new(),
            outlays: BTreeMap::new(),
            expenditures: BTreeMap::new(),
            imports: BTreeMap::new(),
            exports: BTreeMap::new(),
            journal: vec![],
        };
        for a in accounts {
            if a.id.trim().is_empty() || a.polity.trim().is_empty() {
                return Err(Error::Identity);
            }
            let mut balances = Balances::new();
            for (m, n) in a.balances {
                if balances.insert(m.key()?, n).is_some() {
                    return Err(Error::Duplicate);
                }
            }
            if a.role == Role::Treasury
                && b.treasuries
                    .insert(a.polity.clone(), a.id.clone())
                    .is_some()
            {
                return Err(Error::Duplicate);
            }
            if b.accounts
                .insert(
                    a.id,
                    Account {
                        polity: a.polity,
                        role: a.role,
                        balances,
                    },
                )
                .is_some()
            {
                return Err(Error::Duplicate);
            }
        }
        if b.treasuries.keys().ne(b.credit.keys()) {
            return Err(Error::Identity);
        }
        Ok(b)
    }
    pub fn day(&self) -> u32 {
        self.day
    }
    pub fn postings(&self) -> &[Posting] {
        &self.journal
    }
    pub fn balance(&self, account: &str, money: &Money) -> Result<u64> {
        Ok(*self
            .accounts
            .get(account)
            .ok_or(Error::Unknown)?
            .balances
            .get(&money.key()?)
            .unwrap_or(&0))
    }
    /// One net total per monetary instrument; gold, silver and differing note issuers never cancel.
    pub fn totals(&self) -> BTreeMap<String, u128> {
        let mut t = BTreeMap::new();
        for a in self.accounts.values() {
            for (k, n) in &a.balances {
                *t.entry(k.clone()).or_default() += u128::from(*n);
            }
        }
        t
    }
    fn reserved_cash(&self, account: &str, key: &str) -> Result<u64> {
        let a = self.accounts.get(account).ok_or(Error::Unknown)?;
        if a.role != Role::Treasury {
            return Ok(0);
        }
        self.outlays
            .values()
            .filter(|o| o.terms.polity == a.polity && o.reserved != 0)
            .try_fold(0_u64, |total, o| {
                if o.terms.money.key()? == key {
                    total.checked_add(o.reserved).ok_or(Error::Overflow)
                } else {
                    Ok(total)
                }
            })
    }
    pub fn available_cash(&self, account: &str, money: &Money) -> Result<u64> {
        self.balance(account, money)?
            .checked_sub(self.reserved_cash(account, &money.key()?)?)
            .ok_or(Error::Terms)
    }
    fn apply(&mut self, posts: Vec<Posting>) -> Result<()> {
        self.apply_with_release(posts, None)
    }
    fn apply_with_release(
        &mut self,
        posts: Vec<Posting>,
        release: Option<(&str, &str, u64)>,
    ) -> Result<()> {
        // Stage only touched wallets. A late overflow/shortfall cannot leave a partial syndicate payment.
        let mut next = BTreeMap::<(String, String), u64>::new();
        for p in &posts {
            if p.debit_from == p.credit_to || p.units == 0 {
                return Err(Error::Terms);
            }
            for (id, debit) in [(&p.debit_from, true), (&p.credit_to, false)] {
                let n = next
                    .entry((id.clone(), p.money.key()?))
                    .or_insert(self.balance(id, &p.money)?);
                *n = if debit {
                    n.checked_sub(p.units).ok_or(Error::InsufficientCash)?
                } else {
                    n.checked_add(p.units).ok_or(Error::Overflow)?
                };
            }
        }
        // Every debit path, including customs and debt service, keeps other open obligations funded.
        for ((id, key), n) in &next {
            let reserved = self.reserved_cash(id, key)?;
            let unlocked = release
                .filter(|(a, k, _)| *a == id && *k == key)
                .map_or(0, |(_, _, units)| units);
            if *n < reserved.checked_sub(unlocked).ok_or(Error::Terms)? {
                return Err(Error::InsufficientCash);
            }
        }
        for ((id, k), n) in next {
            self.accounts
                .get_mut(&id)
                .expect("validated wallet")
                .balances
                .insert(k, n);
        }
        self.journal.extend(posts);
        Ok(())
    }
    /// Both sides may levy a shipment once. An exact retry is a no-op, even after a saved day.
    pub fn collect_customs(&mut self, e: CustomsEntry) -> Result<u64> {
        let receipts = match e.side {
            CustomsSide::Import => &self.imports,
            CustomsSide::Export => &self.exports,
        };
        if let Some(old) = receipts.get(&e.shipment) {
            return if old == &e {
                Ok(0)
            } else {
                Err(Error::ReplayConflict)
            };
        }
        if e.origin == e.destination {
            return Err(Error::NotCrossBorder);
        }
        if e.shipment.trim().is_empty()
            || !super::standard_goods::IDS.contains(&e.good.as_str())
            || e.invoice_value == 0
            || e.duty_bp > 10_000
        {
            return Err(Error::Terms);
        }
        let jurisdiction = match e.side {
            CustomsSide::Import => &e.destination,
            CustomsSide::Export => &e.origin,
        };
        if !self.treasuries.contains_key(&e.origin)
            || !self.treasuries.contains_key(&e.destination)
            || self.accounts.get(&e.payer).ok_or(Error::Unknown)?.polity != *jurisdiction
        {
            return Err(Error::Identity);
        }
        e.money.key()?;
        if matches!(&e.money,Money::Notes(p) if p!=jurisdiction) {
            return Err(Error::Instrument);
        }
        let treasury = self.treasuries[jurisdiction].clone();
        if treasury == e.payer {
            return Err(Error::Identity);
        }
        let amount = (u128::from(e.invoice_value) * u128::from(e.duty_bp) / 10_000) as u64;
        if amount > 0 {
            self.apply(vec![Posting {
                day: self.day,
                debit_from: e.payer.clone(),
                credit_to: treasury,
                money: e.money.clone(),
                units: amount,
                purpose: Purpose::Customs {
                    shipment: e.shipment.clone(),
                    side: e.side,
                },
            }])?;
        }
        let receipts = match e.side {
            CustomsSide::Import => &mut self.imports,
            CustomsSide::Export => &mut self.exports,
        };
        receipts.insert(e.shipment.clone(), e);
        Ok(amount)
    }
}

impl FinanceBook {
    /// Register a binding obligation once. Exact registration retries leave its history intact.
    pub fn register_outlay(&mut self, terms: FiscalOutlay) -> Result<()> {
        if let Some(old) = self.outlays.get(&terms.id) {
            return if old.terms == terms {
                Ok(())
            } else {
                Err(Error::ReplayConflict)
            };
        }
        if terms.id.trim().is_empty() || terms.limit == 0 {
            return Err(Error::Terms);
        }
        terms.money.key()?;
        let treasury = self.treasuries.get(&terms.polity).ok_or(Error::Unknown)?;
        if treasury == &terms.payee || !self.accounts.contains_key(&terms.payee) {
            return Err(Error::Identity);
        }
        self.outlays.insert(
            terms.id.clone(),
            OutlayState {
                terms,
                paid: 0,
                reserved: 0,
            },
        );
        Ok(())
    }

    pub fn outlay(&self, id: &str) -> Option<&OutlayState> {
        self.outlays.get(id)
    }

    /// Pay the registered recipient in the registered instrument; spent proceeds cannot be borrowed again.
    pub fn pay_outlay(&mut self, e: FiscalPayment) -> Result<u64> {
        if let Some(old) = self.expenditures.get(&e.voucher) {
            return if old == &e {
                Ok(0)
            } else {
                Err(Error::ReplayConflict)
            };
        }
        if e.voucher.trim().is_empty() || e.units == 0 {
            return Err(Error::Terms);
        }
        let o = self.outlays.get(&e.outlay).ok_or(Error::Unknown)?;
        o.unfunded()?;
        let paid = o.paid.checked_add(e.units).ok_or(Error::Overflow)?;
        if paid > o.terms.limit {
            return Err(Error::Terms);
        }
        let released = e.units.min(o.reserved);
        let reserved = o.reserved - released;
        let from = self
            .treasuries
            .get(&o.terms.polity)
            .ok_or(Error::Unknown)?
            .clone();
        let money = o.terms.money.clone();
        let key = money.key()?;
        self.apply_with_release(
            vec![Posting {
                day: self.day,
                debit_from: from.clone(),
                credit_to: o.terms.payee.clone(),
                money,
                units: e.units,
                purpose: Purpose::Expenditure {
                    voucher: e.voucher.clone(),
                    outlay: e.outlay.clone(),
                },
            }],
            Some((&from, &key, released)),
        )?;
        let o = self
            .outlays
            .get_mut(&e.outlay)
            .expect("validated obligation");
        o.paid = paid;
        o.reserved = reserved;
        let n = e.units;
        self.expenditures.insert(e.voucher.clone(), e);
        Ok(n)
    }
}
#[cfg(test)]
mod tests;

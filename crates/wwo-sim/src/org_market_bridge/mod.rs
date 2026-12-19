//! Standalone organization-market settlement kernel. Call `open_day` before
//! ordinary market clearing. The host must authenticate org signatures and
//! submit actual logistics service vouchers; this module is not a second bank.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

mod contracts;
mod logistics;

pub use contracts::*;
pub use logistics::*;

pub type OrganizationId = String;
pub type CurrencyId = String;
pub type CommodityId = String;
pub type Day = u32;
pub type Amount = u64;

pub const COMMODITY_CATALOG_JSON: &str =
    include_str!("../../../../data/alpha/commodity_market_1900.json");
pub const CREDIT_AT_OPEN: u8 = 100;
const VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidId,
    UnknownOrganization,
    UnknownCommodity,
    BadTerms,
    BadAssent,
    Conflict,
    BadDay,
    Overflow,
    InsufficientCash,
    UnknownAsset,
    BadVoucher,
    UnknownVoucher,
    BadSave,
}

fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b":._-".contains(&c))
}

pub fn standard_commodities() -> &'static BTreeSet<CommodityId> {
    #[derive(Deserialize)]
    struct Catalog {
        commodities: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        commodity_id: CommodityId,
    }
    static IDS: OnceLock<BTreeSet<CommodityId>> = OnceLock::new();
    IDS.get_or_init(|| {
        let catalog: Catalog = serde_json::from_str(COMMODITY_CATALOG_JSON)
            .expect("the bundled game commodity catalog must parse");
        let len = catalog.commodities.len();
        let ids: BTreeSet<_> = catalog
            .commodities
            .into_iter()
            .map(|row| row.commodity_id)
            .collect();
        assert_eq!(len, 67, "the game catalog must contain 67 entries");
        assert_eq!(ids.len(), len, "the game catalog must contain unique IDs");
        ids
    })
}

/// Actual spendable minor units per currency and actual stock per commodity.
/// The host supplies these balances at initial import. No credit line or
/// currency conversion is implied when a contract or voucher is created.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationBooks {
    cash: BTreeMap<CurrencyId, Amount>,
    stock: BTreeMap<CommodityId, Amount>,
    credit: u8,
}

impl Default for OrganizationBooks {
    fn default() -> Self {
        Self {
            cash: BTreeMap::new(),
            stock: BTreeMap::new(),
            credit: CREDIT_AT_OPEN,
        }
    }
}

impl OrganizationBooks {
    pub fn from_balances(
        cash: BTreeMap<CurrencyId, Amount>,
        stock: BTreeMap<CommodityId, Amount>,
        credit: u8,
    ) -> Result<Self, Error> {
        let books = Self {
            cash,
            stock,
            credit,
        };
        books.validate()?;
        Ok(books)
    }

    fn validate(&self) -> Result<(), Error> {
        if self.credit > CREDIT_AT_OPEN || self.cash.keys().any(|key| !id(key)) {
            return Err(Error::BadTerms);
        }
        if self
            .stock
            .keys()
            .any(|key| !standard_commodities().contains(key))
        {
            return Err(Error::UnknownCommodity);
        }
        Ok(())
    }

    pub fn cash(&self, currency: &str) -> Amount {
        self.cash.get(currency).copied().unwrap_or(0)
    }

    pub fn stock(&self, commodity: &str) -> Amount {
        self.stock.get(commodity).copied().unwrap_or(0)
    }

    pub fn credit(&self) -> u8 {
        self.credit
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationMarketBridge {
    version: u16,
    day: Day,
    books: BTreeMap<OrganizationId, OrganizationBooks>,
    contracts: BTreeMap<String, ContractState>,
    logistics: LogisticsFeeLedger,
}

impl OrganizationMarketBridge {
    /// Start at a day whose contract phase is already closed. Contract
    /// invitations are prospective: first due must follow this day.
    pub fn new(
        day: Day,
        books: BTreeMap<OrganizationId, OrganizationBooks>,
    ) -> Result<Self, Error> {
        if books.keys().any(|key| !id(key)) {
            return Err(Error::InvalidId);
        }
        for value in books.values() {
            value.validate()?;
        }
        Ok(Self {
            version: VERSION,
            day,
            books,
            contracts: BTreeMap::new(),
            logistics: LogisticsFeeLedger::default(),
        })
    }

    pub fn day(&self) -> Day {
        self.day
    }

    pub fn books(&self, organization: &str) -> Option<&OrganizationBooks> {
        self.books.get(organization)
    }

    pub fn logistics(&self) -> &LogisticsFeeLedger {
        &self.logistics
    }

    pub fn save(&self) -> Result<Vec<u8>, Error> {
        serde_json::to_vec(self).map_err(|_| Error::BadSave)
    }

    /// Read our own canonical output only. A duplicate JSON map key, unknown
    /// field, omitted reference or noncanonical encoding cannot silently load.
    pub fn restore(bytes: &[u8]) -> Result<Self, Error> {
        let s: Self = serde_json::from_slice(bytes).map_err(|_| Error::BadSave)?;
        if s.version != VERSION || s.save()?.as_slice() != bytes {
            return Err(Error::BadSave);
        }
        for (org, books) in &s.books {
            if !id(org) {
                return Err(Error::BadSave);
            }
            books.validate().map_err(|_| Error::BadSave)?;
        }
        for (key, c) in &s.contracts {
            c.validate(key, s.day, &s.books)?;
        }
        s.logistics.validate(s.day, &s.books)?;
        Ok(s)
    }
}

fn transfer_between(
    payer: &mut OrganizationBooks,
    receiver: &mut OrganizationBooks,
    currency: &str,
    amount: Amount,
) -> Result<(), Error> {
    if amount == 0 {
        return Ok(());
    }
    let debit = payer
        .cash(currency)
        .checked_sub(amount)
        .ok_or(Error::InsufficientCash)?;
    let credit = receiver
        .cash(currency)
        .checked_add(amount)
        .ok_or(Error::Overflow)?;
    payer.cash.insert(currency.to_owned(), debit);
    receiver.cash.insert(currency.to_owned(), credit);
    Ok(())
}

#[cfg(test)]
mod tests;

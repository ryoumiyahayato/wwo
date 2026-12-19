//! Integer accounting for fictional game inventories and abstract edge capacities.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod goods;
const VERSION: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid, Unknown, Unauthorized, ReplayConflict, Overflow, Save,
}

fn id(x: &str) -> bool { !x.is_empty() && x.trim() == x }

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub cash: u64,
    pub stock: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    pub accounts: BTreeMap<String, Account>,
    pub budget_holders: BTreeSet<String>,
    pub requisition_authorities: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EdgeStatus {
    Open,
    Closed,
    Capped(u64),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terms {
    pub buyer: String,
    pub seller: String,
    pub good: String,
    pub requested: u64,
    pub unit_price: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    Purchase { terms: Terms, budget: u64 },
    Requisition { terms: Terms },
    Compensate { claim: String, budget: u64 },
    // Trusted scenario inputs; not accessible as player-authored capabilities.
    Wartime { active: bool, caps: BTreeMap<String, u64> },
    SetEdge { edge: String, status: EdgeStatus },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Receipt {
    Transfer { units: u64, paid: u64, debt: u64, public_trust_loss: u64, credit_loss: u64 },
    Compensation { paid: u64, remaining: u64 },
    Policy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    pub payer: String,
    pub payee: String,
    pub original: u64,
    pub outstanding: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry { key: String, command: Command }

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive { version: u8, opening: Opening, journal: Vec<Entry> }

pub struct Bridge {
    opening: Opening,
    accounts: BTreeMap<String, Account>,
    catalog: BTreeSet<String>,
    claims: BTreeMap<String, Claim>,
    edges: BTreeMap<String, EdgeStatus>,
    caps: BTreeMap<String, u64>,
    active: bool,
    journal: Vec<Entry>,
    used: BTreeMap<String, (usize, Receipt)>,
}

impl Bridge {
    pub fn new(opening: Opening) -> Result<Self, Error> {
        let catalog: BTreeSet<_> = goods::IDS.iter().map(|id| (*id).to_owned()).collect();
        if opening.accounts.iter().any(|(key, a)| !id(key)
            || a.stock.keys().any(|k| !catalog.contains(k)))
            || opening.budget_holders.iter().any(|key| !opening.accounts.contains_key(key))
            || !opening.requisition_authorities.is_subset(&opening.budget_holders)
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            accounts: opening.accounts.clone(), opening, catalog, claims: BTreeMap::new(),
            edges: BTreeMap::new(), caps: BTreeMap::new(), active: false, journal: Vec::new(),
            used: BTreeMap::new(),
        })
    }

    pub fn account(&self, name: &str) -> Option<&Account> { self.accounts.get(name) }
    pub fn claim(&self, key: &str) -> Option<&Claim> { self.claims.get(key) }
    pub fn edge_capacity(&self, edge: &str, base: u64) -> u64 {
        match self.edges.get(edge) {
            Some(EdgeStatus::Closed) => 0,
            Some(EdgeStatus::Capped(cap)) => base.min(*cap),
            _ => base,
        }
    }

    pub fn apply(&mut self, key: &str, command: Command) -> Result<Receipt, Error> {
        if !id(key) { return Err(Error::Invalid); }
        if let Some((index, receipt)) = self.used.get(key) {
            return if self.journal[*index].command == command { Ok(receipt.clone()) }
                else { Err(Error::ReplayConflict) };
        }
        let receipt = match &command {
            Command::Purchase { terms, budget } => self.transfer(key, terms, Some(*budget))?,
            Command::Requisition { terms } => self.transfer(key, terms, None)?,
            Command::Compensate { claim, budget } => self.compensate(claim, *budget)?,
            Command::Wartime { active, caps } => {
                if (!*active && !caps.is_empty())
                    || caps.iter().any(|(k, v)| !self.catalog.contains(k) || *v == 0)
                { return Err(Error::Invalid); }
                self.active = *active;
                self.caps = caps.clone();
                Receipt::Policy
            }
            Command::SetEdge { edge, status } => {
                if !id(edge) { return Err(Error::Invalid); }
                if *status == EdgeStatus::Open { self.edges.remove(edge); }
                else { self.edges.insert(edge.clone(), *status); }
                Receipt::Policy
            }
        };
        self.used.insert(key.into(), (self.journal.len(), receipt.clone()));
        self.journal.push(Entry { key: key.into(), command });
        Ok(receipt)
    }

    fn transfer(&mut self, key: &str, t: &Terms, budget: Option<u64>) -> Result<Receipt, Error> {
        if !self.catalog.contains(&t.good) || t.requested == 0 || t.unit_price == 0
            || t.buyer == t.seller
        { return Err(Error::Invalid); }
        if !self.opening.budget_holders.contains(&t.buyer) { return Err(Error::Unauthorized); }
        if budget.is_none() && (!self.active
            || !self.opening.requisition_authorities.contains(&t.buyer)
            || !self.caps.get(&t.good).is_some_and(|cap| t.unit_price <= *cap)) {
            return Err(Error::Unauthorized);
        }
        let mut buyer = self.accounts.get(&t.buyer).ok_or(Error::Unknown)?.clone();
        let mut seller = self.accounts.get(&t.seller).ok_or(Error::Unknown)?.clone();
        let stock = seller.stock.get(&t.good).copied().unwrap_or(0);
        let limit = budget.map_or(u64::MAX, |b| b.min(buyer.cash) / t.unit_price);
        let units = t.requested.min(stock).min(limit);
        let liability = units.checked_mul(t.unit_price).ok_or(Error::Overflow)?;
        // Requisitions book a payable; only a distinct funded compensation moves cash.
        let (paid, debt) = if budget.is_some() { (liability, 0) } else { (0, liability) };
        if units > 0 {
            let received = buyer.stock.get(&t.good).copied().unwrap_or(0)
                .checked_add(units).ok_or(Error::Overflow)?;
            buyer.cash -= paid;
            seller.cash = seller.cash.checked_add(paid).ok_or(Error::Overflow)?;
            buyer.stock.insert(t.good.clone(), received);
            seller.stock.insert(t.good.clone(), stock - units);
            self.accounts.insert(t.buyer.clone(), buyer);
            self.accounts.insert(t.seller.clone(), seller);
        }
        if debt > 0 {
            self.claims.insert(key.into(), Claim {
                payer: t.buyer.clone(), payee: t.seller.clone(), original: debt, outstanding: debt,
            });
        }
        let loss = if budget.is_none() { units } else { 0 };
        Ok(Receipt::Transfer { units, paid, debt, public_trust_loss: loss, credit_loss: loss })
    }

    fn compensate(&mut self, claim_id: &str, budget: u64) -> Result<Receipt, Error> {
        let claim = self.claims.get_mut(claim_id).ok_or(Error::Unknown)?;
        let mut payer = self.accounts[&claim.payer].clone();
        let mut payee = self.accounts[&claim.payee].clone();
        let paid = budget.min(payer.cash).min(claim.outstanding);
        payee.cash = payee.cash.checked_add(paid).ok_or(Error::Overflow)?;
        payer.cash -= paid;
        claim.outstanding -= paid;
        self.accounts.insert(claim.payer.clone(), payer);
        self.accounts.insert(claim.payee.clone(), payee);
        Ok(Receipt::Compensation { paid, remaining: claim.outstanding })
    }

    pub fn save(&self) -> Result<Vec<u8>, Error> {
        serde_json::to_vec(&Archive { version: VERSION, opening: self.opening.clone(),
            journal: self.journal.clone() }).map_err(|_| Error::Save)
    }

    pub fn restore(bytes: &[u8]) -> Result<Self, Error> {
        let archive: Archive = serde_json::from_slice(bytes).map_err(|_| Error::Save)?;
        if archive.version != VERSION { return Err(Error::Save); }
        let mut state = Self::new(archive.opening)?;
        for e in archive.journal {
            if state.used.contains_key(&e.key) { return Err(Error::Save); }
            state.apply(&e.key, e.command)?;
        }
        Ok(state)
    }
}

#[cfg(test)]
mod tests;

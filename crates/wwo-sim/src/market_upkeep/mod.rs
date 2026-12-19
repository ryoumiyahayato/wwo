//! Monthly fixed-asset maintenance and local-market settlement.
//! Integer amounts use the caller's smallest commodity unit and centimes.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const SCHEMA: u16 = 1;
pub const FULL_EFFICIENCY_BP: u16 = 10_000;

/// Ledger commodity IDs, not additional goods or aliases.
pub const INPUT_IDS: [&str; 5] = ["cement", "coal", "lumber", "machinery", "steel"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Factory,
    RailSegment,
    Port,
    Fleet,
}

impl AssetKind {
    pub fn monthly_depreciation_bp(self) -> u16 {
        match self {
            Self::Factory => 100,
            Self::RailSegment => 50,
            Self::Port => 50,
            Self::Fleet => 125,
        }
    }

    fn basket(self) -> &'static [(&'static str, u64)] {
        match self {
            Self::Factory => &[("cement", 1), ("machinery", 2), ("steel", 2)],
            Self::RailSegment => &[("lumber", 3), ("steel", 2)],
            Self::Port => &[("cement", 3), ("lumber", 2), ("steel", 1)],
            Self::Fleet => &[("coal", 1), ("lumber", 1), ("machinery", 2), ("steel", 2)],
        }
    }
}

/// An absolute month identifier. January is 1 when constructed from a calendar date.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Month(u32);

impl Month {
    pub fn from_calendar(year: u16, month: u8) -> Result<Self, UpkeepError> {
        if year == 0 || !(1..=12).contains(&month) {
            return Err(UpkeepError::InvalidMonth);
        }
        Ok(Self(u32::from(year - 1) * 12 + u32::from(month - 1)))
    }

    fn valid(self) -> bool {
        self.0 < u32::from(u16::MAX) * 12
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpkeepError {
    InvalidMonth,
    OutOfSequence,
    InvalidState,
    Overflow,
    Snapshot,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    kind: AssetKind,
    owner: String,
    market: String,
    fixed_asset_units: u64,
    carry: BTreeMap<String, u16>,
    efficiency_bp: u16,
}

impl Asset {
    pub fn new(kind: AssetKind, owner: &str, market: &str, fixed_asset_units: u64)
        -> Result<Self, UpkeepError>
    {
        let a = Self {
            kind,
            owner: owner.into(),
            market: market.into(),
            fixed_asset_units,
            carry: BTreeMap::new(),
            efficiency_bp: FULL_EFFICIENCY_BP,
        };
        if a.valid() { Ok(a) } else { Err(UpkeepError::InvalidState) }
    }

    pub fn efficiency_bp(&self) -> u16 {
        self.efficiency_bp
    }

    fn valid(&self) -> bool {
        !self.owner.trim().is_empty()
            && !self.market.trim().is_empty()
            && self.fixed_asset_units > 0
            && self.efficiency_bp <= FULL_EFFICIENCY_BP
            && self.carry.iter().all(|(id, n)| {
                *n < FULL_EFFICIENCY_BP && self.kind.basket().iter().any(|(g, _)| *g == id)
            })
    }

    fn demand_and_carry(&self) -> Result<(BTreeMap<String, u64>, BTreeMap<String, u16>), UpkeepError> {
        let base = u128::from(FULL_EFFICIENCY_BP);
        let mut demand = BTreeMap::new();
        let mut carry = BTreeMap::new();
        for &(good, coefficient) in self.kind.basket() {
            let wear = u128::from(self.fixed_asset_units) * u128::from(coefficient)
                * u128::from(self.kind.monthly_depreciation_bp())
                + u128::from(self.carry.get(good).copied().unwrap_or(0));
            let quantity = u64::try_from(wear / base).map_err(|_| UpkeepError::Overflow)?;
            let remainder = (wear % base) as u16;
            if quantity > 0 { demand.insert(good.into(), quantity); }
            if remainder > 0 { carry.insert(good.into(), remainder); }
        }
        Ok((demand, carry))
    }

    /// Due quantities are quote-only; this never advances fractional depreciation.
    pub fn procurement(&self) -> Result<BTreeMap<String, u64>, UpkeepError> {
        self.demand_and_carry().map(|(d, _)| d)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub seller: String,
    pub unit_price: u64,
    pub available: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
    /// Spendable balances only. Missing accounts cannot pay or receive.
    pub cash: BTreeMap<String, u64>,
    /// Market -> commodity -> funded seller's physical supply.
    pub supply: BTreeMap<String, BTreeMap<String, Listing>>,
    /// Physical stock transferred from market into completed maintenance.
    /// Goods are tracked here for reconciliation, never listed for resale.
    pub consumed: BTreeMap<String, u64>,
}

impl Ledger {
    fn valid(&self) -> bool {
        self.cash.keys().all(|a| !a.trim().is_empty())
            && self.supply.iter().all(|(market, goods)| {
                !market.trim().is_empty() && goods.iter().all(|(good, item)| {
                    INPUT_IDS.contains(&good.as_str())
                        && item.unit_price > 0
                        && self.cash.contains_key(&item.seller)
                })
            })
            && self.consumed.keys().all(|g| INPUT_IDS.contains(&g.as_str()))
    }

    fn settle(&mut self, owner: &str, market: &str, good: &str, due: u64)
        -> Result<Purchase, UpkeepError>
    {
        let unfilled = Purchase { due, units: 0, centimes: 0, seller: None };
        let Some(owner_cash) = self.cash.get(owner).copied() else { return Ok(unfilled) };
        let Some(lot) = self.supply.get_mut(market).and_then(|m| m.get_mut(good))
            else { return Ok(unfilled) };
        if owner == lot.seller { return Ok(unfilled); }
        let units = due.min(lot.available).min(owner_cash / lot.unit_price);
        if units == 0 { return Ok(unfilled); }
        let centimes = units.checked_mul(lot.unit_price).ok_or(UpkeepError::Overflow)?;
        let supplier = self.cash[&lot.seller].checked_add(centimes).ok_or(UpkeepError::Overflow)?;
        let used = self.consumed.get(good).copied().unwrap_or(0)
            .checked_add(units).ok_or(UpkeepError::Overflow)?;
        self.cash.insert(owner.into(), owner_cash - centimes);
        self.cash.insert(lot.seller.clone(), supplier);
        lot.available -= units;
        self.consumed.insert(good.into(), used);
        Ok(Purchase { due, units, centimes, seller: Some(lot.seller.clone()) })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Purchase {
    pub due: u64,
    pub units: u64,
    pub centimes: u64,
    pub seller: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AssetReceipt {
    pub purchases: BTreeMap<String, Purchase>,
    pub efficiency_bp: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum MonthlyResult {
    Settled(BTreeMap<String, AssetReceipt>),
    Replayed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    schema: u16,
    initial_month: Month,
    last_month: Option<Month>,
    assets: BTreeMap<String, Asset>,
    ledger: Ledger,
}

impl State {
    pub fn new(initial_month: Month, ledger: Ledger) -> Result<Self, UpkeepError> {
        let s = Self { schema: SCHEMA, initial_month, last_month: None, assets: BTreeMap::new(), ledger };
        if s.valid() { Ok(s) } else { Err(UpkeepError::InvalidState) }
    }

    fn valid(&self) -> bool {
        self.schema == SCHEMA
            && self.initial_month.valid()
            && self.last_month.map_or(true, |m| m.valid() && m >= self.initial_month)
            && self.assets.iter().all(|(id, a)| !id.trim().is_empty() && a.valid())
            && self.ledger.valid()
    }

    pub fn register(&mut self, id: &str, asset: Asset) -> Result<(), UpkeepError> {
        if id.trim().is_empty() || !asset.valid() || self.assets.contains_key(id) {
            return Err(UpkeepError::InvalidState);
        }
        self.assets.insert(id.into(), asset);
        Ok(())
    }

    pub fn assets(&self) -> &BTreeMap<String, Asset> {
        &self.assets
    }

    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    /// Update the observed funding and stock before the next settlement, while
    /// preserving this module's accumulated consumption reconciliation.
    pub fn refresh_market(
        &mut self, cash: BTreeMap<String, u64>, supply: BTreeMap<String, BTreeMap<String, Listing>>,
    ) -> Result<(), UpkeepError> {
        let observed = Ledger { cash, supply, consumed: self.ledger.consumed.clone() };
        if !observed.valid() { return Err(UpkeepError::InvalidState); }
        self.ledger = observed;
        Ok(())
    }

    pub fn quote(&self) -> Result<BTreeMap<String, BTreeMap<String, u64>>, UpkeepError> {
        self.assets.iter().map(|(id, a)| Ok((id.clone(), a.procurement()?))).collect()
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, UpkeepError> {
        serde_json::to_vec(self).map_err(|_| UpkeepError::Snapshot)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, UpkeepError> {
        let s: Self = serde_json::from_slice(bytes).map_err(|_| UpkeepError::Snapshot)?;
        if s.valid() { Ok(s) } else { Err(UpkeepError::InvalidState) }
    }

    /// Only one settlement per month. The scope's own ledger, fractional
    /// amounts and month receipt marker commit together, or nothing changes.
    pub fn settle_month(&mut self, month: Month) -> Result<MonthlyResult, UpkeepError> {
        if !month.valid() { return Err(UpkeepError::InvalidMonth); }
        if !self.valid() { return Err(UpkeepError::InvalidState); }
        if self.last_month == Some(month) { return Ok(MonthlyResult::Replayed); }
        let expected = self.last_month.map_or(self.initial_month.0, |m| m.0 + 1);
        if month.0 != expected { return Err(UpkeepError::OutOfSequence); }

        let mut next = self.clone();
        let mut receipts = BTreeMap::new();
        for (id, asset) in &mut next.assets {
            let (due, carry) = asset.demand_and_carry()?;
            let mut purchases = BTreeMap::new();
            for (good, quantity) in due {
                let line = next.ledger.settle(&asset.owner, &asset.market, &good, quantity)?;
                purchases.insert(good, line);
            }
            if !purchases.is_empty() {
                // Normalize every input line before aggregation. Cheap bulk
                // material does not mask unfunded machinery or missing rails.
                let basis = u128::from(FULL_EFFICIENCY_BP);
                let total: u128 = purchases.values()
                    .map(|line| u128::from(line.units) * basis / u128::from(line.due))
                    .sum();
                let actual = (total / purchases.len() as u128) as u16;
                asset.efficiency_bp = smooth(asset.efficiency_bp, actual);
            }
            asset.carry = carry;
            receipts.insert(id.clone(), AssetReceipt { purchases, efficiency_bp: asset.efficiency_bp });
        }
        next.last_month = Some(month);
        *self = next;
        Ok(MonthlyResult::Settled(receipts))
    }
}

fn smooth(previous: u16, target: u16) -> u16 {
    // Full service restores full operation. Otherwise half the gap closes
    // each month, rounded toward the target so progress cannot stall.
    if target == FULL_EFFICIENCY_BP { return target; }
    let gap = previous.abs_diff(target);
    let step = gap / 2 + gap % 2;
    if previous > target { previous - step } else { previous + step }
}

#[cfg(test)]
mod tests;

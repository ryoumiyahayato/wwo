//! Opt-in daily industrial clearing, without any change to the host step.
//! Stocks are thousandths of a catalogue unit; currency amounts are minor units.
//! A seller quotes one indivisible delivery lot, not a synthetic exchange rate.
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

pub type Owner = u32;
pub type Currency = u32;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Good {
    Coal,
    Coke,
    IronOre,
    Limestone,
    PigIron,
    Steel,
    Copper,
    NaturalRubber,
    Machinery,
}

#[derive(Clone, Default, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Account {
    /// Already owned inventory; unspent inputs are carried into the following day.
    pub stock: BTreeMap<Good, u64>,
    pub cash: BTreeMap<Currency, u64>,
    /// Metallurgical-grade portion of owned coal, not a second commodity.
    pub coking_coal: u64,
    pub coking_seam: bool,
    /// Extractable coal in milli-tonnes; not yet tradable stock.
    pub coal_in_ground: u64,
}
fn get<K: Ord>(m: &BTreeMap<K, u64>, k: &K) -> u64 {
    m.get(k).copied().unwrap_or(0)
}
fn plus<K: Ord>(m: &mut BTreeMap<K, u64>, k: K, n: u64) -> Result<(), Error> {
    let v = get(m, &k).checked_add(n).ok_or(Error::Overflow)?;
    m.insert(k, v);
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Day,
    Owner,
    DuplicateBid,
    Terms,
    Overflow,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Process {
    CoalMine,
    CokeOven,
    BlastFurnace,
    Steelworks,
    MachineWorks,
}
use Good::*;
impl Process {
    // Minimum physically divisible production lot. MachineWorks has ten
    // sub-batches per full PM batch, with no rounding and no waived inputs.
    fn formula(self) -> (&'static [(Good, u64)], Good, u64, u64) {
        match self {
            Self::CoalMine => (&[], Coal, 25000, 0),
            Self::CokeOven => (&[(Coal, 10000)], Coke, 7200, 2800),
            Self::BlastFurnace => (
                &[(IronOre, 12000), (Coke, 6000), (Limestone, 2000)],
                PigIron,
                8000,
                12000,
            ),
            Self::Steelworks => (
                &[(PigIron, 8000), (Coke, 2000), (Limestone, 1000)],
                Steel,
                7400,
                3600,
            ),
            Self::MachineWorks => (
                &[(Steel, 300), (Copper, 30), (Coal, 50), (NaturalRubber, 5)],
                Machinery,
                100,
                35,
            ),
        }
    }
}
/// Desired stock is expressed in milli-units; urgent prices apply only to the
/// shortfall below the safety threshold. The caller supplies funded price limits.
#[derive(Clone, Copy, Debug)]
pub struct Demand {
    pub buyer: Owner,
    pub target: u64,
    pub safety: u64,
    pub bid: u64,
    pub safety_bid: u64,
    pub requires_coking_grade: bool,
}
#[derive(Clone, Debug)]
pub struct Offer {
    pub seller: Owner,
    pub good: Good,
    pub currency: Currency,
    pub lot: u64,
    pub ask: u64,
    pub available: u64,
    pub coking_grade: bool,
    pub demand: Vec<Demand>,
}
#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub plant: Owner,
    pub process: Process,
    pub capacity_lots: u64,
    pub minimum_lots: u64,
}
impl Run {
    /// Plan a shift in full catalogue batches. Machinery can open on one
    /// tenth of a batch when smoothing is enabled; no other PM is subdivided.
    pub fn shift(
        plant: Owner,
        process: Process,
        full_batches: u64,
        allow_partial: bool,
    ) -> Result<Self, Error> {
        if full_batches == 0 {
            return Err(Error::Terms);
        }
        let subdivision = if process == Process::MachineWorks {
            10
        } else {
            1
        };
        let capacity_lots = full_batches
            .checked_mul(subdivision)
            .ok_or(Error::Overflow)?;
        Ok(Self {
            plant,
            process,
            capacity_lots,
            minimum_lots: if allow_partial { 1 } else { capacity_lots },
        })
    }
    /// Size a replenishment bid from this plant's own daily PM throughput.
    /// Clearing subtracts on-hand eligible stock and truncates to real funds.
    pub fn input_bid(
        self,
        good: Good,
        target_days: u64,
        safety_days: u64,
        price: u64,
        safety_price: u64,
    ) -> Result<Demand, Error> {
        if safety_days > target_days
            || safety_price < price
            || self.minimum_lots == 0
            || self.minimum_lots > self.capacity_lots
        {
            return Err(Error::Terms);
        }
        let per_lot = self
            .process
            .formula()
            .0
            .iter()
            .find(|(g, _)| *g == good)
            .ok_or(Error::Terms)?
            .1;
        let daily = per_lot
            .checked_mul(self.capacity_lots)
            .ok_or(Error::Overflow)?;
        Ok(Demand {
            buyer: self.plant,
            target: daily.checked_mul(target_days).ok_or(Error::Overflow)?,
            safety: daily.checked_mul(safety_days).ok_or(Error::Overflow)?,
            bid: price,
            safety_bid: safety_price,
            requires_coking_grade: self.process == Process::CokeOven && good == Coal,
        })
    }
}
#[derive(Clone, Debug)]
pub enum Action {
    Clear(Offer),
    Work(Run),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flows {
    pub used: BTreeMap<Good, u64>,
    pub made: BTreeMap<Good, u64>,
    /// Non-marketable gas, slag and machining losses, in kg, never credited as goods.
    pub residue_kg: u64,
    pub extracted_kg: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    day: u32,
    accounts: BTreeMap<Owner, Account>,
    flows: Flows,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Receipt {
    Trade {
        seller: Owner,
        buyer: Owner,
        currency: Currency,
        good: Good,
        quantity: u64,
        paid: u64,
    },
    Production {
        plant: Owner,
        process: Process,
        lots: u64,
    },
}
impl State {
    pub fn new(accounts: BTreeMap<Owner, Account>) -> Self {
        Self {
            day: 0,
            accounts,
            flows: Flows::default(),
        }
    }
    pub fn accounts(&self) -> &BTreeMap<Owner, Account> {
        &self.accounts
    }
    pub fn flows(&self) -> &Flows {
        &self.flows
    }
    pub fn day(&self) -> u32 {
        self.day
    }
    /// Actions are presented in arrival/operating order. A failed day never
    /// partially posts; a repeated day cannot debit a buyer or extract twice.
    pub fn step(&mut self, day: u32, actions: &[Action]) -> Result<Vec<Receipt>, Error> {
        if self.day.checked_add(1) != Some(day) {
            return Err(Error::Day);
        }
        if self
            .accounts
            .values()
            .any(|a| a.coking_coal > get(&a.stock, &Coal))
        {
            return Err(Error::Terms);
        }
        let mut next = self.clone();
        let mut out = vec![];
        for action in actions {
            match action {
                Action::Clear(o) => next.clear(o, &mut out)?,
                Action::Work(r) => next.run(*r, &mut out)?,
            }
        }
        next.day = day;
        *self = next;
        Ok(out)
    }
    fn clear(&mut self, o: &Offer, out: &mut Vec<Receipt>) -> Result<(), Error> {
        if o.ask == 0 || o.lot == 0 || (o.good != Coal && o.coking_grade) {
            return Err(Error::Terms);
        }
        let seller = self.accounts.get(&o.seller).ok_or(Error::Owner)?;
        let held = get(&seller.stock, &o.good);
        let eligible = if o.good != Coal {
            held
        } else if o.coking_grade {
            seller.coking_coal
        } else {
            held - seller.coking_coal
        };
        let mut left = eligible.min(o.available) / o.lot;
        let mut seen = BTreeSet::new();
        let mut bids = vec![];
        for d in &o.demand {
            if !seen.insert(d.buyer) {
                return Err(Error::DuplicateBid);
            }
            if d.buyer == o.seller
                || d.safety > d.target
                || d.safety_bid < d.bid
                || (d.requires_coking_grade && o.good != Coal)
            {
                return Err(Error::Terms);
            }
            let a = self.accounts.get(&d.buyer).ok_or(Error::Owner)?;
            if d.requires_coking_grade && !o.coking_grade {
                continue;
            }
            let have = if d.requires_coking_grade {
                a.coking_coal
            } else {
                get(&a.stock, &o.good)
            };
            let total = d.target.saturating_sub(have) / o.lot;
            let urgent = d.safety.saturating_sub(have) / o.lot;
            // Largest funded bid wins; urgent tranches win equal bids, then stable owner ID.
            bids.push((Reverse(d.safety_bid), 0u8, d.buyer, urgent));
            bids.push((Reverse(d.bid), 1, d.buyer, total - urgent));
        }
        bids.sort_unstable();
        for (Reverse(limit), _, buyer, n) in bids {
            if left == 0 || limit < o.ask {
                break;
            }
            let b = self.accounts.get_mut(&buyer).ok_or(Error::Owner)?;
            let cash = get(&b.cash, &o.currency);
            let lots = n.min(left).min(cash / o.ask);
            if lots == 0 {
                continue;
            }
            let qty = lots * o.lot;
            let paid = lots * o.ask;
            b.cash.insert(o.currency, cash - paid);
            plus(&mut b.stock, o.good, qty)?;
            if o.coking_grade {
                b.coking_coal = b.coking_coal.checked_add(qty).ok_or(Error::Overflow)?;
            }
            let s = self.accounts.get_mut(&o.seller).ok_or(Error::Owner)?;
            if o.coking_grade {
                s.coking_coal -= qty;
            }
            s.stock.insert(o.good, get(&s.stock, &o.good) - qty);
            plus(&mut s.cash, o.currency, paid)?;
            left -= lots;
            out.push(Receipt::Trade {
                seller: o.seller,
                buyer,
                currency: o.currency,
                good: o.good,
                quantity: qty,
                paid,
            });
        }
        Ok(())
    }
    fn run(&mut self, r: Run, out: &mut Vec<Receipt>) -> Result<(), Error> {
        if r.minimum_lots == 0 || r.minimum_lots > r.capacity_lots {
            return Err(Error::Terms);
        }
        let a = self.accounts.get_mut(&r.plant).ok_or(Error::Owner)?;
        let (ins, product, yield_qty, residue) = r.process.formula();
        let mut lots = r.capacity_lots;
        if r.process == Process::CoalMine {
            lots = lots.min(a.coal_in_ground / yield_qty)
        }
        for &(g, q) in ins {
            lots = lots.min(get(&a.stock, &g) / q);
        }
        if r.process == Process::CokeOven {
            lots = lots.min(a.coking_coal / 10000);
        }
        if lots < r.minimum_lots {
            lots = 0
        }
        if lots > 0 {
            let made = lots.checked_mul(yield_qty).ok_or(Error::Overflow)?;
            if r.process == Process::CoalMine {
                a.coal_in_ground -= made;
                if a.coking_seam {
                    a.coking_coal = a.coking_coal.checked_add(made).ok_or(Error::Overflow)?;
                }
                self.flows.extracted_kg = self
                    .flows
                    .extracted_kg
                    .checked_add(made)
                    .ok_or(Error::Overflow)?;
            }
            for &(g, q) in ins {
                if g == Coal {
                    let high = if r.process == Process::CokeOven {
                        lots * q
                    } else {
                        (lots * q).saturating_sub(get(&a.stock, &Coal) - a.coking_coal)
                    };
                    a.coking_coal -= high;
                }
                a.stock.insert(g, get(&a.stock, &g) - lots * q);
                plus(&mut self.flows.used, g, lots * q)?;
            }
            plus(&mut a.stock, product, made)?;
            plus(&mut self.flows.made, product, made)?;
            self.flows.residue_kg = self
                .flows
                .residue_kg
                .checked_add(lots.checked_mul(residue).ok_or(Error::Overflow)?)
                .ok_or(Error::Overflow)?;
        }
        out.push(Receipt::Production {
            plant: r.plant,
            process: r.process,
            lots,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;

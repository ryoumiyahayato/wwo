//! Standalone 1900 maritime exchange. Host adapters supply real opening inventories,
//! balances, vessel capacities, operating charges and binding market orders.
//! All payments share one integer clearing unit; foreign exchange is outside this module.

mod network;
pub use network::Route;

use std::collections::{BTreeMap, BTreeSet};

use network::Opening;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    OpeningData,
    InvalidTerms,
    UnknownAccount,
    UnknownPort,
    UnknownVessel,
    InvalidCargo,
    EmptyLeg,
    NoRoute,
    Capacity,
    Stock,
    Funds,
    NonPositiveMargin,
    DuplicateVoyage,
    VesselBusy,
    ClockReversal,
    Overflow,
    Conservation,
    InvalidSave,
}
pub type Result<T> = std::result::Result<T, Error>;

pub type Stock = BTreeMap<String, BTreeMap<String, u64>>;
pub type Inventories = BTreeMap<String, Stock>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    pub operator: String,
    pub fee_per_slot: u64,
    pub handling_minutes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vessel {
    pub owner: String,
    pub home: String,
    pub slots: u64,
    pub decikm_per_hour: u64,
    pub operating_payee: String,
    pub cost_per_sailing_hour: u64,
    pub turnaround_minutes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    pub seller: String,
    pub buyer: String,
    pub good: String,
    pub units: u64,
    pub slots_per_unit: u64,
    pub forecast_lost_units: u64,
    pub purchase_price: u64,
    pub delivered_price: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Round {
    pub id: String,
    pub vessel: String,
    pub destination: String,
    pub outbound: Vec<Order>,
    pub backhaul: Vec<Order>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Leg {
    Outbound,
    Backhaul,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegPlan {
    pub from: String,
    pub to: String,
    pub ports: Vec<String>,
    pub decikm: u64,
    pub slots: u64,
    pub depart_at: u64,
    pub arrive_at: u64,
    pub goods_cost: u64,
    pub load_fee: u64,
    pub unload_fee: u64,
    pub operating_fee: u64,
    pub proceeds: u64,
    pub margin: i128,
}

impl LegPlan {
    fn cost(&self) -> Result<u64> {
        add(
            self.goods_cost,
            add(self.load_fee, add(self.unload_fee, self.operating_fee)?)?,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub outbound: LegPlan,
    pub backhaul: LegPlan,
    pub margin: i128,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub voyage: String,
    pub leg: Leg,
    pub at: u64,
    pub proceeds: u64,
    pub delivered: BTreeMap<String, u64>,
    pub lost: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Voyage {
    round: Round,
    quote: Quote,
    settled: BTreeSet<Leg>,
}

impl Voyage {
    fn leg(&self, leg: Leg) -> (&LegPlan, &[Order]) {
        match leg {
            Leg::Outbound => (&self.quote.outbound, &self.round.outbound),
            Leg::Backhaul => (&self.quote.backhaul, &self.round.backhaul),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Totals {
    pub money: u128,
    pub goods: BTreeMap<String, u128>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    version: u8,
    now: u64,
    cash: BTreeMap<String, u64>,
    stock: Inventories,
    loss: BTreeMap<String, u64>,
    ports: BTreeMap<String, Port>,
    vessels: BTreeMap<String, Vessel>,
    voyages: BTreeMap<String, Voyage>,
    anchor: Totals,
}

pub fn historic_route(from: &str, to: &str) -> Result<Route> {
    Opening::load()?.route(from, to)
}

fn add(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b).ok_or(Error::Overflow)
}

fn mul(a: u64, b: u64) -> Result<u64> {
    a.checked_mul(b).ok_or(Error::Overflow)
}

fn accumulate(map: &mut BTreeMap<String, u64>, id: &str, n: u64) -> Result<()> {
    if n > 0 {
        let entry = map.entry(id.to_owned()).or_default();
        *entry = add(*entry, n)?;
    }
    Ok(())
}

fn track(g: &mut BTreeMap<String, u128>, id: &str, amount: u64) {
    if amount > 0 {
        *g.entry(id.to_owned()).or_default() += u128::from(amount);
    }
}

impl State {
    pub fn new(
        now: u64,
        cash: BTreeMap<String, u64>,
        stock: Inventories,
        ports: BTreeMap<String, Port>,
        vessels: BTreeMap<String, Vessel>,
    ) -> Result<Self> {
        let mut state = Self {
            version: 1,
            now,
            cash,
            stock,
            loss: BTreeMap::new(),
            ports,
            vessels,
            voyages: BTreeMap::new(),
            anchor: Totals {
                money: 0,
                goods: BTreeMap::new(),
            },
        };
        state.anchor = state.totals();
        state.validate(&Opening::load()?)?;
        Ok(state)
    }

    pub fn now(&self) -> u64 {
        self.now
    }

    pub fn cash(&self, account: &str) -> Option<u64> {
        self.cash.get(account).copied()
    }

    pub fn stock(&self, port: &str, account: &str, good: &str) -> u64 {
        self.stock
            .get(port)
            .and_then(|market| market.get(account))
            .and_then(|inventory| inventory.get(good))
            .copied()
            .unwrap_or_default()
    }

    pub fn lost(&self, good: &str) -> u64 {
        self.loss.get(good).copied().unwrap_or_default()
    }

    /// Reserves cargo at both ports, pays the two suppliers and real service
    /// operators, and escrows both buyers' actual funds, or leaves everything unchanged.
    pub fn book(&mut self, request: Round) -> Result<Quote> {
        let historic = Opening::load()?;
        let quote = self.quote_at(&historic, &request, self.now)?;
        if self.voyages.contains_key(&request.id) {
            return Err(Error::DuplicateVoyage);
        }
        if self
            .voyages
            .values()
            .any(|v| v.round.vessel == request.vessel && !v.settled.contains(&Leg::Backhaul))
        {
            return Err(Error::VesselBusy);
        }
        if quote.margin <= 0 {
            return Err(Error::NonPositiveMargin);
        }
        let mut draft = self.clone();
        let vessel = draft.vessels[&request.vessel].clone();
        // Separate backing is checked before any receipts or seller credits.
        if draft.cash[&vessel.owner] < add(quote.outbound.cost()?, quote.backhaul.cost()?)? {
            return Err(Error::Funds);
        }
        let legs = [
            (&quote.outbound, &request.outbound),
            (&quote.backhaul, &request.backhaul),
        ];
        for (_, orders) in legs {
            for order in orders {
                draft.debit(
                    &order.buyer,
                    mul(
                        order.units - order.forecast_lost_units,
                        order.delivered_price,
                    )?,
                )?;
            }
        }
        for (plan, orders) in legs {
            for order in orders {
                let stock = draft
                    .stock
                    .get_mut(&plan.from)
                    .and_then(|market| market.get_mut(&order.seller))
                    .and_then(|inventory| inventory.get_mut(&order.good))
                    .ok_or(Error::Stock)?;
                *stock = stock.checked_sub(order.units).ok_or(Error::Stock)?;
                draft.transfer(
                    &vessel.owner,
                    &order.seller,
                    mul(order.units, order.purchase_price)?,
                )?;
            }
            let load_operator = draft.ports[&plan.from].operator.clone();
            let unload_operator = draft.ports[&plan.to].operator.clone();
            draft.transfer(&vessel.owner, &load_operator, plan.load_fee)?;
            draft.transfer(&vessel.owner, &unload_operator, plan.unload_fee)?;
            draft.transfer(&vessel.owner, &vessel.operating_payee, plan.operating_fee)?;
        }
        draft.voyages.insert(
            request.id.clone(),
            Voyage {
                round: request,
                quote: quote.clone(),
                settled: BTreeSet::new(),
            },
        );
        draft.check_settlement_headroom()?;
        if draft.totals() != draft.anchor {
            return Err(Error::Conservation);
        }
        *self = draft;
        Ok(quote)
    }

    /// An economic estimate, not a reservation or a bank authorization.
    pub fn quote(&self, request: &Round) -> Result<Quote> {
        self.quote_at(&Opening::load()?, request, self.now)
    }

    fn quote_at(&self, historic: &Opening, r: &Round, now: u64) -> Result<Quote> {
        if r.id.trim().is_empty() {
            return Err(Error::InvalidTerms);
        }
        let v = self.vessels.get(&r.vessel).ok_or(Error::UnknownVessel)?;
        let route = historic.route(&v.home, &r.destination)?;
        let mut ports = route.ports;
        let out = self.plan_leg(historic, v, &r.outbound, &ports, route.decikm, now)?;
        ports.reverse();
        let back = self.plan_leg(
            historic,
            v,
            &r.backhaul,
            &ports,
            route.decikm,
            add(out.arrive_at, v.turnaround_minutes)?,
        )?;
        Ok(Quote {
            margin: out.margin + back.margin,
            outbound: out,
            backhaul: back,
        })
    }

    fn plan_leg(
        &self,
        historic: &Opening,
        v: &Vessel,
        orders: &[Order],
        path: &[String],
        decikm: u64,
        depart_at: u64,
    ) -> Result<LegPlan> {
        if orders.is_empty() {
            return Err(Error::EmptyLeg);
        }
        let from = path.first().ok_or(Error::NoRoute)?;
        let to = path.last().ok_or(Error::NoRoute)?;
        let load = self.ports.get(from).ok_or(Error::UnknownPort)?;
        let unload = self.ports.get(to).ok_or(Error::UnknownPort)?;
        if load.operator == v.owner || unload.operator == v.owner {
            return Err(Error::InvalidTerms);
        }
        let (mut slots, mut delivered_slots, mut goods_cost, mut proceeds) = (0, 0, 0, 0);
        for o in orders {
            if !historic.is_cargo(&o.good) {
                return Err(Error::InvalidCargo);
            }
            if o.units == 0
                || o.slots_per_unit == 0
                || o.forecast_lost_units >= o.units
                || o.purchase_price == 0
                || o.delivered_price == 0
                || o.seller == o.buyer
                || o.seller == v.owner
                || o.buyer == v.owner
            {
                return Err(Error::InvalidTerms);
            }
            if !self.cash.contains_key(&o.seller) || !self.cash.contains_key(&o.buyer) {
                return Err(Error::UnknownAccount);
            }
            let delivered = o.units - o.forecast_lost_units;
            slots = add(slots, mul(o.units, o.slots_per_unit)?)?;
            delivered_slots = add(delivered_slots, mul(delivered, o.slots_per_unit)?)?;
            goods_cost = add(goods_cost, mul(o.units, o.purchase_price)?)?;
            proceeds = add(proceeds, mul(delivered, o.delivered_price)?)?;
        }
        if slots > v.slots {
            return Err(Error::Capacity);
        }
        let sailing_minutes = mul(decikm, 60)?.div_ceil(v.decikm_per_hour);
        let mut handling = add(load.handling_minutes, unload.handling_minutes)?;
        // Intermediate recorded calls only add dwell when the adapter provided local terms.
        for call in &path[1..path.len() - 1] {
            if let Some(port) = self.ports.get(call) {
                handling = add(handling, port.handling_minutes)?;
            }
        }
        let mut plan = LegPlan {
            from: from.clone(),
            to: to.clone(),
            ports: path.to_vec(),
            decikm,
            slots,
            depart_at,
            arrive_at: add(depart_at, add(sailing_minutes, handling)?)?,
            goods_cost,
            load_fee: mul(load.fee_per_slot, slots)?,
            unload_fee: mul(unload.fee_per_slot, delivered_slots)?,
            operating_fee: mul(v.cost_per_sailing_hour, sailing_minutes.div_ceil(60))?,
            proceeds,
            margin: 0,
        };
        plan.margin = i128::from(proceeds) - i128::from(plan.cost()?);
        Ok(plan)
    }

    /// Settle all due port calls exactly once, in timestamp / voyage ID / leg order.
    /// Repeating a same-minute advance after saving or loading returns no duplicate receipts.
    pub fn advance_to(&mut self, now: u64) -> Result<Vec<Receipt>> {
        if now < self.now {
            return Err(Error::ClockReversal);
        }
        let mut draft = self.clone();
        let mut queue = BTreeSet::new();
        for (id, voyage) in &draft.voyages {
            for leg in [Leg::Outbound, Leg::Backhaul] {
                let (plan, _) = voyage.leg(leg);
                if plan.arrive_at <= now && !voyage.settled.contains(&leg) {
                    queue.insert((plan.arrive_at, id.clone(), leg));
                }
            }
        }
        let mut receipts = Vec::new();
        for (at, id, leg) in queue {
            let v = &draft.voyages[&id];
            let (plan, orders) = v.leg(leg);
            let (destination, proceeds, orders) = (plan.to.clone(), plan.proceeds, orders.to_vec());
            let owner = draft.vessels[&v.round.vessel].owner.clone();
            let mut receipt = Receipt {
                voyage: id.clone(),
                leg,
                at,
                proceeds,
                delivered: BTreeMap::new(),
                lost: BTreeMap::new(),
            };
            for order in orders {
                let delivered = order.units - order.forecast_lost_units;
                let inventory = draft
                    .stock
                    .entry(destination.clone())
                    .or_default()
                    .entry(order.buyer)
                    .or_default();
                accumulate(inventory, &order.good, delivered)?;
                accumulate(&mut draft.loss, &order.good, order.forecast_lost_units)?;
                accumulate(&mut receipt.delivered, &order.good, delivered)?;
                accumulate(&mut receipt.lost, &order.good, order.forecast_lost_units)?;
            }
            draft.credit(&owner, proceeds)?;
            draft
                .voyages
                .get_mut(&id)
                .ok_or(Error::Conservation)?
                .settled
                .insert(leg);
            receipts.push(receipt);
        }
        draft.now = now;
        if draft.totals() != draft.anchor {
            return Err(Error::Conservation);
        }
        *self = draft;
        Ok(receipts)
    }

    pub fn totals(&self) -> Totals {
        let mut ledger = Totals {
            money: self.cash.values().map(|v| u128::from(*v)).sum(),
            goods: BTreeMap::new(),
        };
        for market in self.stock.values() {
            for inventory in market.values() {
                for (good, quantity) in inventory {
                    track(&mut ledger.goods, good, *quantity);
                }
            }
        }
        for (good, quantity) in &self.loss {
            track(&mut ledger.goods, good, *quantity);
        }
        for voyage in self.voyages.values() {
            for leg in [Leg::Outbound, Leg::Backhaul] {
                if !voyage.settled.contains(&leg) {
                    let (plan, orders) = voyage.leg(leg);
                    ledger.money += u128::from(plan.proceeds);
                    for order in orders {
                        track(&mut ledger.goods, &order.good, order.units);
                    }
                }
            }
        }
        ledger
    }

    pub fn save(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(self).map_err(|_| Error::InvalidSave)
    }

    pub fn restore(bytes: &[u8]) -> Result<Self> {
        let state: Self = serde_json::from_slice(bytes).map_err(|_| Error::InvalidSave)?;
        state.validate(&Opening::load()?)?;
        if state.save()? != bytes {
            return Err(Error::InvalidSave);
        }
        Ok(state)
    }

    fn validate(&self, historic: &Opening) -> Result<()> {
        if self.version != 1 || self.cash.keys().any(|id| id.trim().is_empty()) {
            return Err(Error::InvalidSave);
        }
        for (id, port) in &self.ports {
            if !historic.is_port(id)
                || !self.cash.contains_key(&port.operator)
                || port.fee_per_slot == 0
                || port.handling_minutes == 0
            {
                return Err(Error::InvalidTerms);
            }
        }
        for (id, v) in &self.vessels {
            if id.trim().is_empty()
                || !self.ports.contains_key(&v.home)
                || !self.cash.contains_key(&v.owner)
                || !self.cash.contains_key(&v.operating_payee)
                || v.owner == v.operating_payee
                || v.slots == 0
                || v.decikm_per_hour == 0
                || v.cost_per_sailing_hour == 0
                || v.turnaround_minutes == 0
            {
                return Err(Error::InvalidTerms);
            }
        }
        for (port, market) in &self.stock {
            if !self.ports.contains_key(port) {
                return Err(Error::UnknownPort);
            }
            for (account, holdings) in market {
                if !self.cash.contains_key(account) {
                    return Err(Error::UnknownAccount);
                }
                if holdings.keys().any(|good| !historic.is_cargo(good)) {
                    return Err(Error::InvalidCargo);
                }
            }
        }
        if self.loss.keys().any(|good| !historic.is_cargo(good)) {
            return Err(Error::InvalidCargo);
        }
        let mut periods = BTreeSet::new();
        for (id, v) in &self.voyages {
            let start = v.quote.outbound.depart_at;
            let end = v.quote.backhaul.arrive_at;
            if id != &v.round.id
                || start > self.now
                || v.quote.margin <= 0
                || v.quote != self.quote_at(historic, &v.round, start)?
            {
                return Err(Error::InvalidSave);
            }
            for leg in [Leg::Outbound, Leg::Backhaul] {
                if v.settled.contains(&leg) != (v.leg(leg).0.arrive_at <= self.now) {
                    return Err(Error::InvalidSave);
                }
            }
            periods.insert((&v.round.vessel, start, end, id));
        }
        let mut last = BTreeMap::new();
        for (ship, start, end, _) in periods {
            if last
                .insert(ship, end)
                .is_some_and(|previous| start < previous)
            {
                return Err(Error::InvalidSave);
            }
        }
        if self.totals() != self.anchor {
            return Err(Error::Conservation);
        }
        self.check_settlement_headroom()
    }

    // Bookings may not leave outstanding reservations impossible to settle, even if
    // a destination account near the integer ceiling has enough money to buy.
    fn check_settlement_headroom(&self) -> Result<()> {
        let mut cash = BTreeMap::new();
        let mut stock = BTreeMap::new();
        let mut loss = BTreeMap::new();
        for v in self.voyages.values() {
            for leg in [Leg::Outbound, Leg::Backhaul] {
                if v.settled.contains(&leg) {
                    continue;
                }
                let (plan, orders) = v.leg(leg);
                let owner = &self.vessels[&v.round.vessel].owner;
                let balance = cash.entry(owner).or_insert(self.cash[owner]);
                *balance = add(*balance, plan.proceeds)?;
                for o in orders {
                    let quantity = stock
                        .entry((&plan.to, &o.buyer, &o.good))
                        .or_insert_with(|| self.stock(&plan.to, &o.buyer, &o.good));
                    *quantity = add(*quantity, o.units - o.forecast_lost_units)?;
                    let destroyed = loss.entry(&o.good).or_insert_with(|| self.lost(&o.good));
                    *destroyed = add(*destroyed, o.forecast_lost_units)?;
                }
            }
        }
        Ok(())
    }

    fn debit(&mut self, who: &str, amount: u64) -> Result<()> {
        let balance = self.cash.get_mut(who).ok_or(Error::UnknownAccount)?;
        *balance = balance.checked_sub(amount).ok_or(Error::Funds)?;
        Ok(())
    }

    fn credit(&mut self, who: &str, amount: u64) -> Result<()> {
        let balance = self.cash.get_mut(who).ok_or(Error::UnknownAccount)?;
        *balance = add(*balance, amount)?;
        Ok(())
    }

    fn transfer(&mut self, from: &str, to: &str, amount: u64) -> Result<()> {
        self.debit(from, amount)?;
        self.credit(to, amount)
    }
}

#[cfg(test)]
mod tests;

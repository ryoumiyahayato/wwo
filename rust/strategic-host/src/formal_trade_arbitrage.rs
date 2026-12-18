//! Daily spot consignments between registered merchants. The receiving merchant
//! contracts the line haul at the network tariff, independently of the market bid.
use super::{FreightLot, FreightState, InitialWorld, Ledger, Plan, TradePolicy, Traffic, TRANSPORT_ACCOUNT};
use crate::{
    formal_bootstrap::market_party::{BackgroundPool, MarketFirm, OrgId},
    formal_ledger::PaymentLeg,
    formal_macro::{RetailQuote, PRICE_SCALE},
    formal_save::invalid,
};
use std::{collections::BTreeMap, io};

const CLEARING: &str = "scenario:livelihood_r1";

struct Merchant {
    party: MarketFirm,
    place: String,
    station: String,
    goods: Vec<String>,
}

struct Order {
    merchant: OrgId,
    good: String,
    quantity: i64,
    terms: Consignment,
    ask: RetailQuote,
    plan: Plan,
    profit: i64,
    funding: Funding,
}

impl Order {
    fn better_destination(&self, other: &Self) -> bool {
        // Compare expected proceeds after freight, duty and spoilage. Add
        // back the origin invoice before dividing to avoid lot rounding bias.
        let net = |o: &Self| i128::from(o.profit) + i128::from(o.ask.amount_centimes);
        (net(self) * i128::from(other.quantity)).cmp(&(net(other) * i128::from(self.quantity)))
            .then(self.profit.cmp(&other.profit)).is_gt()
    }
}

struct Funding {
    supplier: BackgroundPool,
    customer: BackgroundPool,
    capital: i64,
    restock: i64,
    posted: i64,
}

#[derive(Clone, Copy, Default)]
struct Room {
    posted: i64,
    restock: i64,
    opening: i64,
}

type Needs = BTreeMap<String, BTreeMap<String, i64>>;

/// Split the initial posted clearing balance between real centers, then
/// between their named business requests. A center's spent or unawarded
/// amount never backs a sibling during this auction.
fn clearing_grants(
    day: i64, cash: i64, requests: &Needs, center_cash: impl Fn(&str) -> i64,
) -> BTreeMap<String, i64> {
    use crate::formal_ledger::split_budget;
    let caps = requests.iter().map(|(center, rows)| {
        let need = rows.values().fold(0_i64, |sum, &n| sum.saturating_add(n));
        (center.clone(), center_cash(center).min(need))
    }).collect();
    split_budget(cash, &caps, day).into_iter()
        .flat_map(|(center, cash)| split_budget(cash, &requests[&center], day))
        .collect()
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Consignment {
    pub(super) ticks: i64,
    pub(super) bid: i64,
    /// The signed dispatch assessment. None is an older, unreserved lot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) duties: Option<Vec<(String, i64)>>,
}

impl FreightLot {
    pub(super) fn arbitrage_hold(&self) -> Option<(String, i64)> {
        let order = self.arbitrage.as_ref()?;
        if self.dispatches.len() != 1 { return None; }
        if order.duties.is_some() {
            matches!(self.state, FreightState::InTransit { .. } | FreightState::Delivered { .. })
                .then(|| (Ledger::destination_order_key(&format!("freight-lot:{}", self.id)), order.bid))
        } else {
            matches!(self.state, FreightState::InTransit { .. })
                .then(|| (format!("arbitrage:{}", self.id), order.bid))
        }
    }

    pub(super) fn auto_sale_pending(&self) -> bool {
        self.arbitrage.is_some()
            && self.dispatches.len() == 1
            && matches!(self.state, FreightState::Delivered { .. })
    }
}

impl Consignment {
    pub(super) fn duty_total(&self) -> io::Result<i64> {
        let Some(dues) = &self.duties else { return Ok(0) };
        if dues.windows(2).any(|w| w[0].0 >= w[1].0) {
            return Err(invalid("duplicate or unordered consignment customs beneficiaries"));
        }
        dues.iter().try_fold(0_i64, |sum, (government, amount)| {
            (!government.is_empty() && *amount > 0).then_some(())
                .and_then(|()| sum.checked_add(*amount).filter(|n| *n <= self.bid))
                .ok_or_else(|| invalid("invalid consignment duty assessment"))
        })
    }

    pub(super) fn invoice(&self, lot: &FreightLot, payer: &str, ledger: &Ledger) -> io::Result<i128> {
        self.duty_total()?;
        let ticks = self.ticks;
        if !(1..=super::MAX_AMOUNT).contains(&self.bid)
            || ticks < PRICE_SCALE
            || (i128::from(ticks) + i128::from(PRICE_SCALE / 2)) / i128::from(PRICE_SCALE)
                != i128::from(lot.purchase_unit_price)
            || !ledger.has_payment_batch(&lot.purchase_reference())
            || lot
                .dispatches
                .first()
                .and_then(|leg| leg.carrier_account_id.as_deref())
                .is_none_or(|id| id == payer)
        {
            return Err(invalid("自动采购的成交价、付款批次或承运人无效。"));
        }
        let scale = 1000 * i128::from(PRICE_SCALE);
        Ok((i128::from(lot.quantity_milli) * i128::from(ticks) + scale - 1) / scale)
    }
}

// The catalogue quotes daily spoilage in basis points. Prorate it over the
// actual schedule, including waits. This is an expected cost, not a second
// inventory write or a payment to an invented loss account.
fn expected_loss(good: &str, value: i64, plan: &Plan) -> Option<i64> {
    #[derive(serde::Deserialize)]
    struct Catalogue {
        commodities: Vec<Commodity>,
    }
    #[derive(serde::Deserialize)]
    struct Commodity {
        commodity_id: String,
        spoilage_bp_per_day: u32,
    }
    static RATES: std::sync::LazyLock<BTreeMap<String, u32>> = std::sync::LazyLock::new(|| {
        let catalogue: Catalogue =
            serde_json::from_slice(include_bytes!("../../../data/alpha/commodity_market_1900.json"))
                .expect("validated commodity catalogue");
        catalogue.commodities.into_iter().map(|row| (row.commodity_id, row.spoilage_bp_per_day)).collect()
    });
    let scale = i128::from(crate::formal_clock::MINUTES_PER_DAY) * 10_000;
    let minutes = i128::from(plan.arrival_minute() - plan.departure_minute());
    let fraction = (minutes * i128::from(*RATES.get(good)?)).min(scale);
    Some(((i128::from(value) * fraction + scale - 1) / scale) as i64)
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn bulk_carriers(&self) -> BTreeMap<String, String> {
        self.freight_merchants().into_iter().map(|m| (m.station, m.party.account)).collect()
    }

    fn freight_merchants(&self) -> Vec<Merchant> {
        #[cfg(test)] let _dt_45=crate::diag_timer::scope(45,(0) as usize);
        self.organizations()
            .filter(|org| org.is_merchant() && self.counter_open(&org.id))
            .filter_map(|org| {
                let manager = org.principal()?;
                if self.current_place(manager)? != org.place
                    || !self.organization_can_manage(&org.id, manager)
                    || !self.transport.has_cargo_service(&org.place)
                {
                    return None;
                }
                let party = self.market_firm(&self.market_org_id(&org.id).ok()?).ok()?;
                if !self.ledger.is_carrier_account(&party.account) { return None; }
                let station = self.transport.network().routing_node(&org.place)?;
                Some(Merchant {
                    party,
                    place: org.place.clone(),
                    station: station.into(),
                    goods: org.goods.clone(),
                })
            })
            .collect()
    }

    // A speculative sale may spend posted cash, never convert a wholesale
    // reserve into newly issued money or draw on receipts owed to producers.
    fn spot_cash(&self, unit: &str) -> i64 {
        let market = &self.macro_economy.markets()[unit];
        (self.macro_economy.trade_budget(unit, &self.ledger) - market.convertible()).max(0)
    }

    // Producer receipts cleared by begin_settlement are already in the
    // ledger. The local till is the corresponding spending limit, not a
    // second source of cash. Never spend unpaid receipts or convert gold.
    fn producer_float(&self, center: &str) -> i64 {
        // The first day's wholesale trades clear at the next day boundary.
        if self.clock.current_day() < 2 {
            return 0;
        }
        let local = &self.macro_economy.local[center];
        let clearing = self.ledger.default_account(CLEARING).map_or(0, |a| a.available);
        clearing.min(local.producer_cash.floor() as i64)
    }

    fn fund_consignment(&mut self, owner: &Merchant, funding: Funding, buyer: &str, id: u64) -> io::Result<()> {
        let Funding { supplier, customer, capital, restock, .. } = funding;
        if capital == 0 && restock == 0 {
            return Ok(());
        }
        let payer = self.ledger.default_account(CLEARING)
            .ok_or_else(|| invalid("missing producer clearing account"))?
            .account_id.to_owned();
        let capital_id = format!("merchant-opening:{}", owner.party.firm);
        let funding_id = format!("arbitrage-funding:{id}");
        let mut legs = Vec::with_capacity(2);
        if capital > 0 {
            legs.push(PaymentLeg {
                id: &capital_id, from: &payer, to: &owner.party.account, amount: capital,
                kind: "employer_reserve", reference: &supplier.stock,
            });
        }
        if restock > 0 {
            legs.push(PaymentLeg {
                id: &funding_id, from: &payer, to: buyer, amount: restock,
                kind: "producer_receipts", reference: &customer.stock,
            });
        }
        // The ledger disallows spending the credits in the same batch.
        // Both allocations post together before the market hold and purchase.
        self.ledger.batch_payment(&funding_id, &legs, self.clock.snapshot().total_minutes, &BTreeMap::new())?;
        self.macro_economy.local.get_mut(&supplier.stock).unwrap().producer_cash -= capital as f64;
        self.macro_economy.local.get_mut(&customer.stock).unwrap().producer_cash -= restock as f64;
        Ok(())
    }

    pub(super) fn try_arbitrage_sale(&mut self, id: u64, policy: &TradePolicy) -> io::Result<()> {
        let lot = &self.freight.lots[&id];
        let Ok((price, amount)) = self.lot_sale_quote(lot, policy) else { return Ok(()) };
        if lot.arbitrage.as_ref().is_some_and(|order| order.duties.is_some()) {
            // The quote is already capped by this order's signed hold.
            return self.settle_lot_sale(id, price, amount).map(|_| ());
        }
        let unit = self.market_unit_at(lot.delivery()?).expect("quoted market");
        let cash = self.spot_cash(unit);
        let floor = lot.arbitrage.as_ref().map_or(amount, |order| order.bid);
        if cash >= amount.min(floor) {
            self.settle_lot_sale(id, price, amount.min(cash))?;
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn add_arbitrage_inbound(&self, incoming: &mut BTreeMap<(String, String), f64>, cutoff: i64) {
        for &id in self.freight.moving.values().chain(&self.freight.awaiting_bid) {
            let lot = &self.freight.lots[&id];
            if lot.arbitrage.is_none() {
                continue;
            }
            let dispatch = lot.dispatches.last().expect("consigned lot");
            if self.transport.plan(dispatch.reservation_id).is_some_and(|p| p.arrival_minute() > cutoff) { continue; }
            let to = &dispatch.to;
            if let Some(unit) = self.market_unit_at(to) {
                *incoming.entry((self.stock_center(unit, to), lot.good.clone())).or_default() +=
                    lot.quantity_milli as f64 / 1000.;
            }
        }
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn settle_trade_arbitrage(&mut self) -> io::Result<()> {
        self.settle_arbitrage_with(self.inbound_book())
    }

    pub(in crate::formal_bootstrap) fn settle_arbitrage_with(&mut self,
        mut book: crate::formal_bootstrap::bulk_trade::InboundBook) -> io::Result<()> {
        #[cfg(test)] let _dt_42=crate::diag_timer::scope(42,(0) as usize);
        let policy = self.trade_policy();
        let pending = self.freight.awaiting_bid.len();
        for id in self.freight.awaiting_bid.clone() {
            self.try_arbitrage_sale(id, &policy)?;
        }
        let merchants = self.freight_merchants();
        if merchants.len() < 2 {
            return Ok(());
        }
        if self.freight.awaiting_bid.len() != pending { book = self.inbound_book(); }
        let mut incoming = book.all;
        let mut soon = book.soon;
        if !*crate::diag_ab::QUOTA {
        // One best executable order per shop per day. Quotes and funds are
        // checked again for each shop after earlier reservations have posted.
        for owner in &merchants {
            // Match the best destination per commodity before choosing how to deploy this shop's cash.
            let mut cash = self.ledger.default_account(&owner.party.firm).unwrap().available;
            if self.work_opening.unfunded_regional_shop(&owner.party.firm, &self.ledger) {
                let Some(unit) = self.market_unit_at(&owner.place) else { continue };
                cash = self.producer_float(&self.stock_center(unit, &owner.place));
            }
            if cash <= 1 {
                continue;
            }
            let mut best: Option<Order> = None;
            for good in &owner.goods {
                let mut destination: Option<Order> = None;
                for carrier in &merchants {
                    if owner.station == carrier.station || owner.party.org == carrier.party.org || owner.party.account == carrier.party.account { continue; }
                    if let Some(order) = (if *crate::diag_ab::DUTY { self.arbitrage_offer_with_room(owner, carrier, good, cash, &policy, &incoming, &soon, None) } else { self.ab_old_offer(owner,carrier,good,cash,&policy,&incoming,&soon) }) {
                        if destination.as_ref().is_none_or(|b| order.better_destination(b)) {
                            destination = Some(order);
                        }
                    }
                }
                if let Some(order) = destination {
                    if best.as_ref().is_none_or(|b| order.profit > b.profit) { best = Some(order); }
                }
            }
            if let Some(order) = best {
                let center = order.funding.customer.stock.clone();
                if order.plan.arrival_minute() <= self.spot_cutoff() {
                    *soon.entry((center.clone(), order.good.clone())).or_default() += order.quantity as f64 / 1000.;
                }
                *incoming.entry((center, order.good.clone())).or_default() += order.quantity as f64 / 1000.;
                if *crate::diag_ab::DUTY { assert!(self.book_arbitrage(owner, order)?); }else{self.ab_old_book(owner,order)?;}
            }
        }
        return Ok(());
        }
        // Plan a single candidate per shop against one opening snapshot.
        // No receipt that these orders generate is visible to the allocator.
        let mut proposed = Vec::new();
        for (shop, owner) in merchants.iter().enumerate() {
            // Match the best destination per commodity before choosing how to deploy this shop's cash.
            let mut cash = self.ledger.default_account(&owner.party.firm).unwrap().available;
            if self.work_opening.unfunded_regional_shop(&owner.party.firm, &self.ledger) {
                let Some(unit) = self.market_unit_at(&owner.place) else { continue };
                cash = self.producer_float(&self.stock_center(unit, &owner.place));
            }
            if cash <= 1 {
                continue;
            }
            let mut best: Option<(usize, Order)> = None;
            for good in &owner.goods {
                let mut destination: Option<(usize, Order)> = None;
                for (desk, carrier) in merchants.iter().enumerate() {
                    if owner.station == carrier.station || owner.party.org == carrier.party.org || owner.party.account == carrier.party.account { continue; }
                    if let Some(order) = self.arbitrage_offer_with_room(owner, carrier, good, cash, &policy, &incoming, &soon, None) {
                        if destination.as_ref().is_none_or(|(_, b)| order.better_destination(b)) {
                            destination = Some((desk, order));
                        }
                    }
                }
                if let Some((desk, order)) = destination {
                    if best.as_ref().is_none_or(|(_, b)| order.profit > b.profit) { best = Some((desk, order)); }
                }
            }
            if let Some((desk, order)) = best { proposed.push((shop, desk, order)); }
        }
        let day = self.clock.current_day();
        #[cfg(test)] let _dt_59=crate::diag_timer::scope(59,(proposed.len()) as usize);
        let mut wallets = Needs::new();
        let mut clearing = Needs::new();
        let key = |shop: usize, order: &Order| {
            format!("{}:{}:{}", order.funding.customer.stock, order.good, merchants[shop].party.firm)
        };
        for (shop, _, order) in &proposed {
            let name = key(*shop, order);
            let bill = order.terms.bid + order.terms.duty_total()?;
            wallets.entry(order.funding.customer.unit.clone()).or_default().insert(name.clone(), bill);
            if order.funding.capital > 0 {
                clearing.entry(order.funding.supplier.stock.clone()).or_default()
                    .insert(format!("opening:{name}"), order.funding.capital);
            }
        }
        let posted = wallets.iter().flat_map(|(unit, requests)| {
            crate::formal_ledger::split_budget(self.spot_cash(unit), requests, day)
        }).collect::<BTreeMap<_, _>>();
        for (shop, _, order) in &proposed {
            let target = &order.funding.customer;
            let name = key(*shop, order);
            let bill = order.terms.bid + order.terms.duty_total()?;
            let restock = bill - posted.get(&name).copied().unwrap_or(0);
            if restock > 0 && self.macro_economy.spot_cash_shortfall(&target.unit, &self.ledger) == 0 {
                clearing.entry(target.stock.clone()).or_default().insert(format!("restock:{name}"), restock);
            }
        }
        let funds = self.ledger.default_account(CLEARING).map_or(0, |account| account.available);
        let cleared = clearing_grants(day, funds, &clearing, |center| self.producer_float(center));
        #[cfg(test)] drop(_dt_59);
        for (shop, desk, proposed) in proposed {
            let name = key(shop, &proposed);
            let room = Room {
                posted: posted.get(&name).copied().unwrap_or(0),
                opening: cleared.get(&format!("opening:{name}")).copied().unwrap_or(0),
                restock: cleared.get(&format!("restock:{name}")).copied().unwrap_or(0),
            };
            let owner = &merchants[shop];
            let account = self.ledger.default_account(&owner.party.firm).expect("merchant account");
            let cash = if proposed.funding.capital > 0 { room.opening.min(self.producer_float(&proposed.funding.supplier.stock)) }
                else { account.available };
            if cash <= 1 || room.posted + room.restock == 0 { continue; }
            // Stock, deadlines, reservations and protected cash can only
            // tighten this grant; never replace it with a sibling's share.
            let Some(order) = self.arbitrage_offer_with_room(owner, &merchants[desk], &proposed.good, cash,
                &policy, &incoming, &soon, Some(room)) else { continue };
            let center = order.funding.customer.stock.clone();
            let arrives_soon = order.plan.arrival_minute() <= self.spot_cutoff();
            let name = order.good.clone();
            let quantity = order.quantity as f64 / 1000.;
            if self.book_arbitrage(owner, order)? {
                if arrives_soon { *soon.entry((center.clone(), name.clone())).or_default() += quantity; }
                *incoming.entry((center, name)).or_default() += quantity;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn arbitrage_offer(
        &mut self, owner: &Merchant, carrier: &Merchant, good: &str, cash: i64,
        policy: &TradePolicy, incoming: &BTreeMap<(String, String), f64>, soon: &BTreeMap<(String, String), f64>,
    ) -> Option<Order> {
        #[cfg(test)] let _dt_43=crate::diag_timer::scope(43,(0) as usize);
        self.arbitrage_offer_with_room(owner, carrier, good, cash, policy, incoming, soon, None)
    }

    fn arbitrage_offer_with_room(
        &mut self,
        owner: &Merchant,
        carrier: &Merchant,
        good: &str,
        cash: i64,
        policy: &TradePolicy,
        incoming: &BTreeMap<(String, String), f64>,
        soon: &BTreeMap<(String, String), f64>,
        room: Option<Room>,
    ) -> Option<Order> {
        #[cfg(test)] let _dt_43=crate::diag_timer::scope(43,(0) as usize);
        let to = &carrier.station;
        let modes = policy.modes(&owner.station, to, None)?;
        let source = self.market_unit_at(&owner.place)?.to_owned();
        let target = self.market_unit_at(to)?.to_owned();
        let from_stock = self.stock_center(&source, &owner.place);
        let to_stock = self.stock_center(&target, to);
        if from_stock == to_stock {
            return None;
        }
        let (mass, days, liquidity) = self.macro_economy.freight_terms(good)?;
        let sale = self.local_market_quote(&target, &to_stock, good).ok()?;
        let buy = self.local_market_quote(&source, &from_stock, good).ok()?;
        let demand = |center: &str, opening: f64| {
            if self.macro_economy.last_settlement_hour() == 0 { opening }
            else { self.macro_economy.local[center].funded_daily_orders(good) }
        };
        let key = (to_stock.clone(), good.into());
        let daily = demand(&to_stock, sale.demand_units_per_day);
        let target_units = days * daily - sale.allocated_stock_units;
        let total = incoming.get(&key).copied().unwrap_or_default();
        let need = crate::formal_bootstrap::bulk_trade::uncovered(target_units,
            crate::formal_macro::SPOT_DAYS * daily - sale.allocated_stock_units,
            total, soon.get(&key).copied().unwrap_or_default());
        let daily = demand(&from_stock, buy.demand_units_per_day);
        let mut supply = buy.allocated_stock_units - crate::formal_macro::SPOT_DAYS * daily;
        if need <= 0. || supply <= 0. {
            return None;
        }
        // A consignment buys physical surplus from the same pool as bulk
        // orders. Never discount the local reserve or future production.
        let stock = self.macro_economy.local[&from_stock].goods[good];
        let mut price = buy.unit_centimes;
        if self.macro_economy.last_settlement_hour() > 0 {
            let reserve = crate::formal_bootstrap::bulk_trade::export_reserve(daily, buy.production_units_per_day, days);
            let surplus = (buy.allocated_stock_units - reserve).min(liquidity);
            let posted = stock.price_ticks_at(price) as f64 / PRICE_SCALE as f64;
            let ask = self.macro_economy.surplus_input_ask(&from_stock, good, posted, surplus);
            // Keep the posted fractional tick in the quote, invoice and
            // stock debit. Round the discount down to respect the cost floor.
            let discount = (posted - ask).floor() as i64;
            if discount > 0 {
                price -= discount;
                supply = surplus;
            }
        }
        let ticks = stock.ask_ticks_at(price);
        let bid_ticks = self.macro_economy.local[&to_stock].goods[good].price_ticks_at(sale.unit_centimes);
        if ticks >= bid_ticks {
            return None;
        }
        // Only the opening allocation can give a zero-balance owner a
        // positive quote limit. Eligibility is checked once per merchant.
        let seed = self.ledger.default_account(&owner.party.firm)?.cash == 0;
        let spot = self.spot_cash(&target);
        let posted = room.map_or(spot, |cap| spot.min(cap.posted));
        let own = if self.macro_economy.spot_cash_shortfall(&target, &self.ledger) > 0 { 0 } else { self.producer_float(&to_stock) };
        let restock_limit = room.map_or(own, |cap| own.min(cap.restock));
        let budget = posted.saturating_add(restock_limit).min(super::MAX_AMOUNT);
        if budget <= 0 {
            return None;
        }
        let now = self.clock.snapshot().total_minutes;
        let sample = self
            .transport
            .quote_service_from_origin(&owner.place, to, &owner.place, modes, 1, now, Traffic::PlayerFreight)
            .ok()?;
        if sample.fare_centimes() >= cash {
            return None;
        }
        let ceiling = sample
            .route()
            .legs
            .iter()
            .map(|leg| {
                self.transport
                    .service_capacity(&leg.segment_id, &leg.from)
                    .map_or(0, |c| c.cargo_limit.min(c.line_limit))
            })
            .min()?;
        // Underwrite at most one freight slot on a shop's first order.
        let ceiling = if seed { ceiling.min(1) } else { ceiling };
        let affordable =
            mass.affordable_units(ceiling, ticks as f64 / PRICE_SCALE as f64, sample.fare_centimes(), cash);
        let need = if sample.arrival_minute() <= self.spot_cutoff() { need } else { target_units - total };
        if need <= 0. { return None; }
        let units = affordable
            .min(need)
            .min(supply)
            .min(liquidity)
            .min(budget as f64 * PRICE_SCALE as f64 / bid_ticks as f64);
        let mut quantity = (units * 1000.).floor() as i64;
        // The fitting quantity must fund both obligations, not merely the
        // quote. Rounding is per customs beneficiary, on the exact invoice.
        #[cfg(test)] let _dt_60=crate::diag_timer::scope(60,(0) as usize);
        let quote = |milli: i64| {
            let bid = self.freight_bid_at(&target, &to_stock, good, milli).ok()?;
            let dues = self.import_duties(&source, &target, Some((&owner.place, to)), bid.amount_centimes);
            let duty = dues.iter().map(|(_, fee)| *fee).sum::<i64>();
            (bid.amount_centimes.checked_add(if *crate::diag_ab::DUTY {duty} else {0})? <= budget).then_some((bid, dues, duty))
        };
        if quote(quantity).is_none() {
            let (mut low, mut high) = (0, quantity);
            while low < high {
                let mid = low + (high - low + 1) / 2;
                if quote(mid).is_some() { low = mid; } else { high = mid - 1; }
            }
            quantity = low;
        }
        let (bid, dues, duty) = quote(quantity)?;
        #[cfg(test)] drop(_dt_60);
        let slots = mass.slots_milli(quantity).ok()?;
        let plan = if slots == 1 {
            sample
        } else {
            self.transport
                .quote_service_from_origin(
                    &owner.place,
                    to,
                    &owner.place,
                    modes,
                    slots,
                    now,
                    Traffic::PlayerFreight,
                )
                .ok()?
        };
        if plan.arrival_minute() > self.spot_cutoff() && quantity as f64 / 1000. > target_units - total { return None; }
        let ask = self.macro_economy.retail_quote(&source, &from_stock, good, quantity, price).ok()?;
        let fare = plan.fare_centimes();
        if fare <= 0 || cash < ask.amount_centimes + fare {
            return None;
        }
        // Both local tills draw on the same posted clearing balance.
        let capital = if seed { ask.amount_centimes + fare } else { 0 };
        let restock = (bid.amount_centimes + (if *crate::diag_ab::DUTY{duty}else{0}) - posted).max(0);
        if capital + restock > self.ledger.default_account(CLEARING)?.available {
            return None;
        }
        let loss = expected_loss(good, bid.amount_centimes, &plan)?;
        let profit = bid.amount_centimes - ask.amount_centimes - fare - duty - loss;
        (profit > 0).then(|| Order {
            merchant: owner.party.org.clone(),
            good: good.into(),
            quantity,
            terms: Consignment { ticks, bid: bid.amount_centimes, duties: Some(if *crate::diag_ab::DUTY{dues}else{Vec::new()}) },
            ask,
            plan: plan.with_carrier_account(&carrier.party.account),
            profit,
            funding: Funding {
                supplier: BackgroundPool { stock: from_stock, unit: source },
                customer: BackgroundPool { stock: to_stock, unit: target },
                capital, restock, posted,
            },
        })
    }

    fn book_arbitrage(&mut self, owner: &Merchant, order: Order) -> io::Result<bool> {
        #[cfg(test)] let _dt_44=crate::diag_timer::scope(44,(0) as usize);
        let target = self.market_unit_at(&order.plan.route().to).ok_or_else(|| invalid("missing bid market"))?.to_owned();
        if order.merchant != owner.party.org || order.funding.customer.unit != target
            || self.market_unit_at(&owner.place) != Some(order.funding.supplier.unit.as_str()) {
            return Err(invalid("consignment principals changed"));
        }
        let buyer_market = &self.macro_economy.markets()[&target].id;
        let buyer = Ledger::market_account_id(buyer_market);
        self.ledger.ensure_market_seller(buyer_market)?;
        let Order { good, quantity, terms, ask, plan, funding, .. } = order;
        let bid = terms.bid;
        let duty = terms.duty_total()?;
        if self.spot_cash(&target).saturating_add(funding.restock) < bid + duty
            || funding.restock > 0 && self.macro_economy.spot_cash_shortfall(&target, &self.ledger) > 0 {
            return Ok(false);
        }
        let center = funding.customer.stock.clone();
        let authorized = funding.posted + funding.restock;
        let unit = funding.supplier.unit.clone();
        let market = self.macro_economy.markets()[&unit].id.clone();
        let id = self.freight.next_id()?;
        let lot = FreightLot {
            id,
            origin: owner.place.clone(),
            owner: owner.party.firm.clone(),
            good,
            quantity_milli: quantity,
            purchase_unit_price: ask.unit_centimes,
            arbitrage: Some(terms),
            equipment: None,
            purchase_centimes: ask.amount_centimes,
            freight_centimes: 0,
            carrier_account_id: None,
            state: FreightState::Purchased,
            dispatches: Vec::new(),
        };
        let reference = lot.purchase_reference();
        let now = self.clock.snapshot().total_minutes;
        let fare = plan.fare_centimes();
        self.ledger.ensure_market_seller(&market)?;
        let reservation = self.transport.reserve_freight(plan)?;
        if let Err(err) = self.fund_consignment(owner, funding, &buyer, id) {
            self.transport.finish(reservation);
            return Err(err);
        }
        let duty_id = format!("freight-lot:{id}");
        let hold = Ledger::destination_order_key(&duty_id);
        let daily_room = self.spot_cash(&target).min(authorized);
        if let Err(err) = self.ledger.lock_destination_order(&duty_id, &hold, &buyer,
            bid, duty, daily_room, now, &center, &lot.good) {
            self.transport.finish(reservation);
            return Err(err);
        }
        // sell_existing_stock debits inventory only after the entire payment succeeds.
        let purchase =
            self.macro_economy.sell_existing_stock(&unit, &market, ask, lot.purchase_unit_price, |amount| {
                let legs = [
                    PaymentLeg {
                        id: &format!("purchase:{reference}"),
                        from: &owner.party.account,
                        to: &Ledger::market_account_id(&market),
                        amount,
                        kind: "purchase",
                        reference: &reference,
                    },
                    PaymentLeg {
                        id: &format!("transport:fare:{reservation}"),
                        from: &owner.party.account,
                        to: TRANSPORT_ACCOUNT,
                        amount: fare,
                        kind: "transport_fare",
                        reference: &format!("transport:{reservation}"),
                    },
                ];
                self.ledger.batch_payment(&reference, &legs, now, &BTreeMap::new())
            });
        if let Err(err) = purchase {
            self.transport.finish(reservation);
            self.ledger.cancel_destination_order(&duty_id, &hold, &buyer, bid, duty)?;
            return Err(err);
        }
        self.freight.lots.insert(id, lot);
        self.record_dispatch(id, reservation);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder, TreatyKind},
        WorldBootstrap,
    };
    use crate::transport::TransportMode;

    const FROM: &str = "place:london";
    const TO: &str = "place:berlin";
    const SHOP: &str = "organization:opening_london_merchant";
    const OWNER: &str = "firm:opening_london_merchant";
    const CARRIER: &str = "firm:opening_berlin_merchant";
    const GOOD: &str = "kerosene";

    fn advance(w: &mut InitialWorld, minutes: i64) {
        w.advance_migrated_domains(minutes, &BTreeMap::new()).unwrap();
        let (cash, authorized) = w.ledger.cash_conservation();
        assert_eq!(cash, authorized);
    }

    fn center(w: &InitialWorld, place: &str) -> String {
        w.stock_center(w.market_unit_at(place).unwrap(), place)
    }

    fn cash(w: &InitialWorld, firm: &str) -> i64 {
        w.ledger.default_account(firm).unwrap().cash
    }

    fn fixture(b: &WorldBootstrap) -> InitialWorld {
        let mut w = b.create("british_isles_1900").unwrap();
        advance(&mut w, 1440);
        w.accept_organization_partnership(SHOP).unwrap();
        w.contribute_to_business(SHOP, 500).unwrap();
        let target = w.market_unit_at(TO).unwrap().to_owned();
        let market = w.macro_economy.markets()[&target].id.clone();
        let payer = w.balance().unwrap().account_id.to_owned();
        w.ledger.ensure_market_seller(&market).unwrap();
        w.ledger
            .transfer(
                "test:market",
                &payer,
                &format!("account:market_receipts:{market}"),
                1200,
                1440,
                "purchase",
                &market,
            )
            .unwrap();
        for (place, inventory, price) in [(FROM, 100000., 120.25), (TO, 0., 800.)] {
            let key = center(&w, place);
            w.macro_economy.set_test_local_inventory(&key, GOOD, inventory);
            let row = w.macro_economy.local.get_mut(&key).unwrap().goods.get_mut(GOOD).unwrap();
            row.set_price(price);
            row.demanded = 10.;
            w.macro_economy.local.get_mut(&key).unwrap().input_orders.insert(GOOD.into(), 10.);
        }
        w
    }

    #[test]
    fn p490_consignment_cleared_grants_order_independent_and_scoped() {
        let entries = [
            ("center:a", "restock:merchant-1", 90),
            ("center:a", "restock:merchant-2", 90),
            ("center:b", "opening:merchant-3", 80),
        ];
        let mut forward = Needs::new();
        let mut reverse = Needs::new();
        for (center, key, amount) in entries {
            forward.entry(center.into()).or_default().insert(key.into(), amount);
        }
        for (center, key, amount) in entries.into_iter().rev() {
            reverse.entry(center.into()).or_default().insert(key.into(), amount);
        }
        let cash = |c: &str| if c == "center:a" { 100 } else { 50 };
        let awards = clearing_grants(3, 120, &forward, cash);
        assert_eq!(awards, clearing_grants(3, 120, &reverse, cash));
        assert_eq!(awards.values().sum::<i64>(), 120);
        assert_eq!(awards["restock:merchant-1"], 40);
        assert_eq!(awards["restock:merchant-2"], 40);
        assert_eq!(awards["opening:merchant-3"], 40);
    }

    #[test]
    fn p490_consignment_arrears_cannot_consume_cleared_restock() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = fixture(&b);
        w.clock.advance_minutes(1440).unwrap();
        let now = w.clock.snapshot().total_minutes;
        w.transport.advance(now);
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.party.firm == OWNER).unwrap();
        let carrier = merchants.iter().find(|m| m.party.firm == CARRIER).unwrap();
        let target = w.market_unit_at(&carrier.station).unwrap().to_owned();
        let stock = center(&w, &carrier.station);
        let market = w.macro_economy.markets()[&target].id.clone();
        let payer = w.balance().unwrap().account_id.to_owned();
        let clearing = w.ledger.default_account(CLEARING).unwrap().account_id.to_owned();
        let capital = w.balance().unwrap().available.min(200);
        assert!(capital > 0);
        w.ledger.transfer("fixture:paid-producer-float", &payer, &clearing, capital, now, "purchase", &stock).unwrap();
        w.macro_economy.local.get_mut(&stock).unwrap().producer_cash += capital as f64;
        assert!(w.producer_float(&stock) > 0);
        let merchant_cash = w.ledger.default_account(OWNER).unwrap().available;
        let policy = w.trade_policy();
        assert!(w.arbitrage_offer(owner, carrier, GOOD, merchant_cash, &policy, &BTreeMap::new(), &BTreeMap::new()).is_some());
        let arrears = w.ledger.market_cash(&market) + 1;
        w.macro_economy.add_test_producer_receipts(&stock, arrears);
        assert!(w.macro_economy.spot_cash_shortfall(&target, &w.ledger) > 0);
        let before = w.ledger.snapshot();
        assert!(w.arbitrage_offer(owner, carrier, GOOD, merchant_cash, &policy, &BTreeMap::new(), &BTreeMap::new()).is_none());
        assert_eq!(w.ledger.snapshot(), before);
    }

    #[test]
    fn p490_consignment_duty_survives_reload_and_repricing_with_no_other_cash() {
        use crate::formal_bootstrap::finance::TaxRates;
        const GERMANY: &str = "organization:gov_german_empire";
        let b = WorldBootstrap::load().unwrap();
        let mut w = fixture(&b);
        w.set_tax_rates(GERMANY, TaxRates { domestic_bp: 10, import_bp: 1_000 }).unwrap();
        w.settle_trade_arbitrage().unwrap();
        let lot = &w.freight.lots[&1];
        let terms = lot.arbitrage.as_ref().unwrap();
        let dues = terms.duties.clone().unwrap();
        let signed_bid = terms.bid;
        let duty = terms.duty_total().unwrap();
        assert!(duty > 0 && !dues.is_empty());
        let unit = w.market_unit_at(TO).unwrap().to_owned();
        let market = w.macro_economy.markets()[&unit].id.clone();
        let buyer = Ledger::market_account_id(&market);
        let center = center(&w, TO);
        let FreightState::InTransit { reservation_id, .. } = lot.state else { panic!("no shipment") };
        let arrival = w.transport.plan(reservation_id).unwrap().arrival_minute();
        let duty_id = "freight-lot:1";
        assert_eq!(w.ledger.held_import_duty(duty_id, &buyer).unwrap(), duty);
        let mut replay = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        assert_eq!(replay.ledger.held_import_duty(duty_id, &buyer).unwrap(), duty);
        // A missing live reserve must not be recreated at restore.
        let mut damaged = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        damaged.ledger.cancel_import_duty(duty_id, &buyer).unwrap();
        assert!(damaged.validate_freight().is_err());
        for world in [&mut w, &mut replay] {
            let cash = world.ledger.cash_conservation();
            world.set_tax_rates(GERMANY, TaxRates { domestic_bp: 10, import_bp: 5_000 }).unwrap();
            world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(GOOD).unwrap().set_price(1_600.);
            let remaining = world.ledger.market_cash(&market);
            if remaining > 0 {
                world.ledger.reserve("fixture:another-buyer", &buyer, remaining).unwrap();
            }
            assert_eq!(world.ledger.market_cash(&market), 0);
            let now = world.clock.snapshot().total_minutes;
            world.clock.advance_minutes(arrival - now).unwrap();
            world.transport.advance(arrival);
            world.settle_freight().unwrap();
            world.settle_freight().unwrap();
            let FreightState::Sold { revenue_centimes, .. } = world.freight.lots[&1].state else { panic!("no sale") };
            assert_eq!(revenue_centimes, signed_bid);
            assert_eq!(world.ledger.held_destination_order(duty_id, &buyer).unwrap(), 0);
            assert_eq!(world.ledger.held_import_duty(duty_id, &buyer).unwrap(), 0);
            for (i, (government, amount)) in dues.iter().enumerate() {
                assert!(world.ledger.has_payment(&format!("arrival-duty:{duty_id}:{i}"), &buyer,
                    &format!("account:treasury:{government}"), *amount, "import_duty", &unit));
            }
            assert_eq!(world.ledger.cash_conservation(), cash);
            world.validate_freight().unwrap();
        }
        assert_eq!(w.snapshot()["freight"], replay.snapshot()["freight"]);
        assert_eq!(w.ledger.snapshot(), replay.ledger.snapshot());
    }

    #[test]
    fn p490_consignment_cancellation_releases_duty_without_paying_treasury() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = fixture(&b);
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.party.firm == OWNER).unwrap();
        let carrier = merchants.iter().find(|m| m.party.firm == CARRIER).unwrap();
        let policy = w.trade_policy();
        let mut order = w.arbitrage_offer(owner, carrier, GOOD, w.ledger.default_account(OWNER).unwrap().available,
            &policy, &BTreeMap::new(), &BTreeMap::new()).unwrap();
        // An immediate-departure plan is already aboard when booked; stop()
        // can hold it only at a later station. Reserve an actual future
        // departure so this case exercises cancellation before customs.
        let now = w.clock.snapshot().total_minutes;
        let modes = policy.modes(&owner.station, &carrier.station, None).unwrap();
        order.plan = w.transport.quote_service_from_origin(&owner.place, &carrier.station, &owner.place, modes,
            order.plan.load_units(), now + 1, Traffic::PlayerFreight).unwrap()
            .with_carrier_account(&carrier.party.account);
        let fare = order.plan.fare_centimes();
        let terminal = order.plan.route().from.clone();
        assert!(order.plan.first_departure_minute() > now && fare > 0);
        assert!(w.book_arbitrage(owner, order).unwrap());
        let owner_before = cash(&w, OWNER);
        let lot = &w.freight.lots[&1];
        let order = lot.arbitrage.as_ref().unwrap();
        let duty = order.duty_total().unwrap();
        assert!(duty > 0);
        let held = order.bid + duty;
        let FreightState::InTransit { reservation_id, .. } = lot.state else { panic!("no shipment") };
        let market = w.macro_economy.markets()[w.market_unit_at(TO).unwrap()].id.clone();
        let buyer = Ledger::market_account_id(&market);
        let before = w.ledger.market_cash(&market);
        let cash_before = w.ledger.cash_conservation();
        w.transport.stop(reservation_id).unwrap();
        assert_eq!(w.transport.held(reservation_id), Some(terminal.as_str()));
        w.settle_freight().unwrap();
        assert!(matches!(w.freight.lots[&1].state, FreightState::Interrupted { .. }));
        assert_eq!(cash(&w, OWNER), owner_before + fare);
        assert_eq!(w.ledger.market_cash(&market), before + held);
        assert_eq!(w.ledger.held_import_duty("freight-lot:1", &buyer).unwrap(), 0);
        assert!(w.ledger.payment("arrival-duty:freight-lot:1:0").is_none());
        assert_eq!(w.ledger.cash_conservation(), cash_before);
        w.validate_freight().unwrap();
    }

    #[test]
    fn headless_carrier_delivery_and_multiday_replay() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = fixture(&b);
        let initial = w.ledger.cash_conservation();
        let carrier = w.ledger.default_account(CARRIER).unwrap().account_id.to_owned();
        let source = center(&w, FROM);
        let target = center(&w, TO);
        let stock = w.macro_economy.local[&source].goods[GOOD].inventory;
        let owner = cash(&w, OWNER);
        w.settle_trade_arbitrage().unwrap();

        assert_eq!(w.freight.lots.len(), 1);
        let lot = &w.freight.lots[&1];
        assert_eq!(lot.owner(), OWNER);
        assert_eq!(lot.good, GOOD);
        let qty = lot.quantity_milli as f64 / 1000.;
        assert_eq!(w.macro_economy.local[&source].goods[GOOD].inventory, stock - qty);
        let FreightState::InTransit { reservation_id, ref destination } = lot.state else { panic!() };
        assert_eq!(destination, TO);
        let plan = w.transport.plan(reservation_id).unwrap();
        assert_eq!(plan.route().carrier_account_id.as_deref(), Some(carrier.as_str()));
        let fare = plan.fare_centimes();
        let arrival = plan.arrival_minute();
        assert!(fare > 0);
        assert_eq!(cash(&w, OWNER), owner - lot.purchase_centimes - fare);
        assert_eq!(w.ledger.cash_conservation(), initial);
        let mut replay = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        let credit = format!("transport:carrier:{reservation_id}");
        for world in [&mut w, &mut replay] {
            advance(world, arrival - 1441);
            let before = world.ledger.cash_conservation();
            let on_hand = world.macro_economy.local[&target].goods[GOOD].inventory;
            let payee = cash(world, CARRIER);
            let seller = cash(world, OWNER);
            assert!(world.ledger.payment(&credit).is_none());
            advance(world, 1);
            let FreightState::Sold { revenue_centimes, .. } = world.freight.lots[&1].state else {
                panic!(
                    "{:?} budget={} quote={:?}",
                    world.freight.lots[&1],
                    world.spot_cash(world.market_unit_at(TO).unwrap()),
                    world.freight_sale_quote(1)
                )
            };
            assert_eq!(world.macro_economy.local[&target].goods[GOOD].inventory, on_hand + qty);
            assert_eq!(cash(world, CARRIER), payee + fare);
            assert_eq!(cash(world, OWNER), seller + revenue_centimes);
            assert_eq!(world.ledger.cash_conservation(), before);
            assert_eq!(world.ledger.payment(&credit).unwrap().amount, fare);
            println!(
                "arrival={arrival} before={} after={} fare={} revenue={} quantity_milli={}",
                before.0,
                world.ledger.cash_conservation().0,
                fare,
                revenue_centimes,
                world.freight.lots[&1].quantity_milli
            );
            advance(world, 1440);
        }
        assert_eq!(w.snapshot()["freight"], replay.snapshot()["freight"]);
        assert!(w.ledger.snapshot() == replay.ledger.snapshot());
        let restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        let (cash, base) = restored.ledger.cash_conservation();
        let (_, sold, payments) = restored.ledger.freight_transaction_counts();
        let received: i64 = restored
            .freight
            .lots
            .values()
            .flat_map(|l| &l.dispatches)
            .filter_map(|d| restored.ledger.payment(&format!("transport:carrier:{}", d.reservation_id)))
            .map(|p| p.amount)
            .sum();
        assert_eq!(sold, payments);
        assert_eq!(cash, base);
        println!(
            "sold={sold} carrier_centimes={received} ledger_cash={cash} authorized={base} delta={}",
            cash - base
        );
    }

    #[test]
    fn daily_matching_compares_funded_bids_across_three_continents() {
        let mut b = WorldBootstrap::load().unwrap();
        let country = "british_isles_1900";
        // A well-capitalized opening customer funds both competing markets
        // and the exporter. No balance is injected after the world opens.
        b.residents.insert(b.opening_people[country].id.clone(), 500_000);
        let mut w = b.create(country).unwrap();
        w.register_arrival_organizations("place:new_york").unwrap();
        advance(&mut w, 1440);
        w.accept_organization_partnership(SHOP).unwrap();
        w.contribute_to_business(SHOP, 10_000).unwrap();
        let source = center(&w, FROM);
        w.macro_economy.set_test_local_inventory(&source, GOOD, 100_000.);
        w.macro_economy.local.get_mut(&source).unwrap().goods.get_mut(GOOD).unwrap().set_price(150.);
        let payer = w.balance().unwrap().account_id.to_owned();
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.party.firm == OWNER).unwrap();
        let mut accounts = Vec::new();
        for place in ["place:tokyo", "place:new_york"] {
            let carrier = merchants.iter().find(|m| m.place == place).unwrap();
            let unit = w.market_unit_at(&carrier.station).unwrap().to_owned();
            let market = w.macro_economy.markets()[&unit].id.clone();
            let key = center(&w, &carrier.station);
            w.ledger.ensure_market_seller(&market).unwrap();
            w.ledger
                .transfer(
                    &format!("customer:{place}"),
                    &payer,
                    &format!("account:market_receipts:{market}"),
                    200_000,
                    1440,
                    "service_fee",
                    &market,
                )
                .unwrap();
            // The next day clears today's input orders before merchants act.
            // Purchase a week's supply now so that both competing buyers
            // also have a paid replacement order at the next clearing.
            w.macro_economy.set_test_local_inventory(&key, GOOD, 350.);
            w.macro_economy.local.get_mut(&key).unwrap().goods.get_mut(GOOD).unwrap().set_price(100.);
            w.macro_economy.credit_purchase(&unit, &key, GOOD, 350_000, |amount| {
                w.ledger.transfer(&format!("restock:{place}"), &payer, &format!("account:market_receipts:{market}"),
                    amount, 1440, "purchase", &market)
            }).unwrap();
            let row = w.macro_economy.local.get_mut(&key).unwrap().goods.get_mut(GOOD).unwrap();
            assert_eq!(row.inventory, 0.);
            row.set_price(3500.);
            row.demanded = 50.;
            w.macro_economy.local.get_mut(&key).unwrap().input_orders.insert(GOOD.into(), 50.);
            let offer = w
                .arbitrage_offer(
                    owner,
                    carrier,
                    GOOD,
                    w.ledger.default_account(OWNER).unwrap().available,
                    &w.trade_policy(),
                    &BTreeMap::new(),
                    &BTreeMap::new(),
                )
                .unwrap_or_else(|| panic!("no funded offer for {place}"));
            assert_eq!(offer.plan.route().carrier_account_id.as_ref(), Some(&carrier.party.account));
            assert!(offer.profit > 0);
            accounts.push(carrier.party.account.clone());
        }
        assert!(w.freight.lots.is_empty());
        advance(&mut w, 1440);
        let lots: Vec<_> = w.freight.lots.values().filter(|lot| lot.owner() == OWNER).collect();
        assert_eq!(lots.len(), 1);
        let lot = lots[0];
        assert_eq!(lot.good, GOOD);
        assert!(accounts.contains(lot.carrier_account_id.as_ref().unwrap()), "carrier={:?} expected={accounts:?}", lot.carrier_account_id);
        let FreightState::InTransit { reservation_id, .. } = lot.state else { panic!() };
        assert!(w.ledger.payment(&format!("transport:carrier:{reservation_id}")).is_none());
        let (cash, base) = w.ledger.cash_conservation();
        println!(
            "daily_dispatched={} in_transit=1 carrier_centimes=0 ledger_cash={cash} authorized={base} delta={}",
            lots.len(),
            cash - base
        );
    }

    #[test]
    fn no_order_under_embargo_blockade_unfunded_or_unprofitable() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = fixture(&b);
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.party.firm == OWNER).unwrap();
        let carrier = merchants.iter().find(|m| m.party.firm == CARRIER).unwrap();
        let offer = |w: &mut InitialWorld| {
            let available = w.ledger.default_account(OWNER).unwrap().available;
            w.arbitrage_offer(owner, carrier, GOOD, available, &w.trade_policy(), &BTreeMap::new(), &BTreeMap::new())
        };
        let first = offer(&mut w).unwrap();
        assert!(expected_loss(GOOD, first.terms.bid, &first.plan).unwrap() > 0);
        let cash_before = cash(&w, OWNER);
        let stock_before = w.macro_economy.local[&center(&w, FROM)].goods[GOOD].inventory;
        let hold = cash_before - first.plan.fare_centimes() / i64::from(first.plan.load_units());
        w.ledger.reserve("test:hold", &owner.party.account, hold).unwrap();
        assert!(offer(&mut w).is_none());
        w.settle_trade_arbitrage().unwrap();
        w.ledger.release("test:hold", hold).unwrap();
        let target = center(&w, TO);
        w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(GOOD).unwrap().set_price(121.);
        assert!(offer(&mut w).is_none());
        w.settle_trade_arbitrage().unwrap();
        w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(GOOD).unwrap().set_price(800.);
        let uk = "organization:gov_british_isles_1900";
        let sea = w
            .transport
            .network()
            .segments()
            .filter(|s| s.mode == TransportMode::Shipping)
            .map(|s| s.id.clone())
            .collect();
        w.transport.set_naval_access([(FROM.into(), vec![uk.into()])].into(), [(uk.into(), sea)].into()).unwrap();
        assert!(offer(&mut w).is_none());
        w.settle_trade_arbitrage().unwrap();
        w.transport.set_naval_access(BTreeMap::new(), BTreeMap::new()).unwrap();
        assert!(offer(&mut w).is_some());
        w.apply_diplomatic_order(DiplomaticOrder {
            id: "test_embargo".into(),
            issuer: uk.into(),
            counterparty: "organization:gov_german_empire".into(),
            decision: DiplomaticAction::Conclude { treaty: TreatyKind::Embargo, until_day: None },
        })
        .unwrap();
        assert!(offer(&mut w).is_none());
        w.settle_trade_arbitrage().unwrap();
        assert!(w.freight.lots.is_empty());
        assert_eq!(cash(&w, OWNER), cash_before);
        assert_eq!(w.macro_economy.local[&center(&w, FROM)].goods[GOOD].inventory, stock_before);
        assert_eq!(w.ledger.freight_transaction_counts(), (0, 0, 0));
    }

    #[test]
    fn real_opening_merchant_settlement() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = b.create("united_states_1900").unwrap();
        let merchants = w.freight_merchants();
        let mut wholesale = std::collections::BTreeSet::new();
        let mut funded = 0;
        let mut dispatch_days = 0;
        let mut sold = 0;
        // Allow up to one review period for long voyages and repeat
        // dispatch. Leave prices, stock, registration and endowments alone.
        for day in 1..=crate::formal_bootstrap::ai::REVIEW_DAYS {
            let before = w.freight.next_id().unwrap();
            advance(&mut w, crate::formal_clock::MINUTES_PER_DAY);
            assert_eq!(w.clock.current_day(), day);
            let sent = w.freight.next_id().unwrap() - before;
            dispatch_days += usize::from(sent > 0);
            // Only registered goods may belong to a shop. Track wholesale
            // deliveries separately, including goods outside shop catalogues.
            for row in w.macro_economy.last_arrivals() {
                if row.origin != row.destination && row.value_centimes > 0 && row.units > 0. {
                    if wholesale.insert(row.commodity.clone()) {
                        eprintln!("day={day} wholesale={} {} -> {}", row.commodity, row.origin, row.destination);
                    }
                }
            }
            // Check the advance on dispatch day, before paid receipts age out.
            for m in &merchants {
                let id = format!("merchant-opening:{}", m.party.firm);
                let Some(payment) = w.ledger.payment(&id) else { continue };
                if payment.minute != w.clock.snapshot().total_minutes { continue; }
                let payer = w.ledger.default_account(CLEARING).unwrap().account_id;
                assert!(w.ledger.has_payment(
                    &id, payer, &m.party.account, payment.amount, "employer_reserve", &center(&w, &m.place),
                ));
                let (_, lot) = w.freight.lots.range(before..).find(|(_, lot)| lot.owner() == m.party.firm).unwrap();
                assert_eq!(payment.amount, lot.purchase_centimes + lot.dispatches[0].fare_centimes);
                assert_eq!(lot.dispatches[0].mass_slots, Some(1));
                assert!(!w.work_opening.unfunded_regional_shop(&m.party.firm, &w.ledger));
                funded += 1;
            }
            let (purchases, sales, carriers) = w.ledger.freight_transaction_counts();
            assert_eq!(purchases, w.freight.lots.len());
            assert!(carriers >= sales);
            // Retired lots were sold and no longer have a sale in the live ledger.
            let sales = sales + w.freight.settled as usize;
            let (cash, base) = w.ledger.cash_conservation();
            eprintln!("day={day} sent={sent} sold={} delta={}", sales - sold, cash - base);
            sold = sales;
            if sold >= 3 && dispatch_days >= 3 && funded > 0 {
                break;
            }
        }
        w.validate_freight().unwrap();
        let goods: std::collections::BTreeSet<_> = w.freight.lots.values().filter_map(|lot| {
            let FreightState::Sold { destination, .. } = &lot.state else { return None };
            assert!(lot.arbitrage.is_some());
            assert_ne!(w.market_unit_at(&lot.origin), w.market_unit_at(destination));
            Some(lot.good.as_str())
        }).collect();
        eprintln!(
            "funded={funded} dispatch_days={dispatch_days} sold={sold} \
             merchant_sales={goods:?} wholesale_arrivals={wholesale:?}"
        );
        assert!(funded > 0 && dispatch_days >= 2 && sold >= 2);
    }
}

impl InitialWorld {
    fn ab_old_offer(
        &mut self,
        owner: &Merchant,
        carrier: &Merchant,
        good: &str,
        cash: i64,
        policy: &TradePolicy,
        incoming: &BTreeMap<(String, String), f64>,
        soon: &BTreeMap<(String, String), f64>,
    ) -> Option<Order> {
        let to = &carrier.station;
        let modes = policy.modes(&owner.station, to, None)?;
        let source = self.market_unit_at(&owner.place)?.to_owned();
        let target = self.market_unit_at(to)?.to_owned();
        let from_stock = self.stock_center(&source, &owner.place);
        let to_stock = self.stock_center(&target, to);
        if from_stock == to_stock {
            return None;
        }
        let (mass, days, liquidity) = self.macro_economy.freight_terms(good)?;
        let sale = self.local_market_quote(&target, &to_stock, good).ok()?;
        let buy = self.local_market_quote(&source, &from_stock, good).ok()?;
        let demand = |center: &str, opening: f64| {
            if self.macro_economy.last_settlement_hour() == 0 { opening }
            else { self.macro_economy.local[center].funded_daily_orders(good) }
        };
        let key = (to_stock.clone(), good.into());
        let daily = demand(&to_stock, sale.demand_units_per_day);
        let target_units = days * daily - sale.allocated_stock_units;
        let total = incoming.get(&key).copied().unwrap_or_default();
        let need = crate::formal_bootstrap::bulk_trade::uncovered(target_units,
            crate::formal_macro::SPOT_DAYS * daily - sale.allocated_stock_units,
            total, soon.get(&key).copied().unwrap_or_default());
        let daily = demand(&from_stock, buy.demand_units_per_day);
        let mut supply = buy.allocated_stock_units - crate::formal_macro::SPOT_DAYS * daily;
        if need <= 0. || supply <= 0. {
            return None;
        }
        // A consignment buys physical surplus from the same pool as bulk
        // orders. Never discount the local reserve or future production.
        let stock = self.macro_economy.local[&from_stock].goods[good];
        let mut price = buy.unit_centimes;
        if self.macro_economy.last_settlement_hour() > 0 {
            let reserve = crate::formal_bootstrap::bulk_trade::export_reserve(daily, buy.production_units_per_day, days);
            let surplus = (buy.allocated_stock_units - reserve).min(liquidity);
            let posted = stock.price_ticks_at(price) as f64 / PRICE_SCALE as f64;
            let ask = self.macro_economy.surplus_input_ask(&from_stock, good, posted, surplus);
            // Keep the posted fractional tick in the quote, invoice and
            // stock debit. Round the discount down to respect the cost floor.
            let discount = (posted - ask).floor() as i64;
            if discount > 0 {
                price -= discount;
                supply = surplus;
            }
        }
        let ticks = stock.ask_ticks_at(price);
        let bid_ticks = self.macro_economy.local[&to_stock].goods[good].price_ticks_at(sale.unit_centimes);
        if ticks >= bid_ticks {
            return None;
        }
        // Only the opening allocation can give a zero-balance owner a
        // positive quote limit. Eligibility is checked once per merchant.
        let seed = self.ledger.default_account(&owner.party.firm)?.cash == 0;
        let posted = self.spot_cash(&target);
        let budget = posted + self.producer_float(&to_stock);
        if budget <= 0 {
            return None;
        }
        let now = self.clock.snapshot().total_minutes;
        let sample = self
            .transport
            .quote_service_from_origin(&owner.place, to, &owner.place, modes, 1, now, Traffic::PlayerFreight)
            .ok()?;
        if sample.fare_centimes() >= cash {
            return None;
        }
        let ceiling = sample
            .route()
            .legs
            .iter()
            .map(|leg| {
                self.transport
                    .service_capacity(&leg.segment_id, &leg.from)
                    .map_or(0, |c| c.cargo_limit.min(c.line_limit))
            })
            .min()?;
        // Underwrite at most one freight slot on a shop's first order.
        let ceiling = if seed { ceiling.min(1) } else { ceiling };
        let affordable =
            mass.affordable_units(ceiling, ticks as f64 / PRICE_SCALE as f64, sample.fare_centimes(), cash);
        let need = if sample.arrival_minute() <= self.spot_cutoff() { need } else { target_units - total };
        if need <= 0. { return None; }
        let units = affordable
            .min(need)
            .min(supply)
            .min(liquidity)
            .min(budget as f64 * PRICE_SCALE as f64 / bid_ticks as f64);
        let quantity = (units * 1000.).floor() as i64;
        let slots = mass.slots_milli(quantity).ok()?;
        let plan = if slots == 1 {
            sample
        } else {
            self.transport
                .quote_service_from_origin(
                    &owner.place,
                    to,
                    &owner.place,
                    modes,
                    slots,
                    now,
                    Traffic::PlayerFreight,
                )
                .ok()?
        };
        if plan.arrival_minute() > self.spot_cutoff() && quantity as f64 / 1000. > target_units - total { return None; }
        let ask = self.macro_economy.retail_quote(&source, &from_stock, good, quantity, price).ok()?;
        let bid = self.freight_bid_at(&target, &to_stock, good, quantity).ok()?;
        let fare = plan.fare_centimes();
        if fare <= 0 || cash < ask.amount_centimes + fare || bid.amount_centimes > budget {
            return None;
        }
        // Both local tills draw on the same posted clearing balance.
        let capital = if seed { ask.amount_centimes + fare } else { 0 };
        let restock = (bid.amount_centimes - posted).max(0);
        if capital + restock > self.ledger.default_account(CLEARING)?.available {
            return None;
        }
        let duties: i64 = self
            .import_duties(&source, &target, Some((&owner.place, to)), bid.amount_centimes)
            .into_iter()
            .map(|(_, fee)| fee)
            .sum();
        let loss = expected_loss(good, bid.amount_centimes, &plan)?;
        let profit = bid.amount_centimes - ask.amount_centimes - fare - duties - loss;
        (profit > 0).then(|| Order {
            merchant: owner.party.org.clone(),
            good: good.into(),
            quantity,
            terms: Consignment { ticks, bid: bid.amount_centimes, duties:None },
            ask,
            plan: plan.with_carrier_account(&carrier.party.account),
            profit,
            funding: Funding {
                supplier: BackgroundPool { stock: from_stock, unit: source },
                customer: BackgroundPool { stock: to_stock, unit: target },
                capital, restock, posted,
            },
        })
    }

    fn ab_old_book(&mut self, owner: &Merchant, order: Order) -> io::Result<()> {
        let target = self.market_unit_at(&order.plan.route().to).ok_or_else(|| invalid("missing bid market"))?;
        if order.merchant != owner.party.org || order.funding.customer.unit != target
            || self.market_unit_at(&owner.place) != Some(order.funding.supplier.unit.as_str()) {
            return Err(invalid("consignment principals changed"));
        }
        let buyer_market = &self.macro_economy.markets()[target].id;
        let buyer = Ledger::market_account_id(buyer_market);
        self.ledger.ensure_market_seller(buyer_market)?;
        let Order { good, quantity, terms, ask, plan, funding, .. } = order;
        let bid = terms.bid;
        let unit = funding.supplier.unit.clone();
        let market = self.macro_economy.markets()[&unit].id.clone();
        let id = self.freight.next_id()?;
        let lot = FreightLot {
            id,
            origin: owner.place.clone(),
            owner: owner.party.firm.clone(),
            good,
            quantity_milli: quantity,
            purchase_unit_price: ask.unit_centimes,
            arbitrage: Some(terms),
            equipment: None,
            purchase_centimes: ask.amount_centimes,
            freight_centimes: 0,
            carrier_account_id: None,
            state: FreightState::Purchased,
            dispatches: Vec::new(),
        };
        let reference = lot.purchase_reference();
        let now = self.clock.snapshot().total_minutes;
        let fare = plan.fare_centimes();
        self.ledger.ensure_market_seller(&market)?;
        let reservation = self.transport.reserve_freight(plan)?;
        if let Err(err) = self.fund_consignment(owner, funding, &buyer, id) {
            self.transport.finish(reservation);
            return Err(err);
        }
        let hold = format!("arbitrage:{id}");
        if let Err(err) = self.ledger.reserve(&hold, &buyer, bid) {
            self.transport.finish(reservation);
            return Err(err);
        }
        // sell_existing_stock debits inventory only after the entire payment succeeds.
        let purchase =
            self.macro_economy.sell_existing_stock(&unit, &market, ask, lot.purchase_unit_price, |amount| {
                let legs = [
                    PaymentLeg {
                        id: &format!("purchase:{reference}"),
                        from: &owner.party.account,
                        to: &Ledger::market_account_id(&market),
                        amount,
                        kind: "purchase",
                        reference: &reference,
                    },
                    PaymentLeg {
                        id: &format!("transport:fare:{reservation}"),
                        from: &owner.party.account,
                        to: TRANSPORT_ACCOUNT,
                        amount: fare,
                        kind: "transport_fare",
                        reference: &format!("transport:{reservation}"),
                    },
                ];
                self.ledger.batch_payment(&reference, &legs, now, &BTreeMap::new())
            });
        if let Err(err) = purchase {
            self.transport.finish(reservation);
            self.ledger.release(&hold, bid)?;
            return Err(err);
        }
        self.freight.lots.insert(id, lot);
        self.record_dispatch(id, reservation);
        Ok(())
    }
}

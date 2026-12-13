//! Daily orders between distinct market catchments. Each reservation carries both physical stock endpoints.
use super::{administration::MarketBook, organization_diplomacy::TradeRestrictions, InitialWorld};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_macro::{FreightMass, PRICE_SCALE, QUANTITY_EPSILON, SPOT_DAYS},
    transport::{ModeSet, operations::{BulkRoute, Plan}},
};
use rayon::prelude::*;
use std::{borrow::Cow, collections::{BTreeMap, BTreeSet}, io, sync::Arc};

type Inbound = BTreeMap<(String, String), f64>;

struct Demand {
    daily: f64,
    stock: f64,
    incoming: f64,
    soon: f64,
    open: f64,
    capital: f64,
}

struct SpotOrder<'a> {
    offer: &'a Offer,
    need: f64,
    cover: f64,
    fill_per_minute: f64,
    margin: f64,
}

// Prefer a terminal merchant, then a registered agent on the actual route.
// Without an agent the line itself earns its posted fare.
fn assign_carrier(plan: Plan, carriers: &BTreeMap<String, String>) -> Plan {
    let route = plan.route();
    let account = carriers.get(&route.to).or_else(|| carriers.get(&route.from))
        .or_else(|| route.legs.iter().find_map(|leg| carriers.get(&leg.to)));
    match account {
        Some(account) => plan.with_carrier_account(account),
        None => plan,
    }
}

#[derive(Default)]
pub(crate) struct TradePolicy {
    owners: BTreeMap<String, Vec<String>>,
    restrictions: BTreeMap<String, BTreeMap<String, TradeRestrictions>>,
}

impl TradePolicy {
    pub(super) fn is_empty(&self) -> bool { self.restrictions.is_empty() }

    fn embargo_target(&self, place: &str) -> bool {
        self.owners.get(place).is_some_and(|owners| owners.iter().any(|owner|
            self.restrictions.values().any(|row| row.get(owner).is_some_and(|r| r.embargo))))
    }

    fn access(&self, from: &str, to: &str) -> TradeRestrictions {
        let mut result = TradeRestrictions::default();
        if let (Some(origins), Some(destinations)) = (self.owners.get(from), self.owners.get(to)) {
            for row in origins.iter().filter_map(|a| self.restrictions.get(a)) {
                for restriction in destinations.iter().filter_map(|b| row.get(b)) {
                    result.embargo |= restriction.embargo;
                }
            }
        }
        result
    }

    pub(crate) fn modes(&self, origin: &str, destination: &str, centers: Option<&[String; 2]>) -> Option<ModeSet> {
        let (from, to) = centers.map_or((origin, destination), |[a,b]| (a.as_str(), b.as_str()));
        let restriction = self.access(from, to);
        if restriction.embargo { None }
        else { Some(ModeSet::ALL) }
    }
}

impl InitialWorld {
    pub(super) fn trade_policy(&self) -> TradePolicy {
        #[cfg(test)] super::step::settlement_tests::count(0, 1);
        let mut policy = TradePolicy::default();
        for (issuer, target, restriction) in self.active_trade_restrictions() {
            policy.restrictions.entry(issuer.into()).or_default().insert(target.into(), restriction);
        }
        if policy.is_empty() { return policy; }
        for (place, &district) in &self.administrative_opening.places {
            if let Some(owner) = self.administration().get(district).and_then(|r| r.controlling_government_org_id.as_deref()) {
                policy.owners.insert(place.clone(), vec![owner.into()]);
                // A quoted route uses the operational node, including city aliases.
                // Keep its actual controller instead of falling back to the whole country.
                if let Some(node) = self.transport.network().routing_node(place).filter(|node| *node != place) {
                    let owners = policy.owners.entry(node.into()).or_default();
                    if !owners.iter().any(|government| government == owner) { owners.push(owner.into()); }
                }
            }
        }
        // Aggregate fallback has no more precise contracting government. Its route
        // must be open to the represented jurisdictions. Located centers use their own controller.
        let units: Vec<_> = self.macro_economy.markets().keys().collect();
        let jurisdictions: Vec<_> = units.into_par_iter().map(|unit| {
            let owners: Vec<_> = self.customs_shares(unit, None).into_keys().flatten().collect();
            (unit, owners)
        }).collect();
        for (unit, owners) in jurisdictions {
            if let Some(place) = self.transport.network().area_node(unit) {
                policy.owners.entry(place.into()).or_insert_with(|| owners.clone());
            }
            policy.owners.insert(unit.clone(), owners);
        }
        for station in self.transport.network().nodes() {
            if let Some(owners) = self.transport.network().unit_at(&station.id).and_then(|u| policy.owners.get(u)).cloned() {
                policy.owners.entry(station.id.clone()).or_insert(owners);
            }
        }
        policy
    }

    pub(super) fn enforce_trade_restrictions(&mut self) -> io::Result<()> {
        let policy = self.trade_policy();
        self.hold_restricted_trade(&policy)
    }

    fn hold_restricted_trade(&mut self, policy: &TradePolicy) -> io::Result<()> {
        // Also releases personally/company-owned cargo awaiting permitted delivery
        // when the last restriction has just been lifted.
        self.hold_restricted_freight(policy)?;
        if policy.is_empty() { return Ok(()); }
        for row in self.macro_economy.fulfillable_shipments() {
            let Some(c) = &row.carriage else { continue };
            let modes = policy.modes(&row.origin, &row.destination, c.centers.as_ref());
            if modes.is_none_or(|modes| self.transport.remaining_modes(c.reservation).any(|mode| !modes.contains(mode))) {
                self.transport.stop(c.reservation)?;
            }
        }
        let first = self.macro_economy.last_arrivals().len();
        self.macro_economy.settle_transport(&mut self.transport, &mut self.ledger, self.clock.snapshot().total_minutes)?;
        self.assess_arrivals(first)
    }

    pub(super) fn settle_market_orders(&mut self) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        let policy = self.trade_policy();
        self.hold_restricted_trade(&policy)?;
        self.macro_economy.retry_held(&mut self.transport, &mut self.ledger, now, &policy)?;
        self.refresh_administrative_markets();
        #[cfg(test)] super::step::settlement_tests::mark("policy_admin");
        let mut offers = Vec::new();
        let mut bids = Vec::new();
        let mut center_units = BTreeSet::new();
        if let Some(book) = self.administrative_market_book() {
            for (key, _) in book.districts.values() {
                let node = &book.nodes[key];
                if !node.quotes.is_empty() { center_units.insert(node.unit.clone()); }
            }
            match_centers(self, book, &policy, Some(&mut offers), None, Some(&mut bids));
        }
        // Both passes draw on the same warehouse orders and transport calendar.
        #[cfg(test)] super::step::settlement_tests::mark("match");
        let mut inbound = self.dispatch_center_offers(offers)?;
        #[cfg(test)] super::step::settlement_tests::mark("dispatch");
        self.dispatch_shortages(&policy, &center_units, &mut inbound)?;
        #[cfg(test)] super::step::settlement_tests::mark("shortages");
        self.place_restock_bids(bids, &inbound)?;
        self.transport.advance(now);
        Ok(())
    }

    // Only solicit production for orders that could pay for a real departure
    // after the next clearing. Do not reserve the train or move money for a bid.
    fn place_restock_bids(&mut self, bids: Vec<Offer>, inbound: &Inbound) -> io::Result<()> {
        for node in self.macro_economy.local.values_mut() { node.export_bids.clear(); }
        let mut capital = BTreeMap::new();
        let mut budgets = BTreeMap::new();
        let next = self.clock.snapshot().total_minutes + MINUTES_PER_DAY;
        for bid in bids {
            let incoming = inbound.get(&(bid.destination.stock.clone(), bid.good.clone())).copied().unwrap_or_default();
            // A full train or a blocked connection is not a production deficit.
            // Only ask for the part of the next lot not already on the shelf.
            let seller = &self.macro_economy.local[&bid.origin.stock];
            let stock = &seller.goods[&bid.good];
            let (_, days, _) = self.macro_economy.freight_terms(&bid.good).expect("freight bid");
            let spare = (stock.inventory - export_reserve(seller.funded_daily_orders(&bid.good), stock.produced, days)).max(0.);
            // The warehouse target can span months. Commission only the
            // uncovered spot window or one shift's net replacement today.
            let buyer = &self.macro_economy.local[&bid.destination.stock];
            let daily = buyer.funded_daily_orders(&bid.good);
            let stock = &buyer.goods[&bid.good];
            let replenish = (daily - stock.produced).max(SPOT_DAYS * daily - stock.inventory - incoming);
            let amount = (bid.need - incoming).min(bid.route_units).min(replenish.ceil()) - spare.floor();
            if amount < 1. { continue; }
            let cash = capital.entry(bid.destination.stock.clone())
                .or_insert_with(|| self.macro_economy.local[&bid.destination.stock].producer_cash.floor());
            let fees = budgets.entry(bid.destination.unit.clone())
                .or_insert_with(|| self.macro_economy.trade_budget(&bid.destination.unit, &self.ledger));
            if *cash < bid.ask || *fees <= 0 { continue; }
            let Some(path) = self.transport.bulk_route(&bid.origin.place, &bid.destination.place, bid.modes) else { continue };
            let (mass, _, _) = self.macro_economy.freight_terms(&bid.good).expect("freight bid");
            let limit = LotLimit { mass, amount, ask: bid.ask, capital: *cash, budget: *fees, whole_units: true };
            let Some(lot) = limit.quote_at(self, &path, next, |value| bid.duties(value))? else { continue };
            if lot.landed as f64 >= bid.bid * lot.units { continue; }
            *cash -= lot.value as f64;
            *fees -= lot.landed - lot.value;
            *self.macro_economy.local.get_mut(&bid.origin.stock).unwrap()
                .export_bids.entry(bid.good).or_default() += lot.units;
        }
        Ok(())
    }

    fn dispatch_center_offers(&mut self, mut offers: Vec<Offer>) -> io::Result<Inbound> {
        #[cfg(test)] super::step::settlement_tests::count(2, offers.len());
        let carriers = self.bulk_carriers();
        // Reserve the calendar for funded spot orders before longer-term buffers.
        offers.par_sort_by(|a,b| b.margin.total_cmp(&a.margin)
            .then_with(|| (&a.destination.place, &a.good, &a.origin.place).cmp(&(&b.destination.place, &b.good, &b.origin.place))));
        // Indices belong to this immutable clearing book only. Each balance
        // is shared by all suppliers and both passes of the auction.
        let size = offers.iter().map(|o| o.source.max(o.target) + 1).max().unwrap_or_default();
        let mut used = vec![0.; size];
        let mut demand: Vec<Option<Demand>> = (0..size).map(|_| None).collect();
        #[cfg(test)] super::step::settlement_tests::mark("sort");
        let mut ordered = self.bulk_inbound();
        let horizon = (SPOT_DAYS * MINUTES_PER_DAY as f64) as i64;
        let soon = self.bulk_inbound_by(self.clock.snapshot().total_minutes + horizon);
        // Only the shortfall in the spot buffer can jump the queue. Otherwise a
        // single empty warehouse could take its entire multi-month target first.
        for offer in &offers {
            demand[offer.target].get_or_insert_with(|| {
                let buyer = &self.macro_economy.local[&offer.destination.stock];
                let target = (offer.destination.stock.clone(), offer.good.clone());
                let (_, open) = self.macro_economy.commodity_orders(&offer.destination.stock, &offer.good);
                Demand {
                    daily: buyer.funded_daily_orders(&offer.good),
                    stock: buyer.goods[&offer.good].inventory,
                    incoming: ordered.get(&target).copied().unwrap_or_default(),
                    soon: soon.get(&target).copied().unwrap_or_default(),
                    open: open - buyer.export_bids.get(&offer.good).copied().unwrap_or_default(),
                    capital: buyer.producer_cash,
                }
            });
        }
        let mut urgent: Vec<_> = offers.par_iter().filter_map(|offer| {
            let row = demand[offer.target].as_ref().unwrap();
            let (daily, stock, incoming) = (row.daily, row.stock, row.incoming);
            if daily <= 0. { return None; }
            // A faster supplier can fill today's gap ahead of a distant shipment.
            // Every existing contract still counts against the total order.
            let timely = if offer.minutes <= horizon as u64 {
                row.soon
            } else { incoming };
            let spot_need = (SPOT_DAYS * daily - stock + incoming - timely).min(offer.need);
            let lot = (spot_need - incoming).min(offer.supply).min(offer.route_units)
                .min(row.capital / offer.ask).floor();
            if lot < 1. { return None; }
            // The live freight rate is already in margin. Estimate customs for
            // this lot only; actual timetable, fare and duties are checked below.
            let value = (lot * offer.ask).ceil() as i64;
            let margin = offer.margin - offer.duties(value) as f64 / lot;
            if margin <= 0. { return None; }
            let unfilled = (row.open - timely).max(0.);
            // At equal cover, unblock more paid demand per minute of line use.
            Some(SpotOrder {
                offer, need: spot_need, cover: (stock + timely) / daily, margin,
                fill_per_minute: unfilled.min(lot) * offer.bid / offer.minutes.max(1) as f64,
            })
        }).collect();
        urgent.par_sort_by(|a, b| (b.fill_per_minute > 0.).cmp(&(a.fill_per_minute > 0.))
            .then_with(|| a.cover.total_cmp(&b.cover))
            .then_with(|| b.fill_per_minute.total_cmp(&a.fill_per_minute))
            .then_with(|| b.margin.total_cmp(&a.margin)));
        let spot = urgent.into_iter().map(|o| (o.offer, o.need, o.fill_per_minute > 0.));
        #[cfg(test)] super::step::settlement_tests::mark("priorities");
        let mut paths = vec![DispatchPath::default(); offers.iter().map(|o| o.pair + 1).max().unwrap_or_default()];
        let mut budgets = BTreeMap::new();
        // Quote a bounded window against one immutable calendar. Commit in auction
        // order. A booking invalidates quotes touching either wallet / stock or
        // any shared track, including quotes that failed. Retry those inline.
        let mut queue = spot.chain(offers.iter().map(|o| (o, o.need, false))).peekable();
        while queue.peek().is_some() {
            let mut batch = Vec::new();
            for (offer, need, unfilled) in queue.by_ref().take(4096) {
                let row = demand[offer.target].as_ref().unwrap();
                let amount = (offer.supply - used[offer.source]).min(need - row.incoming);
                // Available supply and outstanding demand can only decrease.
                let path = &mut paths[offer.pair];
                if amount < 1. || (path.full && !unfilled) { continue; }
                if path.fastest.is_none() {
                    path.fastest = self.transport.bulk_route(&offer.origin.place, &offer.destination.place, offer.modes);
                }
                let budget = *budgets.entry(offer.destination.unit.as_str())
                    .or_insert_with(|| self.macro_economy.trade_budget(&offer.destination.unit, &self.ledger));
                batch.push((offer, need, unfilled, amount, budget));
            }
            let quotes: Vec<_> = batch.par_iter().with_min_len(32).map(|&(offer, _, unfilled, amount, budget)| {
                let path = paths[offer.pair].fastest.as_ref()?;
                if unfilled { return None; } // may require a wider route
                let limit = offer.limit(self, amount, budget)?;
                let mut full = false;
                #[cfg(test)] super::step::settlement_tests::worker(2);
                let lot = offer.quote_path(self, &limit, path, &mut full);
                Some((lot, full))
            }).collect();
            let mut touched = BTreeSet::new();
            let mut occupied = BTreeSet::new();
            for ((offer, need, unfilled, _, _), prepared) in batch.into_iter().zip(quotes) {
                let row = demand[offer.target].as_mut().unwrap();
                let path = &mut paths[offer.pair];
                if path.full && !unfilled { continue; }
                let result = if let Some((lot, full)) = prepared.filter(|_| {
                    !touched.contains(offer.origin.unit.as_str()) && !touched.contains(offer.destination.unit.as_str())
                        && path.fastest.as_ref().unwrap().route.legs.iter().all(|leg| !occupied.contains(&leg.segment_id))
                }) {
                    path.full = full;
                    lot?
                } else {
                    let amount = (offer.supply - used[offer.source]).min(need - row.incoming);
                    if amount < 1. { continue; }
                    let budget = *budgets.entry(offer.destination.unit.as_str())
                        .or_insert_with(|| self.macro_economy.trade_budget(&offer.destination.unit, &self.ledger));
                    let Some(limit) = offer.limit(self, amount, budget) else { continue };
                    offer.quote_stock(self, limit, unfilled, path)?
                };
                #[cfg(test)] super::step::settlement_tests::count(3, 1);
                let Some(Lot { units, value, plan, .. }) = result else { continue };
                #[cfg(test)] super::step::settlement_tests::count(4, 1);
                touched.insert(offer.origin.unit.as_str());
                touched.insert(offer.destination.unit.as_str());
                occupied.extend(plan.route().legs.iter().map(|leg| leg.segment_id.clone()));
                let plan = assign_carrier(plan, &carriers);
                self.macro_economy.book_trade(&offer.origin.unit, &offer.destination.unit, &offer.good, units, value,
                    plan, Some([offer.origin.place.clone(), offer.destination.place.clone()]), Some([offer.origin.stock.clone(), offer.destination.stock.clone()]), &mut self.transport, &mut self.ledger, self.clock.current_hour())?;
                budgets.remove(offer.destination.unit.as_str());
                budgets.remove(offer.origin.unit.as_str());
                used[offer.source] += units;
                row.incoming += units;
                ordered.insert((offer.destination.stock.clone(), offer.good.clone()), row.incoming);
            }
        }
        Ok(ordered)
    }

    fn dispatch_shortages(&mut self, policy: &TradePolicy, center_units: &BTreeSet<String>,
        inbound: &mut Inbound) -> io::Result<()>
    {
        let carriers = self.bulk_carriers();
        let stations: BTreeMap<_, _> = self.macro_economy.markets().keys().filter_map(|unit| {
            let place = self.transport.network().area_node(unit)?;
            Some((unit.clone(), (place.to_owned(), self.transport.freight_station(place)?)))
        }).collect();
        // Dispatch only debits stock. Index potential suppliers once, then recheck
        // the remaining stock and the buyer's unencumbered cash at each booking.
        let mut surplus_markets = BTreeMap::<String, Vec<&String>>::new();
        for origin in stations.keys() {
            let node = &self.macro_economy.local[&self.macro_economy.markets()[origin].id];
            for (id, stock) in &node.goods {
                if stock.inventory > QUANTITY_EPSILON && self.macro_economy.aggregate_surplus(origin, id) > QUANTITY_EPSILON {
                    surplus_markets.entry(id.clone()).or_default().push(origin);
                }
            }
        }
        for (receiver, (to, station)) in &stations {
            let target = self.macro_economy.markets()[receiver].id.clone();
            if self.macro_economy.trade_budget(receiver, &self.ledger) == 0
                || self.macro_economy.local[&target].producer_cash < 1. { continue; }
            for (good, mut remaining, mass) in self.macro_economy.aggregate_shortages(receiver, inbound) {
                let Some(origins) = surplus_markets.get(&good) else { continue };
                let bid = self.macro_economy.local[&target].goods[&good].unit_price();
                let mut suppliers: Vec<_> = origins.iter().copied().filter_map(|origin| {
                    // Never use the aggregate route to bypass a center's blocked route or customs.
                    if origin == receiver || center_units.contains(receiver) && center_units.contains(origin) {
                        return None;
                    }
                    let seller = &self.macro_economy.local[&self.macro_economy.markets()[origin].id];
                    let supply = self.macro_economy.aggregate_surplus(origin, &good);
                    if supply <= QUANTITY_EPSILON { return None; }
                    let posted = seller.goods[&good].unit_price();
                    let ask = if self.macro_economy.last_settlement_hour() > 0 {
                        self.macro_economy.surplus_input_ask(&self.macro_economy.markets()[origin].id, &good, posted, supply)
                    } else { posted };
                    if ask > bid { return None; }
                    let modes = policy.modes(origin, receiver, None)?;
                    let (from, source) = &stations[origin];
                    let rate = self.transport.freight_rates_from(*source, *station, modes, false)[*source]?.fare;
                    let landed = ask + rate as f64 * mass.tonnes(1.);
                    (landed <= bid).then_some((landed, origin, from, modes, ask))
                }).collect();
                suppliers.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
                for (_, origin, from, modes, ask) in suppliers {
                    let budget = self.macro_economy.trade_budget(receiver, &self.ledger);
                    let capital = self.macro_economy.local[&target].producer_cash.floor();
                    if remaining <= QUANTITY_EPSILON || budget == 0 || capital < 1. { break; }
                    let amount = remaining.min(self.macro_economy.aggregate_surplus(origin, &good));
                    let Some(path) = self.transport.bulk_route(from, to, modes) else { continue };
                    let limit = LotLimit { mass, amount, ask, capital, budget, whole_units: false };
                    let Some(Lot { units, value, landed, plan }) = limit.quote(self, &path, |value| {
                        self.import_duties(origin, receiver, None, value).into_iter().map(|(_, duty)| duty).sum()
                    })? else { continue };
                    if landed > (units * bid).ceil() as i64 { continue; }
                    let plan = assign_carrier(plan, &carriers);
                    self.macro_economy.book_trade(origin, receiver, &good, units, value, plan, None, None,
                        &mut self.transport, &mut self.ledger, self.clock.current_hour())?;
                    remaining -= units;
                    *inbound.entry((target.clone(), good.clone())).or_default() += units;
                }
            }
        }
        Ok(())
    }

    fn bulk_inbound(&self) -> Inbound {
        self.bulk_inbound_by(i64::MAX)
    }

    fn bulk_inbound_by(&self, cutoff: i64) -> Inbound {
        let mut orders = BTreeMap::new();
        for row in self.macro_economy.fulfillable_shipments() {
            let eta = row.carriage.as_ref().map_or_else(|| row.arrival_hour.saturating_mul(60), |c| c.arrival_minute);
            if eta > cutoff { continue; }
            let to = self.macro_economy.receiving_market(row);
            *orders.entry((to, row.commodity.clone())).or_default() += row.units;
        }
        orders
    }
}

struct LotLimit {
    mass: FreightMass,
    amount: f64,
    ask: f64,
    // book_trade debits the importer's working capital for goods. Only
    // haulage and entry duties draw on the market's unencumbered balance.
    capital: f64,
    budget: i64,
    whole_units: bool,
}

struct Lot {
    units: f64,
    value: i64,
    landed: i64,
    plan: Plan,
}

impl LotLimit {
    /// If a full lot exceeds the journey's queue allowance or delivered budget,
    /// try a smaller load. Quotes reserve neither slots nor money.
    fn quote(&self, world: &InitialWorld, path: &BulkRoute, duties: impl Fn(i64) -> i64) -> io::Result<Option<Lot>> {
        self.quote_at(world, path, world.clock.snapshot().total_minutes, duties)
    }

    fn quote_at(&self, world: &InitialWorld, path: &BulkRoute, now: i64, duties: impl Fn(i64) -> i64) -> io::Result<Option<Lot>> {
        self.quote_departure(world, path, now, duties, &mut false)
    }

    fn quote_departure(&self, world: &InitialWorld, path: &BulkRoute, now: i64, duties: impl Fn(i64) -> i64,
        full: &mut bool) -> io::Result<Option<Lot>> {
        let latest = now + MINUTES_PER_DAY - 1;
        let base = path.route.cost_units;
        let slots = if base == 0 { path.ceiling } else {
            (self.budget.max(0) as u64 / base).min(u64::from(path.ceiling)) as u32
        };
        let limit = self.amount.min(self.capital.min(MAX_AMOUNT as f64) / self.ask).min(self.mass.units_fitting(slots));
        let desired = if self.whole_units { limit.floor() } else { limit };
        if desired <= QUANTITY_EPSILON { return Ok(None); }
        let mut quote = |units: f64| -> io::Result<Option<Lot>> {
            if *full { return Ok(None); }
            let value = (units * self.ask).ceil() as i64;
            if value as f64 > self.capital || value > MAX_AMOUNT { return Ok(None); }
            let slots = self.mass.slots(units)?;
            let Ok(plan) = world.transport.quote_bulk(path, slots, now, latest) else {
                // This clearing only adds reservations. A failed one-slot
                // departure rules out every load on this path until tomorrow.
                // Never cache a price, buyer budget or duty rejection.
                if slots == 1 { *full = true; }
                return Ok(None);
            };
            // Duties are assessed and paid through the ledger on arrival.
            let fees = plan.fare_centimes().saturating_add(duties(value));
            let landed = value.saturating_add(fees);
            Ok((fees <= self.budget && landed <= MAX_AMOUNT).then_some(Lot { units, value, landed, plan }))
        };
        if let Some(lot) = quote(desired)? { return Ok(Some(lot)); }
        // Center contracts use whole catalogue units. Aggregate stock may be fractional.
        let scale = if self.whole_units { 1. } else { 1000. };
        let mut high = (desired * scale).ceil() as u64;
        if high <= 1 { return Ok(None); }
        // A full connection can rule out every load for this departure day.
        let Some(smallest) = quote(1. / scale)? else { return Ok(None) };
        let mut low = 1;
        let mut best = Some(smallest);
        while high > low + 1 {
            let mid = low + (high - low) / 2;
            if let Some(lot) = quote(mid as f64 / scale)? {
                low = mid;
                best = Some(lot);
            } else {
                high = mid;
            }
        }
        Ok(best)
    }
}

struct Endpoint {
    stock: String,
    place: String,
    unit: String,
    customs: super::finance::CustomsEndpoint,
}

#[cfg_attr(test, derive(Clone))]
pub(super) struct Offer {
    source: usize, target: usize, pair: usize,
    origin: Arc<Endpoint>, destination: Arc<Endpoint>, good: String,
    modes: ModeSet, ask: f64, bid: f64, margin: f64, supply: f64, need: f64,
    minutes: u64, route_units: f64,
}

#[derive(Default, Clone)]
struct DispatchPath {
    fastest: Option<Arc<BulkRoute>>,
    full: bool,
    wider: Option<Arc<BulkRoute>>,
    wider_full: bool,
}

impl Offer {
    fn limit(&self, world: &InitialWorld, amount: f64, budget: i64) -> Option<LotLimit> {
        let amount = amount.min(world.macro_economy.local[&self.origin.stock].goods[&self.good].inventory);
        if amount < 1. { return None; }
        let capital = world.macro_economy.local[&self.destination.stock].producer_cash.floor();
        if capital < self.ask || budget <= 0 { return None; }
        let (mass, _, _) = world.macro_economy.freight_terms(&self.good).expect("freight offer");
        Some(LotLimit { mass, amount, ask: self.ask, capital, budget, whole_units: true })
    }

    fn quote_path(&self, world: &InitialWorld, limit: &LotLimit, route: &BulkRoute, full: &mut bool) -> io::Result<Option<Lot>> {
        if *full { return Ok(None); }
        let now = world.clock.snapshot().total_minutes;
        let lot = limit.quote_departure(world, route, now, |value| self.duties(value), full)?;
        Ok(lot.filter(|lot| (lot.landed as f64) < self.bid * lot.units))
    }

    fn quote_stock(&self, world: &mut InitialWorld, limit: LotLimit, unfilled: bool, cache: &mut DispatchPath) -> io::Result<Option<Lot>> {
        if cache.fastest.is_none() {
            cache.fastest = world.transport.bulk_route(&self.origin.place, &self.destination.place, self.modes);
        }
        let Some(path) = cache.fastest.as_ref() else { return Ok(None) };
        let fastest = self.quote_path(world, &limit, path, &mut cache.full)?;
        // Search once above the narrowest leg, not once for each possible
        // order size. Both paths must clear real slots, capital and customs.
        let units = limit.amount.min(limit.capital / limit.ask).floor();
        if !unfilled || limit.mass.tonnes(units) <= f64::from(path.ceiling) { return Ok(fastest); }
        if cache.wider_full { return Ok(fastest); }
        if cache.wider.is_none() {
            cache.wider = world.transport.bulk_route_for_load(&self.origin.place, &self.destination.place, self.modes, path.ceiling.saturating_add(1));
            cache.wider_full = cache.wider.is_none();
        }
        let Some(wider) = &cache.wider else { return Ok(fastest) };
        let Some(lot) = self.quote_path(world, &limit, wider, &mut cache.wider_full)? else { return Ok(fastest) };
        let throughput = |lot: &Lot| lot.units / (lot.plan.arrival_minute() - lot.plan.departure_minute()).max(1) as f64;
        if fastest.as_ref().is_some_and(|first| throughput(first) >= throughput(&lot)) { return Ok(fastest); }
        Ok(Some(lot))
    }

    fn duties(&self, value: i64) -> i64 {
        self.destination.customs.duty_from(&self.origin.customs, self.origin.unit == self.destination.unit, value)
    }
}

#[cfg(test)]
pub(in crate::formal_bootstrap) mod tests;

type Premiums = BTreeMap<String, BTreeMap<String, i64>>;

// Protect the same weekly deficit that this warehouse would immediately
// try to buy back. Locally replaced goods still need only the spot buffer.
fn export_reserve(daily: f64, produced: f64, days: f64) -> f64 {
    SPOT_DAYS * daily + (days.min(7.) - SPOT_DAYS).max(0.) * (daily - produced).max(0.)
}

/// Scan distinct quoted centers once. A reverse search shares the route costs across all goods.
/// Keep two days of spot stock. The longer buffer requires a 5% spread before freight.
/// Funded wholesale orders still need a positive margin after freight and duties.
pub(super) fn match_centers(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    orders: Option<&mut Vec<Offer>>, premiums: Option<&mut Premiums>, bids: Option<&mut Vec<Offer>>,
) {
    match_quotes(world, book, policy, None, None, orders, premiums, bids);
}

pub(super) fn current_premium(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy, center: &str, good: &str) -> i64 {
    let net = world.transport.network();
    let place = center.strip_prefix("market:center:").or_else(|| net.area_node(&book.nodes[center].unit));
    if !net.has_naval_restrictions() && net.restrictions().next().is_none()
        && !place.is_some_and(|place| policy.embargo_target(place)) { return 0; }
    #[cfg(test)] super::step::settlement_tests::count(1, 1);
    let mut premiums = BTreeMap::new();
    match_quotes(world, book, policy, Some(&BTreeSet::from([good])), Some(center), None, Some(&mut premiums), None);
    premiums.get(center).and_then(|goods| goods.get(good)).copied().unwrap_or(0)
}

pub(super) fn arrival_premiums(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    goods: &BTreeSet<&str>) -> Premiums {
    let mut premiums = BTreeMap::new();
    // A new supplier can change opportunity cost at every destination,
    // including destinations which had a premium before this delivery.
    match_quotes(world, book, policy, Some(goods), None, None, Some(&mut premiums), None);
    premiums
}

fn match_quotes(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    current_goods: Option<&BTreeSet<&str>>, only_target: Option<&str>,
    mut orders: Option<&mut Vec<Offer>>, mut premiums: Option<&mut Premiums>, mut bids: Option<&mut Vec<Offer>>,
) {
    let net = world.transport.network();
    let current = current_goods.map(|goods| world.macro_economy.district_commodities()
        .filter(|good| goods.contains(good.id)).collect::<Vec<_>>());
    // Keep the BTreeMap order through parallel filtering. Single-product
    // retail reads are small, so group adjacent centers into one job.
    let nodes: Vec<_> = book.nodes.iter().collect();
    let chunk = if only_target.is_some() { 64 } else { 8 };
    let centers: Vec<_> = nodes.into_par_iter().with_min_len(chunk).filter_map(|(key, node)| {
        // Residents without a finer census binding keep their existing domestic
        // quote and dispatch through the statistical market's registered area station.
        let place = key.strip_prefix("market:center:").or_else(|| net.area_node(&node.unit))?;
        let route = world.transport.freight_station(place)?;
        let quotes: Vec<_> = if let Some(goods) = &current {
            goods.iter().filter_map(|good| MarketBook::base_quote(world, key, node, good)
                .map(|quote| (good.id, Cow::Owned(quote)))).collect()
        } else {
            node.quotes.iter().map(|(good, quote)| (good.as_str(), Cow::Borrowed(quote.as_ref()))).collect()
        };
        (!quotes.is_empty() && world.transport.freight_unit(place) == Some(node.unit.as_str()))
            .then_some((key.as_str(), place, route, node, quotes))
    }).collect();
    // An idle named plant is a potential supplier. Only actual shelf stock
    // enters an executable freight offer.
    let mut named_outputs = BTreeSet::new();
    if bids.is_some() {
        for (plant, _) in world.industrial_plants() {
            let domestic = &world.macro_economy.markets()[&plant.polity].id;
            let center = book.plant_market(plant, domestic).unwrap_or(domestic);
            for good in plant.outputs.keys() {
                named_outputs.insert((center, good.as_str()));
            }
        }
    }
    let funded_only = world.macro_economy.last_settlement_hour() > 0 && bids.is_some();
    let demand = |center: &str, good: &str, opening: f64| {
        if !funded_only { opening }
        else { world.macro_economy.local[center].funded_daily_orders(good) }
    };
    let quote = |center: &str, good: &str, displayed| {
        world.macro_economy.local[center].goods[good].price_ticks_at(displayed) as f64 / PRICE_SCALE as f64
    };
    // Build the supply curve in parallel, then append suppliers in center ID
    // order. Equal delivered prices keep the first supplier in that order.
    let supply_rows: Vec<_> = centers.par_chunks(chunk).enumerate().map(|(group, slice)| {
        let mut rows = Vec::new();
        for (offset, (key, place, route, node, quotes)) in slice.iter().enumerate() {
            let index = group * chunk + offset;
            for (good, q) in quotes {
                let Some((_, days, liquidity)) = world.macro_economy.freight_terms(good) else { continue };
                let daily = demand(key, good, q.demand_units_per_day);
                let reserve = if funded_only { export_reserve(daily, q.production_units_per_day, days) }
                    else { SPOT_DAYS * daily };
                let supply = (q.allocated_stock_units - reserve).min(liquidity);
                let potential = bids.is_some() && node.population.annual_civilian_labor_hours > 0
                    && (q.production_units_per_day > 0.
                        || named_outputs.contains(&(*key, *good))
                        || world.macro_economy.commodity_index(good).is_some_and(|i| node.resources.produces(i)));
                if supply >= 1.0 || potential {
                    let ask = quote(key, good, q.unit_centimes);
                    let wholesale = if funded_only {
                        world.macro_economy.surplus_input_ask(key, good, ask, supply)
                    } else { ask };
                    rows.push((*good, (index, *place, *route, ask, wholesale, supply.max(0.), potential)));
                }
            }
        }
        rows
    }).collect();
    let mut sellers = BTreeMap::<_, Vec<_>>::new();
    for (good, row) in supply_rows.into_iter().flatten() {
        sellers.entry(good).or_default().push(row);
    }
    let origin_sensitive = net.has_naval_restrictions();
    let embargo_only = orders.is_none() && bids.is_none() && !origin_sensitive && net.restrictions().next().is_none();
    // Intern each stock address once. Most quotations never become a shipment.
    let endpoints: Vec<_> = if orders.is_none() && bids.is_none() { Vec::new() } else {
        centers.iter().map(|(key, place, _, node, _)| Arc::new(Endpoint {
            stock: (*key).into(), place: (*place).into(), unit: node.unit.clone(),
            customs: world.customs_endpoint(&node.unit, place),
        })).collect()
    };
    let inbound = (funded_only && premiums.is_none()).then(|| world.bulk_inbound());
    // Each destination sees the same immutable pre-auction book. Keep local
    // seller ties and append results in the original center ID order.
    let want_orders = orders.is_some();
    let want_bids = bids.is_some();
    let want_premiums = premiums.is_some();
    let match_target = |target_index: usize| {
        let (key, to, destination, _, quotes) = &centers[target_index];
        let mut orders = want_orders.then(Vec::new);
        let mut bids = want_bids.then(Vec::new);
        let mut premiums = want_premiums.then(Premiums::new);
        if only_target.is_some_and(|target| target != *key)
            || embargo_only && !policy.embargo_target(to) {
            return (orders, bids, premiums);
        }
        #[cfg(test)] if want_orders { super::step::settlement_tests::worker(1); }
        // A quote book is immutable for this pass. Share the reverse search
        // across goods, but keep origin-specific access under a blockade.
        let rates = |modes, nominal| world.transport.freight_rates(*destination, modes, nominal);
        let mut live = None;
        let mut by_source = vec![None; centers.len()];
        let mut nominal = None;
        for (good, q) in quotes {
            let Some(sources) = sellers.get(good) else { continue };
            let (mass, days, liquidity) = world.macro_economy.freight_terms(good).expect("freight supplier");
            // Residents and workshops need an immediate reserve. Only the part not
            // replenished by local production needs imports over the catalogue horizon.
            let spot_days = days.min(SPOT_DAYS);
            let funded = demand(key, good, q.demand_units_per_day);
            let daily_deficit = (funded - q.production_units_per_day).max(0.);
            let target = spot_days * funded + (days - spot_days) * daily_deficit;
            let need = (target - q.allocated_stock_units).min(liquidity);
            if need < 1.0 { continue; }
            // All spot, industrial and ordinary lots are bounded by need.
            // A fully covered order cannot buy another whole unit.
            if let Some(inbound) = &inbound {
                let incoming = inbound.get(&((*key).to_owned(), (*good).to_owned())).copied().unwrap_or_default();
                if need - incoming < 1. { continue; }
            }
            let local_price = quote(key, good, q.unit_centimes);
            // A recurring, funded material requirement can pay a delivered
            // price above the ordinary quote up to its real operating margin.
            let industrial = if orders.is_some() {
                world.macro_economy.industrial_freight_bid(key, good)
                    .filter(|&(_, bid)| bid >= local_price)
                    .and_then(|(daily, bid)| {
                        let restock = (daily * days.min(7.) - q.allocated_stock_units).min(need);
                        (restock >= 1.).then_some((restock, bid))
                    })
            } else { None };
            // The same weekly wholesale window applies to funded retail and
            // workshop replenishment. Neither can exceed spot without a factory bid.
            let restock = if funded_only {
                (funded * days.min(7.) - q.allocated_stock_units).min(need)
            } else { 0. };
            let mut open_saving = 0.0_f64;
            let mut normal_saving = 0.0_f64;
            let mut best: Option<(f64, Offer)> = None;
            let offset = world.macro_economy.commodity_index(good).unwrap() * centers.len();
            for &(index, from, route, ask, wholesale, supply, potential) in sources {
                let ordinary = ask * 1.05 <= local_price;
                let available = restock >= 1. && supply >= 1. && wholesale < local_price;
                if from == *to || !ordinary && industrial.is_none() && !available { continue; }
                // Economic sanctions decide whether these parties may trade. Only
                // the transport network's actual naval control closes sea routes.
                let modes = ModeSet::ALL;
                let cost = |rate: u64| ask + mass.tonnes(1.) * rate as f64;
                let saving = |route: &crate::transport::operations::FreightAccess| {
                    let volume = need.min(supply).min(mass.units_fitting(route.slots));
                    (local_price - cost(route.fare)).max(0.) * (volume / need)
                };
                if premiums.is_some() {
                    if let Some(rate) = nominal.get_or_insert_with(|| rates(ModeSet::ALL, true))[route].as_ref() {
                        normal_saving = normal_saving.max(saving(rate));
                    }
                }
                let access = by_source[index].get_or_insert_with(|| {
                    if !policy.is_empty() && policy.access(from, to).embargo { return None; }
                    if origin_sensitive {
                        world.transport.freight_rates_from(route, *destination, modes, false)[route]
                    } else {
                        live.get_or_insert_with(|| rates(modes, false))[route]
                    }
                });
                let Some(rate) = access.as_ref() else { continue };
                let landed = cost(rate.fare);
                open_saving = open_saving.max(saving(rate));
                if orders.is_none() && bids.is_none() { continue; }
                let route_units = mass.units_fitting(rate.slots);
                let offer = |price, bid, quantity| Offer {
                    source: offset + index, target: offset + target_index, pair: target_index * centers.len() + index,
                    origin: Arc::clone(&endpoints[index]), destination: Arc::clone(&endpoints[target_index]),
                    good: (*good).into(), modes, ask: price, bid,
                    margin: bid - price - mass.tonnes(1.) * rate.fare as f64, supply, need: quantity,
                    minutes: rate.minutes, route_units,
                };
                if available && industrial.is_none_or(|(quantity, _)| quantity < restock)
                    && local_price - wholesale - mass.tonnes(1.) * rate.fare as f64 > 0. {
                    if let Some(list) = orders.as_mut() {
                        list.push(offer(wholesale, local_price, restock));
                    }
                }
                for (is_restock, (quantity, bid)) in industrial.into_iter().map(|o| (true, o))
                    .chain(ordinary.then_some((false, (need, local_price))))
                {
                    // New output must stand on its own prices. Surplus discounts
                    // can apply only to physical stock in an executable contract.
                    if potential && landed < bid && best.as_ref().is_none_or(|(cost,_)| landed < *cost) {
                        let candidate = offer(ask, bid, quantity);
                        let lot = quantity.min(route_units).floor();
                        if lot >= 1. {
                            let duty = candidate.duties((ask * lot).ceil() as i64);
                            let delivered = landed + duty as f64 / lot;
                            if delivered < bid && best.as_ref().is_none_or(|(cost,_)| delivered < *cost) {
                                best = Some((delivered, candidate));
                            }
                        }
                    }
                    if supply < 1. { continue; }
                    let price = if is_restock { wholesale } else { ask };
                    if price + mass.tonnes(1.) * rate.fare as f64 >= bid { continue; }
                    if let Some(list) = orders.as_mut() {
                        list.push(offer(price, bid, quantity));
                    }
                }
            }
            if let (Some((_, offer)), Some(list)) = (best, bids.as_mut()) {
                list.push(offer);
            }
            if normal_saving > open_saving {
                if let Some(changes) = premiums.as_mut() {
                    // A missing low-cost replenishment matters in proportion to the missing stock buffer.
                    let shortage = ((target - q.allocated_stock_units) / target).clamp(0., 1.);
                    let premium = ((normal_saving - open_saving) * shortage).ceil() as i64;
                    changes.entry((*key).into()).or_default().insert((*good).into(), premium);
                }
            }
        }
        (orders, bids, premiums)
    };
    let results: Vec<_> = if only_target.is_some() {
        centers.iter().position(|(key, ..)| Some(*key) == only_target)
            .map(match_target).into_iter().collect()
    } else {
        (0..centers.len()).into_par_iter().with_min_len(4).map(match_target).collect()
    };
    for (sales, restocks, changes) in results {
        if let (Some(out), Some(rows)) = (orders.as_mut(), sales) { out.extend(rows); }
        if let (Some(out), Some(rows)) = (bids.as_mut(), restocks) { out.extend(rows); }
        if let (Some(out), Some(rows)) = (premiums.as_mut(), changes) {
            for (center, goods) in rows { out.entry(center).or_default().extend(goods); }
        }
    }
}

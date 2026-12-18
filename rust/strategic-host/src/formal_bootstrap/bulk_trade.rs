//! Daily orders between distinct market catchments. Each reservation carries both physical stock endpoints.
use super::{market_party::BackgroundPool, administration::MarketBook, organization_diplomacy::TradeRestrictions, InitialWorld};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_macro::{Cargo, DailyBuyer, FreightMass, SettlementMode, PRICE_SCALE, QUANTITY_EPSILON, SPOT_DAYS},
    transport::{ModeSet, operations::{BulkRoute, Plan}},
};
use rayon::prelude::*;
use std::{borrow::Cow, collections::{BTreeMap, BTreeSet, BinaryHeap}, io, sync::Arc};

mod equipment;
pub(super) use equipment::EquipmentFreightQuote;
mod transfer;

type Inbound = BTreeMap<(String, String), f64>;

// One book per clearing. Every committed booking updates both horizons
// before downstream restock and merchant decisions.
#[derive(Clone, Default)]
pub(super) struct InboundBook {
    pub all: Inbound,
    pub soon: Inbound,
}

pub(super) fn uncovered(target: f64, urgent: f64, total: f64, near: f64) -> f64 {
    (target - total).max(urgent.min(target) - near).max(0.)
}

// Compare netback per catalogue unit. Each queued price starts as an
// upper bound. A real timetable quote can only lower it (whole slots,
// congestion and customs). Always re-quote after losing the first place.
struct Candidate {
    index: usize,
    ask: f64,
    net: f64,
    need: f64,
    spot: bool,
}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.spot.cmp(&other.spot)
            .then_with(|| self.net.total_cmp(&other.net))
            .then_with(|| other.ask.total_cmp(&self.ask))
            .then_with(|| other.index.cmp(&self.index))
    }
}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(other)) }
}
impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool { self.cmp(other).is_eq() }
}
impl Eq for Candidate {}

// Most candidates are never re-priced. Sort their immutable upper bounds
// once, then merge only the changed bids through a small priority queue.
struct Auction {
    initial: Vec<Candidate>,
    revised: BinaryHeap<Candidate>,
}

impl Auction {
    fn peek(&self) -> Option<&Candidate> { self.initial.last().max(self.revised.peek()) }

    fn pop(&mut self) -> Option<Candidate> {
        if self.initial.last() > self.revised.peek() { self.initial.pop() }
        else { self.revised.pop() }
    }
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

    // Use current shelves and route access before the shift. Nothing
    // carries across a save boundary or reserves a second cargo slot.
    pub(super) fn observe_replacement_costs(&mut self) {
        let Some(book) = self.administrative_market_book() else { return };
        if self.macro_economy.last_settlement_hour() == 0 { return; }
        let goods = self.macro_economy.local.par_iter().flat_map_iter(|(_, node)| {
            node.goods.iter().filter_map(|(id, stock)| {
                let orders = node.funded_daily_orders(id);
                (orders > stock.inventory && orders > stock.produced).then_some(id.as_str())
            })
        }).collect::<BTreeSet<_>>();
        let quotes = match_quotes(self, book, &self.trade_policy(), Some(&goods), None, None, None, None, None);
        for (center, good, cost) in quotes {
            self.macro_economy.note_replacement_cost(center, good, cost);
        }
    }

    pub(super) fn settle_market_orders(&mut self) -> io::Result<InboundBook> {
        #[cfg(test)] let _dt_5=crate::diag_timer::scope(5,(0) as usize);
        let now = self.clock.snapshot().total_minutes;
        let policy = self.trade_policy();
        self.hold_restricted_trade(&policy)?;
        self.macro_economy.retry_held(&mut self.transport, &mut self.ledger, now, &policy)?;
        self.transport.review_fleet(now, &mut self.macro_economy, &mut self.ledger)?;
        self.macro_economy.publish_service_requests(&self.ledger);
        self.refresh_administrative_markets();
        super::step::mark("policy_admin");
        let mut offers = Vec::new();
        let mut bids = Vec::new();
        let mut center_units = BTreeSet::new();
        let mut ordered = self.inbound_book();
        if let Some(book) = self.administrative_market_book() {
            for (key, _) in book.districts.values() {
                let node = &book.nodes[key];
                if !node.quotes.is_empty() { center_units.insert(node.unit.clone()); }
            }
            match_quotes(self, book, &policy, None, None, Some(&mut offers), None, Some(&mut bids), Some(&ordered));
        }
        // Both passes draw on the same warehouse orders and transport calendar.
        super::step::mark("match");
        self.aggregate_offers(&policy, &center_units, &ordered.soon, &mut offers);
        self.clear_offers(offers, &mut ordered)?;
        super::step::mark("dispatch");
        super::step::mark("shortages");
        self.place_restock_bids(bids, &ordered)?;
        self.macro_economy.close_reorders();
        self.transport.advance(now);
        Ok(ordered)
    }

    // Only solicit production for orders that could pay for a real departure
    // after the next clearing. Do not reserve the train or move money for a bid.
    fn place_restock_bids(&mut self, bids: Vec<Offer>, inbound: &InboundBook) -> io::Result<()> {
        #[cfg(test)] let _dt_6=crate::diag_timer::scope(6,(bids.len()) as usize);
        for node in self.macro_economy.local.values_mut() { node.export_bids.clear(); }
        let mut capital = BTreeMap::new();
        let mut budgets = BTreeMap::new();
        let mut imports = BTreeMap::new();
        let mut staples = BTreeMap::new();
        let mut reorders = BTreeMap::new();
        let next = self.clock.snapshot().total_minutes + MINUTES_PER_DAY;
        let machines = self.macro_economy.capital_bids(&self.ledger);
        for bid in bids {
            let key = (bid.destination.pool.stock.clone(), bid.good.as_ref().clone());
            let incoming = inbound.all.get(&key).copied().unwrap_or_default();
            // A full train or a blocked connection is not a production deficit.
            // Only ask for the part of the next lot not already on the shelf.
            let seller = &self.macro_economy.local[&bid.origin.pool.stock];
            let stock = &seller.goods[bid.good.as_str()];
            let (_, days, _) = self.macro_economy.freight_terms(&bid.good).expect("freight bid");
            let spare = (stock.inventory - export_reserve(seller.funded_daily_orders(&bid.good), stock.produced, days)).max(0.);
            // The warehouse target can span months. Commission only the
            // uncovered spot window or one shift's net replacement today.
            let buyer = &self.macro_economy.local[&bid.destination.pool.stock];
            let daily = buyer.funded_daily_orders(&bid.good);
            let stock = &buyer.goods[bid.good.as_str()];
            let near = inbound.soon.get(&key).copied().unwrap_or_default();
            let urgent = SPOT_DAYS * daily - stock.inventory;
            let assets = if bid.good.as_str() == "machinery" {
                machines.get(&key.0).copied().unwrap_or_default() - stock.inventory - incoming
            } else { 0. };
            let replenish = (daily - stock.produced).max(urgent - near).max(assets);
            let amount = uncovered(bid.need, urgent, incoming, near).min(bid.route_units).min(replenish) - spare;
            if amount < 0.001 { continue; }
            let cash = capital.entry(bid.destination.pool.stock.clone())
                .or_insert_with(|| self.macro_economy.local[&bid.destination.pool.stock].producer_cash.floor());
            let fees = budgets.entry(bid.destination.pool.unit.clone())
                .or_insert_with(|| self.macro_economy.trade_budget(&bid.destination.pool.unit, &self.ledger));
            let remaining = reorders.entry(bid.destination.pool.stock.clone())
                .or_insert_with(|| self.macro_economy.reorder_cash(&bid.destination.pool.stock));
            let staple = staples.entry((bid.destination.pool.unit.clone(), crate::formal_macro::staple_good(&bid.good)))
                .or_insert_with(|| self.macro_economy.staple_trade_budget(&bid.destination.pool.unit, &bid.good, &self.ledger));
            let budget = (*fees).saturating_add(*remaining).saturating_add(*staple).min(MAX_AMOUNT);
            if *cash < 1. || budget <= 0 { continue; }
            let Some(path) = self.transport.bulk_route(&bid.origin.place, &bid.destination.place, bid.modes) else { continue };
            let (mass, _, _) = self.macro_economy.freight_terms(&bid.good).expect("freight bid");
            let foreign = bid.destination.pool.unit != bid.origin.pool.unit;
            let drawer = imports.entry(bid.destination.pool.unit.clone())
                .or_insert_with(|| self.macro_economy.discretionary_import_budget(&bid.destination.pool.unit));
            let separate = if foreign { *drawer } else { MAX_AMOUNT };
            let limit = LotLimit { mass, amount, ask: bid.ask, capital: *cash, budget, separate, whole_units: false };
            let Some(lot) = limit.quote_at(self, &path, next, |value| bid.duties(value))? else { continue };
            if lot.plan.arrival_minute() > self.spot_cutoff() && lot.units > bid.need - incoming { continue; }
            if lot.landed as f64 >= bid.bid * lot.units { continue; }
            *cash -= lot.value as f64;
            let dedicated = lot.value.min(separate);
            if foreign { *drawer -= dedicated; }
            let preferred = (*staple).min(lot.landed - dedicated);
            *staple -= preferred;
            let shared = lot.landed - dedicated - preferred;
            let local = (shared - *fees).max(0).min(*remaining);
            *remaining -= local;
            *fees -= shared - local;
            *self.macro_economy.local.get_mut(&bid.origin.pool.stock).unwrap()
                .export_bids.entry(Arc::unwrap_or_clone(bid.good)).or_default() += lot.units;
        }
        Ok(())
    }

    #[cfg(test)]
    fn dispatch_center_offers(&mut self, offers: Vec<Offer>) -> io::Result<Inbound> {
        let mut book = self.inbound_book();
        self.clear_offers(offers, &mut book)?;
        Ok(book.all)
    }

    fn clear_offers(&mut self, offers: Vec<Offer>, book: &mut InboundBook) -> io::Result<()> {
        #[cfg(test)] let _dt_7=crate::diag_timer::scope(7,(offers.len()) as usize);
        #[cfg(test)] super::step::settlement_tests::count(2, offers.len());
        let carriers = self.bulk_carriers();
        // A catchment and its fallback station share the same stock and incoming cargo.
        let cutoff = self.spot_cutoff();
        let InboundBook { all: ordered, soon } = book;
        let (stocks, pairs) = offers.iter().fold((0, 0), |(stocks, pairs), o|
            (stocks.max(o.source.max(o.target) + 1), pairs.max(o.pair + 1)));
        let mut used = vec![0.; stocks];
        let mut incoming = vec![0.; used.len()];
        let mut near = vec![0.; used.len()];
        // Same stock indices as used/incoming. These are snapshots of the live
        // books, refreshed from the authoritative posting after every sale.
        let n = self.macro_economy.local.len();
        let mut inventory = vec![None; used.len()];
        let mut capital: Vec<_> = self.macro_economy.local.values().map(|m| m.producer_cash.floor()).collect();
        let mut targets = vec![None; used.len()];
        let mut queue = Vec::with_capacity(offers.len());
        // The heap compares (spot, netback, lower ask, original index),
        // equivalent to stable sorting all offers by ask before insertion.
        super::step::mark("prepare_auction");
        for (index, offer) in offers.iter().enumerate() {
            inventory[offer.source].get_or_insert_with(||
                self.macro_economy.local[&offer.origin.pool.stock].goods[offer.good.as_str()].inventory);
            let (daily, stock) = *targets[offer.target].get_or_insert_with(|| {
                let buyer = &self.macro_economy.local[&offer.destination.pool.stock];
                let key = (offer.destination.pool.stock.clone(), offer.good.as_ref().clone());
                incoming[offer.target] = ordered.get(&key).copied().unwrap_or_default();
                near[offer.target] = soon.get(&key).copied().unwrap_or_default();
                (buyer.funded_daily_orders(&offer.good), buyer.goods[offer.good.as_str()].inventory)
            });
            let due = incoming[offer.target];
            // Even a fractional tonne pays for at least one slot. The
            // reverse search minimizes fare across *all* open paths, so
            // neither a wider route nor a shorter lot can beat this floor.
            let timely = near[offer.target];
            let immediate = if offer.aggregate { offer.need } else { (SPOT_DAYS * daily - stock).min(offer.need) };
            if !offer.can_cover_fare(offer.supply.min(uncovered(offer.need, immediate, due, timely))) { continue; }
            let net = offer.ask + offer.margin;
            let fast = offer.minutes <= (SPOT_DAYS * MINUTES_PER_DAY as f64) as u64;
            if immediate > timely && (fast || due == timely) {
                queue.push(Candidate { index, ask: offer.ask, net, need: immediate, spot: true });
            }
            if offer.need > due && (offer.need > immediate || timely < due) {
                queue.push(Candidate { index, ask: offer.ask, net, need: offer.need, spot: false });
            }
        }
        // Freeze the plan against one pre-auction balance, once per
        // destination and good. No payment, supplier receipt, re-quote or
        // stock change can raise a sibling's allowance during this auction.
        let day = self.clock.current_day();
        #[cfg(test)] let _dt_55=crate::diag_timer::scope(55,(queue.len()) as usize);
        let mut buyers = BTreeMap::new();
        for candidate in &queue {
            let o = &offers[candidate.index];
            let d = &o.destination.pool;
            let covered = if candidate.spot { near[o.target] } else { incoming[o.target] };
            let requested = ((candidate.need - covered) * o.bid).ceil() as i64;
            buyers.entry(o.target).or_insert_with(|| DailyBuyer::request(day, &d.unit, &d.stock, &o.good))
                .consider(requested, o.origin.pool.unit != d.unit);
        }
        self.macro_economy.approve_buyers(day, &mut buyers, &self.ledger);
        #[cfg(test)] drop(_dt_55);
        let mut ab_keys = if *crate::diag_ab::OBS {
            Some(ab_read_targets(day,&offers,&queue))
        }else{None};
        queue.par_sort_unstable();
        let mut queue = Auction { initial: queue, revised: BinaryHeap::new() };
        super::step::mark("priorities");
        let mut paths = vec![DispatchPath::default(); pairs];
        let mut budgets = vec![None; self.macro_economy.local.len()];
        // Prepare primary quotes against one calendar. Merge repriced candidates
        // back into the live heap before taking the next item in the window.
        let mut phases = [std::time::Duration::ZERO; 4];
        while queue.peek().is_some() {
            let start = std::time::Instant::now();
            super::step::checkpoint()?;
            let mut batch = Vec::with_capacity(4096);
            for _ in 0..4096 {
                let Some(candidate) = queue.pop() else { break };
                let offer = &offers[candidate.index];
                let covered = if candidate.spot { near[offer.target] } else { incoming[offer.target] };
                let amount = (offer.supply - used[offer.source]).min(candidate.need - covered);
                let path = &mut paths[offer.pair];
                if !offer.can_cover_fare(amount) || (path.full && (!candidate.spot || path.wider_full)) { continue; }
                if path.primary.is_none() {
                    path.primary = self.transport.station_route(offer.origin.station, offer.destination.station, offer.modes, 1);
                }
                let budget = *budgets[offer.destination.budget_index]
                    .get_or_insert_with(|| self.macro_economy.trade_budget(&offer.destination.pool.unit, &self.ledger));
                batch.push((candidate, amount, budget));
            }
            // Collect distinct origin/load keys before price changes. Only
            // topology is shared. Recheck the live timetable in auction order.
            phases[0] += start.elapsed();
            let start = std::time::Instant::now();
            #[cfg(test)] let _dt_56=crate::diag_timer::scope(56,(batch.len()) as usize);
        let limits: Vec<_> = batch.par_iter().with_min_len(32).map(|(candidate, amount, budget)| {
                let offer = &offers[candidate.index];
                offer.limit(self, inventory[offer.source].unwrap(), capital[offer.target % n], *amount, *budget, &buyers[&offer.target])
            }).collect();
            #[cfg(test)] drop(_dt_56);
        let wide: Vec<_> = batch.par_iter().zip(&limits).with_min_len(32).filter_map(|((candidate, ..), limit)| {
                if !candidate.spot { return None; }
                let offer = &offers[candidate.index];
                let path = &paths[offer.pair];
                if path.wider_full || path.wider.is_some() { return None; }
                let route = path.primary.as_ref()?;
                let limit = limit.as_ref()?;
                if limit.mass.tonnes(limit.amount.min(limit.capital / limit.ask)) <= f64::from(route.ceiling) {
                    return None;
                }
                Some((candidate.index, (offer.origin.station, route.ceiling.saturating_add(1))))
            }).collect();
            self.transport.prepare_bulk_trees(&wide.iter().map(|&(_, key)| key).collect::<Vec<_>>());
            for (index, (_, load)) in wide {
                let offer = &offers[index];
                let path = &mut paths[offer.pair];
                if !path.wider_full && path.wider.is_none() {
                    path.wider = self.transport.station_route(offer.origin.station, offer.destination.station, offer.modes, load);
                    path.wider_full = path.wider.is_none();
                }
            }
            super::step::checkpoint()?;
            phases[1] += start.elapsed();
            let start = std::time::Instant::now();
            #[cfg(test)] let _dt_57=crate::diag_timer::scope(57,(batch.len()) as usize);
        let quotes: Vec<_> = batch.par_iter().zip(&limits).with_min_len(32).map(|((candidate, ..), limit)| {
                let offer = &offers[candidate.index];
                let path = &paths[offer.pair];
                let route = path.primary.as_ref()?;
                let limit = limit.as_ref()?;
                let compare = candidate.spot &&
                    limit.mass.tonnes(limit.amount.min(limit.capital / limit.ask)) > f64::from(route.ceiling);
                if compare && !path.wider_full && path.wider.is_none() { return None; }
                let (mut full, mut wider_full) = (path.full, path.wider_full);
                #[cfg(test)] super::step::settlement_tests::worker(2);
                let lot = offer.quote_routes(self, limit, route, &mut full,
                    path.wider.as_deref().filter(|_| compare), &mut wider_full);
                Some((lot, full, wider_full, compare))
            }).collect();
            #[cfg(test)] drop(_dt_57);
        phases[2] += start.elapsed();
            let start = std::time::Instant::now();
            #[cfg(test)] let _dt_58=crate::diag_timer::scope(58,(batch.len()) as usize);
        let mut touched = vec![false; budgets.len()];
            let mut sold = vec![false; used.len()];
            let mut occupied = vec![false; self.transport.line_count()];
            let mut pending = batch.into_iter().zip(quotes).peekable();
            while let Some(((next, ..), _)) = pending.peek() {
                let (mut candidate, prepared) = if queue.peek().is_some_and(|top| top > next) {
                    (queue.pop().unwrap(), None)
                } else {
                    let ((candidate, ..), prepared) = pending.next().unwrap();
                    // An absent route stays absent for the clearing. A failed
                    // lot limit can improve only if the buyer receives cash.
                    let offer = &offers[candidate.index];
                    if prepared.is_none() && !touched[offer.destination.budget_index] {
                        if let Some(keys)=&mut ab_keys {
                            if let Some(r)=keys.remove(&(candidate.index,candidate.spot)) {
                                offer.ab_trace(self,&candidate,&paths[offer.pair],inventory[offer.source].unwrap(),capital[offer.target%n],used[offer.source],incoming[offer.target],near[offer.target],cutoff,&buyers[&offer.target],r)?;
                            }
                        }
                        continue;
                    }
                    (candidate, prepared)
                };
                let offer = &offers[candidate.index];
                let path = &mut paths[offer.pair];
                if path.full && (!candidate.spot || path.wider_full) { continue; }
                if let Some(keys)=&mut ab_keys {
                    if let Some(r)=keys.remove(&(candidate.index,candidate.spot)) {
                        offer.ab_trace(self,&candidate,path,inventory[offer.source].unwrap(),capital[offer.target%n],used[offer.source],incoming[offer.target],near[offer.target],cutoff,&buyers[&offer.target],r)?;
                    }
                }
                let result = if let Some((lot, full, wider_full, _)) = prepared.filter(|(_, _, _, compare)| {
                    let clean = |p: &BulkRoute| p.lines.iter().all(|&i| !occupied[i]);
                    !sold[offer.source] && !touched[offer.destination.budget_index]
                        && clean(path.primary.as_ref().unwrap())
                        && (!*compare || path.wider.as_deref().is_none_or(clean))
                }) {
                    path.full |= full;
                    path.wider_full |= wider_full;
                    lot?
                } else {
                    let covered = if candidate.spot { near[offer.target] } else { incoming[offer.target] };
                    let amount = (offer.supply - used[offer.source]).min(candidate.need - covered);
                    let budget = *budgets[offer.destination.budget_index]
                        .get_or_insert_with(|| self.macro_economy.trade_budget(&offer.destination.pool.unit, &self.ledger));
                    let Some(limit) = offer.limit(self, inventory[offer.source].unwrap(), capital[offer.target % n], amount, budget, &buyers[&offer.target]) else { continue };
                    offer.quote_stock(self, limit, candidate.spot, path)?
                };
                #[cfg(test)] super::step::settlement_tests::count(3, 1);
                let Some(Lot { units, value, landed, plan }) = result else { continue };
                // A nominally fast route can queue behind earlier bookings.
                // Only a timely departure can exceed the net warehouse target.
                let timely = plan.arrival_minute() <= cutoff;
                if !timely && units > offer.need - incoming[offer.target] { continue; }
                candidate.net = offer.bid - (landed - value) as f64 / units;
                if queue.peek().is_some_and(|next| next > &candidate)
                    || pending.peek().is_some_and(|((next, ..), _)| next > &candidate) {
                    queue.revised.push(candidate);
                    continue;
                }
                sold[offer.source] = true;
                touched[offer.origin.budget_index] = true;
                touched[offer.destination.budget_index] = true;
                for path in path.primary.iter().chain(path.wider.iter()) {
                    if std::ptr::eq(path.route.as_ref(), plan.route()) {
                        for &i in &path.lines { occupied[i] = true; }
                    }
                }
                #[cfg(test)] super::step::settlement_tests::count(4, 1);
                let plan = assign_carrier(plan, &carriers);
                if self.clock.current_day()<=35 {
                    let d=&offer.destination.pool;
                    let e=&self.macro_economy;
                    let m=&e.markets()[&d.unit];
                    let a=self.ledger.default_account(&m.id);
                    let b=e.trade_budget(&d.unit,&self.ledger);
                    let st=e.staple_trade_budget(&d.unit,&offer.good,&self.ledger);
                    let re=e.reorder_cash(&d.stock);
                    let im=e.discretionary_import_budget(&d.unit);
                    crate::diag_ab::log("accepted",format_args!("{},{},{},{},{},{},{},{},{units},{value},{},{},{},{},{},{b},{st},{re},{im},{}", self.clock.current_day(), offer.origin.pool.stock,d.stock,offer.good,offer.origin.pool.unit,d.unit,crate::formal_ledger::Ledger::market_account_id(&m.id),candidate.spot,plan.fare_centimes(),landed-value-plan.fare_centimes(),a.as_ref().map_or(0,|x|x.cash),a.as_ref().map_or(0,|x|x.reserved),capital[offer.target%n],plan.arrival_minute()));
                }
                let origin = &offer.origin.pool.unit;
                let receiver = &offer.destination.pool.unit;
                let centers = (!offer.aggregate).then(|| [offer.origin.place.clone(), offer.destination.place.clone()]);
                let places = centers.as_ref().map(|[a, b]| (a.as_str(), b.as_str()));
                let duties = self.import_duties(origin, receiver, places, value);
                if crate::formal_ledger::Ledger::import_quote_total(&duties)? != landed - value - plan.fare_centimes() {
                    return Err(crate::formal_save::invalid("customs terms changed during quote"));
                }
                let cargo = Cargo { origin, receiver, commodity: &offer.good, units, centers,
                    stock_markets: (!offer.aggregate).then(|| [offer.origin.pool.stock.clone(), offer.destination.pool.stock.clone()]) };
                self.macro_economy.dispatch_order(cargo, plan, SettlementMode::OpenMarket, value,
                    &mut self.transport, &mut self.ledger, self.clock.snapshot().total_minutes,
                    Some(duties), buyers.get_mut(&offer.target))?;
                budgets[offer.destination.budget_index] = None;
                budgets[offer.origin.budget_index] = None;
                let seller = &self.macro_economy.local[&offer.origin.pool.stock];
                inventory[offer.source] = Some(seller.goods[offer.good.as_str()].inventory);
                capital[offer.source % n] = seller.producer_cash.floor();
                capital[offer.target % n] = self.macro_economy.local[&offer.destination.pool.stock].producer_cash.floor();
                used[offer.source] += units;
                incoming[offer.target] += units;
                let key = (offer.destination.pool.stock.clone(), offer.good.as_ref().clone());
                if timely {
                    near[offer.target] += units;
                    soon.insert(key.clone(), near[offer.target]);
                }
                ordered.insert(key, incoming[offer.target]);
            }
            #[cfg(test)] drop(_dt_58);
        phases[3] += start.elapsed();
        }
        for (label, elapsed) in ["dispatch_primary", "dispatch_wider", "quote_routes", "commit_auction"].into_iter().zip(phases) {
            crate::runtime_perf::stage(self.clock.snapshot().total_minutes - 15, label, elapsed);
        }
        #[cfg(test)]
        eprintln!("auction day={} primary/wider/quote/commit_ms={:.3?}", self.clock.current_day(),
            phases.map(|d| d.as_secs_f64() * 1000.));
        Ok(())
    }

    #[cfg(test)]
    fn dispatch_shortages(&mut self, policy: &TradePolicy, center_units: &BTreeSet<String>,
        inbound: &mut Inbound) -> io::Result<()> {
        let mut offers = Vec::new();
        self.aggregate_offers(policy, center_units, &self.inbound_book().soon, &mut offers);
        *inbound = self.dispatch_center_offers(offers)?;
        Ok(())
    }

    fn aggregate_offers(&self, policy: &TradePolicy, center_units: &BTreeSet<String>,
        inbound: &Inbound, offers: &mut Vec<Offer>) {
        #[cfg(test)] let _dt_8=crate::diag_timer::scope(8,(0) as usize);
        let indices = self.stock_indices();
        let stations: BTreeMap<_, _> = self.macro_economy.markets().iter().filter_map(|(unit, market)| {
            let place = self.transport.network().area_node(unit)?;
            let terminal = Arc::new(Endpoint {
                budget_index: indices[market.id.as_str()], station: self.transport.freight_station(place)?,
                pool: BackgroundPool { stock: market.id.clone(), unit: unit.clone() }, place: place.into(),
                customs: self.customs_endpoint(unit, ""),
            });
            Some((unit, (terminal, self.transport.freight_station(place)?)))
        }).collect();
        let mut sellers = BTreeMap::<&str, Vec<_>>::new();
        for (&unit, (origin, station)) in &stations {
            let node = &self.macro_economy.local[&origin.pool.stock];
            for (id, stock) in &node.goods {
                let supply = self.macro_economy.aggregate_surplus(unit, id);
                if supply < 0.001 { continue; }
                let posted = stock.unit_price();
                let ask = if self.macro_economy.last_settlement_hour() > 0 {
                    self.macro_economy.surplus_input_ask(&origin.pool.stock, id, posted, supply)
                } else { posted };
                sellers.entry(id).or_default().push((origin, *station, supply, ask));
            }
        }
        let n = indices.len();
        let first = offers.iter().map(|o| o.pair + 1).max().unwrap_or_default();
        let machines = self.macro_economy.capital_bids(&self.ledger);
        let covering = (!machines.is_empty()).then(|| self.inbound_book().all);
        for (&unit, (destination, station)) in &stations {
            let target = &destination.pool.stock;
            if (self.macro_economy.trade_budget(unit, &self.ledger) == 0
                && self.macro_economy.reorder_cash(target) == 0
                && self.macro_economy.any_staple_budget(unit, &self.ledger) == 0)
                || self.macro_economy.local[target].producer_cash < 1. { continue; }
            // The ordinary fallback uses only nearby arrivals. A capital
            // plan also waits for its distant shipment rather than reordering.
            let mut lots = machines.get(target).copied().unwrap_or_default();
            if lots > 0. {
                let key = (target.clone(), "machinery".to_owned());
                let total = covering.as_ref().and_then(|m| m.get(&key)).copied().unwrap_or_default();
                lots = (lots - (total - inbound.get(&key).copied().unwrap_or_default()).max(0.)).max(0.);
            }
            for (good, remaining, mass) in self.macro_economy.aggregate_shortages(unit, inbound, lots) {
                let Some(origins) = sellers.get(good.as_str()) else { continue };
                let bid = self.macro_economy.local[target].goods[&good].unit_price();
                let need = remaining + inbound.get(&(target.clone(), good.clone())).copied().unwrap_or_default();
                let offset = self.macro_economy.commodity_index(&good).unwrap() * n;
                for &(origin, source, supply, ask) in origins {
                    if origin.pool.unit == *unit || ask >= bid
                        || center_units.contains(unit) && center_units.contains(&origin.pool.unit) { continue; }
                    let Some(modes) = policy.modes(&origin.pool.unit, unit, None) else { continue };
                    let Some(rate) = self.transport.freight_rates_from(source, *station, modes, false)[source] else { continue };
                    let margin = bid - ask - rate.fare as f64 * mass.tonnes(1.);
                    if margin <= 0. { continue; }
                    let a = indices[origin.pool.stock.as_str()];
                    let b = indices[target.as_str()];
                    offers.push(Offer {
                        source: offset + a, target: offset + b, pair: first + b * n + a,
                        aggregate: true, origin: Arc::clone(origin), destination: Arc::clone(destination),
                        good: Arc::new(good.clone()), mass, modes, ask, bid, margin, supply, need,
                        duty_bp: destination.customs.uniform_rate(&origin.customs, false),
                        fare_floor: rate.fare, minutes: rate.minutes, route_units: mass.units_fitting(rate.slots),
                    });
                }
            }
        }
    }

    fn stock_indices(&self) -> BTreeMap<&str, usize> {
        self.macro_economy.local.keys().enumerate().map(|(i,k)| (k.as_str(),i)).collect()
    }

    pub(super) fn spot_cutoff(&self) -> i64 {
        self.clock.snapshot().total_minutes + (SPOT_DAYS * MINUTES_PER_DAY as f64) as i64
    }

    #[cfg(test)]
    fn bulk_inbound(&self) -> Inbound { self.inbound_book().all }

    pub(super) fn inbound_book(&self) -> InboundBook { self.inbound_by(self.spot_cutoff()) }

    fn inbound_by(&self, cutoff: i64) -> InboundBook {
        #[cfg(test)] let _dt_9=crate::diag_timer::scope(9,(0) as usize);
        let mut orders = InboundBook::default();
        for row in self.macro_economy.fulfillable_shipments() {
            let eta = row.carriage.as_ref().map_or_else(|| row.arrival_hour.saturating_mul(60), |c| c.arrival_minute);
            let key = (self.macro_economy.receiving_market(row), row.commodity.clone());
            if eta <= cutoff { *orders.soon.entry(key.clone()).or_default() += row.units; }
            *orders.all.entry(key).or_default() += row.units;
        }
        self.add_arbitrage_inbound(&mut orders.all, i64::MAX);
        self.add_arbitrage_inbound(&mut orders.soon, cutoff);
        orders
    }
}

struct LotLimit {
    mass: FreightMass,
    amount: f64,
    ask: f64,
    // Internal transfers do not settle a second goods leg; imports must
    // fund the price too, except the part covered by dedicated specie.
    separate: i64,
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
    #[cfg(test)]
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
        let scale = if self.whole_units { 1. } else { 1000. };
        // Multiplication can round the float just below a milli-unit up to
        // the next integer. Never invoice more than the physical inventory.
        let mut high = (limit * scale).floor() as u64;
        if high as f64 / scale > limit { high = high.saturating_sub(1); }
        if high == 0 { return Ok(None); }
        let desired = high as f64 / scale;
        // Binary search can visit the same whole-slot load many times.
        // The calendar is immutable for the duration of this quotation.
        let mut last: Option<(u32, Option<Plan>)> = None;
        let mut quote = |units: f64, take_plan: bool| -> io::Result<Option<Lot>> {
            if *full || units > limit { return Ok(None); }
            let value = (units * self.ask).ceil() as i64;
            if value as f64 > self.capital || value > MAX_AMOUNT { return Ok(None); }
            let slots = self.mass.slots(units)?;
            if last.as_ref().is_none_or(|(load, _)| *load != slots) {
                last = Some((slots, world.transport.quote_bulk(path, slots, now, latest).ok()));
            }
            let Some(plan) = &last.as_ref().unwrap().1 else {
                // This clearing only adds reservations. A failed one-slot
                // departure rules out every load on this path until tomorrow.
                // Never cache a price, buyer budget or duty rejection.
                if slots == 1 { *full = true; }
                return Ok(None);
            };
            // Duties are assessed and paid through the ledger on arrival.
            let fees = plan.fare_centimes().saturating_add(duties(value));
            let landed = value.saturating_add(fees);
            if landed - value.min(self.separate) > self.budget || landed > MAX_AMOUNT { return Ok(None); }
            let plan = if take_plan { last.take().unwrap().1.unwrap() } else { plan.clone() };
            Ok(Some(Lot { units, value, landed, plan }))
        };
        if let Some(lot) = quote(desired, true)? { return Ok(Some(lot)); }
        if high <= 1 { return Ok(None); }
        // A full connection can rule out every load for this departure day.
        let Some(smallest) = quote(1. / scale, false)? else { return Ok(None) };
        let mut low = 1;
        let mut best = Some(smallest);
        while high > low + 1 {
            let mid = low + (high - low) / 2;
            if let Some(lot) = quote(mid as f64 / scale, false)? {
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
    budget_index: usize,
    station: usize,
    pool: BackgroundPool,
    place: String,
    customs: super::finance::CustomsEndpoint,
}

#[cfg_attr(test, derive(Clone))]
pub(super) struct Offer {
    source: usize, target: usize, pair: usize, aggregate: bool,
    origin: Arc<Endpoint>, destination: Arc<Endpoint>, good: Arc<String>, mass: FreightMass,
    modes: ModeSet, ask: f64, bid: f64, margin: f64, supply: f64, need: f64,
    duty_bp: Option<u16>, fare_floor: u64, minutes: u64, route_units: f64,
}

#[derive(Default, Clone)]
struct DispatchPath {
    primary: Option<Arc<BulkRoute>>,
    full: bool,
    wider: Option<Arc<BulkRoute>>,
    wider_full: bool,
}

// Profit before timetable congestion is bounded by an affine spread
// minus fare * max(1, tonnes). Its maximum lies at zero, one full slot
// or the offered amount. Use zero duty as a lower bound for split customs.
// Allow a centime for rounded-down duties and slack for floating-point error.
fn can_pay_freight(amount: f64, ask: f64, bid: f64, mass: FreightMass, fare: u64, bp: Option<u16>) -> bool {
    if amount < 0.001 { return false; }
    let fare = fare as f64;
    let slack = 2. + 16. * f64::EPSILON * ((bid + ask) * amount + fare);
    let spread = bid - ask - ask * f64::from(bp.unwrap_or(0)) / 10_000.;
    let first = spread.max(0.) * amount.min(mass.units_fitting(1));
    first + slack >= fare || spread * amount + slack >= fare * mass.tonnes(amount).max(1.)
}

impl Offer {
    fn can_cover_fare(&self, amount: f64) -> bool {
        can_pay_freight(amount, self.ask, self.bid, self.mass, self.fare_floor, self.duty_bp)
    }

    fn limit(&self, world: &InitialWorld, inventory: f64, capital: f64, amount: f64, budget: i64,
        buyer: &DailyBuyer) -> Option<LotLimit> {
        let amount = amount.min(inventory);
        if !self.can_cover_fare(amount) { return None; }
        let d = &self.destination.pool;
        let (budget, separate) = buyer.limits(self.origin.pool.unit == d.unit, budget,
            world.macro_economy.staple_trade_budget(&d.unit, &self.good, &world.ledger),
            world.macro_economy.reorder_cash(&d.stock),
            world.macro_economy.discretionary_import_budget(&d.unit));
        let capital = buyer.receiving_cap(capital);
        if capital < 1. || budget <= 0 { return None; }
        Some(LotLimit { mass: self.mass, amount, ask: self.ask, capital, budget, separate, whole_units: false })
    }

    fn quote_path(&self, world: &InitialWorld, limit: &LotLimit, route: &BulkRoute, full: &mut bool) -> io::Result<Option<Lot>> {
        if *full { return Ok(None); }
        let units = limit.amount.min(limit.capital / limit.ask).min(limit.mass.units_fitting(route.ceiling));
        if !can_pay_freight(units, self.ask, self.bid, self.mass, route.route.cost_units, self.duty_bp) { return Ok(None); }
        let now = world.clock.snapshot().total_minutes;
        let lot = limit.quote_departure(world, route, now, |value| self.duties(value), full)?;
        Ok(lot.filter(|lot| (lot.landed as f64) < self.bid * lot.units))
    }

    fn quote_stock(&self, world: &mut InitialWorld, limit: LotLimit, unfilled: bool, cache: &mut DispatchPath) -> io::Result<Option<Lot>> {
        #[cfg(test)] let _dt_11=crate::diag_timer::scope(11,(0) as usize);
        if cache.primary.is_none() {
            cache.primary = world.transport.bulk_route(&self.origin.place, &self.destination.place, self.modes);
        }
        let Some(path) = cache.primary.as_ref() else { return Ok(None) };

        // Search once above the narrowest leg, not once for each possible
        // order size. Both paths must clear real slots, capital and customs.
        let units = limit.amount.min(limit.capital / limit.ask);
        let compare = unfilled && limit.mass.tonnes(units) > f64::from(path.ceiling);
        if compare && !cache.wider_full && cache.wider.is_none() {
            cache.wider = world.transport.bulk_route_for_load(&self.origin.place, &self.destination.place, self.modes, path.ceiling.saturating_add(1));
            cache.wider_full = cache.wider.is_none();
        }
        self.quote_routes(world, &limit, path, &mut cache.full,
            cache.wider.as_deref().filter(|_| compare), &mut cache.wider_full)
    }

    fn quote_routes(&self, world: &InitialWorld, limit: &LotLimit, path: &BulkRoute, full: &mut bool,
        wider: Option<&BulkRoute>, wider_full: &mut bool) -> io::Result<Option<Lot>> {
        let primary = self.quote_path(world, limit, path, full)?;
        let Some(wider) = wider else { return Ok(primary) };
        let Some(lot) = self.quote_path(world, limit, wider, wider_full)? else { return Ok(primary) };
        let fees = |lot: &Lot| (lot.landed - lot.value) as f64 / lot.units;
        if primary.as_ref().is_some_and(|first| fees(first) <= fees(&lot)) { return Ok(primary); }
        Ok(Some(lot))
    }

    fn duties(&self, value: i64) -> i64 {
        if let Some(rate) = self.duty_bp { return super::finance::CustomsEndpoint::duty(value, rate); }
        self.destination.customs.duty_from(&self.origin.customs, self.origin.pool.unit == self.destination.pool.unit, value)
    }
}

#[cfg(test)]
pub(in crate::formal_bootstrap) mod tests;

type Premiums = BTreeMap<String, BTreeMap<String, i64>>;

// Protect the same weekly deficit that this warehouse would immediately
// try to buy back. Locally replaced goods still need only the spot buffer.
pub(super) fn export_reserve(daily: f64, produced: f64, days: f64) -> f64 {
    SPOT_DAYS * daily + (days.min(7.) - SPOT_DAYS).max(0.) * (daily - produced).max(0.)
}

/// Scan distinct quoted centers once. A reverse search shares the route costs across all goods.
/// Keep the local reserve. Use actual delivered cost to qualify any positive spread.
/// Funded wholesale orders still need a positive margin after freight and duties.
pub(super) fn match_centers(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    orders: Option<&mut Vec<Offer>>, premiums: Option<&mut Premiums>, bids: Option<&mut Vec<Offer>>,
) {
    match_quotes(world, book, policy, None, None, orders, premiums, bids, None);
}

pub(super) fn current_premium(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy, center: &str, good: &str) -> i64 {
    let net = world.transport.network();
    let place = center.strip_prefix("market:center:").or_else(|| net.area_node(&book.nodes[center].unit));
    if !net.has_naval_restrictions() && net.restrictions().next().is_none()
        && !place.is_some_and(|place| policy.embargo_target(place)) { return 0; }
    #[cfg(test)] super::step::settlement_tests::count(1, 1);
    let mut premiums = BTreeMap::new();
    match_quotes(world, book, policy, Some(&BTreeSet::from([good])), Some(center), None, Some(&mut premiums), None, None);
    premiums.get(center).and_then(|goods| goods.get(good)).copied().unwrap_or(0)
}

pub(super) fn arrival_premiums(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    goods: &BTreeSet<&str>) -> Premiums {
    let mut premiums = BTreeMap::new();
    // A new supplier can change opportunity cost at every destination,
    // including destinations which had a premium before this delivery.
    match_quotes(world, book, policy, Some(goods), None, None, Some(&mut premiums), None, None);
    premiums
}

fn match_quotes(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    current_goods: Option<&BTreeSet<&str>>, only_target: Option<&str>,
    mut orders: Option<&mut Vec<Offer>>, mut premiums: Option<&mut Premiums>, mut bids: Option<&mut Vec<Offer>>,
    existing_inbound: Option<&InboundBook>,
) -> Vec<(String, String, f64)> {
        #[cfg(test)] let _dt_10=crate::diag_timer::scope(10,(0) as usize);
    let mut replacement_quotes = Vec::new();
    let pricing = orders.is_none() && premiums.is_none() && bids.is_none();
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
    let mut potential_outputs = BTreeSet::new();
    if bids.is_some() {
        // An idle workshop can receive a forward order if its own inputs
        // can cover a profitable start. It still has to produce before dispatch.
        let workshops: Vec<_> = centers.par_iter().map(|&(center, ..)| {
            let mut outputs = Vec::new();
            let seller = &world.macro_economy.local[center];
            for recipe in crate::formal_population::workforce::production_recipes() {
                if recipe.inputs.is_empty() { continue; }
                // Qualify a joint process for each export separately. Only
                // existing local orders can cover its other outputs.
                for out in &recipe.outputs {
                    let price = seller.goods[&out.commodity_id].unit_price();
                    let inputs = recipe.inputs.iter().map(|item| {
                        let stock = seller.goods[&item.commodity_id];
                        if stock.inventory < item.units / out.units { return f64::INFINITY; }
                        stock.input_price() * item.units
                    }).sum::<f64>();
                    let other = recipe.outputs.iter().filter(|p| p.commodity_id != out.commodity_id)
                        .map(|p| {
                            let row = seller.goods[&p.commodity_id];
                            let need = (seller.funded_daily_orders(&p.commodity_id) - row.inventory).max(0.);
                            row.unit_price() * p.units.min(need * out.units)
                        }).sum::<f64>();
                    if inputs < price * out.units + other && seller.producer_cash >= price {
                        outputs.push((center, out.commodity_id.as_str()));
                    }
                }
            }
            outputs
        }).collect();
        potential_outputs.extend(workshops.into_iter().flatten());
        for (plant, _) in world.industrial_plants() {
            let domestic = &world.macro_economy.markets()[&plant.polity].id;
            let center = book.plant_market(plant, domestic).unwrap_or(domestic);
            for good in plant.outputs.keys() {
                potential_outputs.insert((center, good.as_str()));
            }
        }
    }
    let funded_only = world.macro_economy.last_settlement_hour() > 0 && (pricing || bids.is_some());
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
                // Fresh output commissioned at a funded delivered bid must be
                // saleable even if the general warehouse buffer isn't full.
                let commissioned = world.macro_economy.local[*key].export_bids.get(*good)
                    .copied().unwrap_or_default().min(q.production_units_per_day);
                let supply = (q.allocated_stock_units - reserve).max(commissioned)
                    .min(q.allocated_stock_units).min(liquidity);
                let potential = bids.is_some() && node.population.annual_civilian_labor_hours > 0
                    && (q.production_units_per_day > 0.
                        || potential_outputs.contains(&(*key, *good))
                        || world.macro_economy.commodity_index(good).is_some_and(|i| node.resources.produces(i)));
                if supply >= 0.001 || potential {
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
    let indices = world.stock_indices();
    let center_indices: Vec<_> = centers.iter().map(|(k, ..)| indices[*k]).collect();
    let origin_sensitive = net.has_naval_restrictions();
    let embargo_only = !pricing && orders.is_none() && bids.is_none() && !origin_sensitive && net.restrictions().next().is_none();
    // Intern each stock address once. Most quotations never become a shipment.
    let endpoints: Vec<_> = if !pricing && orders.is_none() && bids.is_none() { Vec::new() } else {
        // Tax holidays and jurisdiction can change during the day. Cache
        // rates per immutable clearing pass, never across a policy change.
        centers.par_iter().map_init(BTreeMap::new, |rates, (key, place, station, node, _)| Arc::new(Endpoint {
            budget_index: indices[world.macro_economy.markets()[&node.unit].id.as_str()], station: *station,
            pool: BackgroundPool { stock: (*key).into(), unit: node.unit.clone() }, place: (*place).into(),
            customs: world.cached_customs_endpoint(&node.unit, place, rates),
        })).collect()
    };
    let inbound = (funded_only && premiums.is_none()).then(|| existing_inbound
        .map(Cow::Borrowed).unwrap_or_else(|| Cow::Owned(world.inbound_book())));
    // Each destination sees the same immutable pre-auction book. Keep local
    // seller ties and append results in the original center ID order.
    let want_orders = orders.is_some();
    let machines = if want_orders { world.macro_economy.capital_bids(&world.ledger) } else { BTreeMap::new() };
    let want_bids = bids.is_some();
    let want_premiums = premiums.is_some();
    let match_target = |target_index: usize| {
        let (key, to, destination, _, quotes) = &centers[target_index];
        let mut orders = want_orders.then(Vec::new);
        let mut bids = want_bids.then(Vec::new);
        let mut premiums = want_premiums.then(Premiums::new);
        let mut replacements = Vec::new();
        if only_target.is_some_and(|target| target != *key)
            || embargo_only && !policy.embargo_target(to) {
            return (orders, bids, premiums, replacements);
        }
        #[cfg(test)] if want_orders { super::step::settlement_tests::worker(1); }
        // A quote book is immutable for this pass. Share the reverse search
        // across goods, but keep origin-specific access under a blockade.
        let rates = |modes, nominal| world.transport.freight_rates(*destination, modes, nominal);
        let mut live = None;
        let mut by_source = vec![None; centers.len()];
        let mut duty_rates = vec![None; centers.len()];
        let mut nominal = None;
        for (good, q) in quotes {
            let Some(sources) = sellers.get(good) else { continue };
            let (mass, days, liquidity) = world.macro_economy.freight_terms(good).expect("freight supplier");
            // Residents and workshops need an immediate reserve. Only the part not
            // replenished by local production needs imports over the catalogue horizon.
            let spot_days = days.min(SPOT_DAYS);
            let funded = demand(key, good, q.demand_units_per_day);
            let daily_deficit = (funded - q.production_units_per_day).max(0.);
            let assets = if *good == "machinery" { machines.get(*key).copied().unwrap_or_default() } else { 0. };
            let target = spot_days * funded + (days - spot_days) * daily_deficit + assets;
            let need = (target - q.allocated_stock_units).min(liquidity);
            if need < 0.001 { continue; }
            // All spot, industrial and ordinary lots are bounded by need.
            // A fully covered order cannot buy another milli-unit.
            let (incoming, near) = inbound.as_ref().map_or((0., 0.), |rows| {
                let k = ((*key).to_owned(), (*good).to_owned());
                let all = rows.all.get(&k).copied().unwrap_or_default();
                (all, if all == 0. { 0. } else { rows.soon.get(&k).copied().unwrap_or_default() })
            });
            let urgent = spot_days * funded - q.allocated_stock_units;
            if uncovered(need, urgent, incoming, near) < 0.001 { continue; }
            let local_price = quote(key, good, q.unit_centimes);
            // A recurring, funded material requirement can pay a delivered
            // price above the ordinary quote up to its real operating margin.
            let industrial = if orders.is_some() {
                world.macro_economy.industrial_freight_bid(key, good)
                    .filter(|&(_, bid)| bid >= local_price)
                    .and_then(|(daily, bid)| {
                        let restock = (daily * days.min(7.) - q.allocated_stock_units).min(need);
                        (restock >= 0.001).then_some((restock, bid))
                    })
            } else { None };
            // The same weekly wholesale window applies to funded retail and
            // workshop replenishment. Neither can exceed spot without a factory bid.
            let restock = if funded_only {
                (funded * days.min(7.) + assets - q.allocated_stock_units).min(need)
            } else { 0. };
            let order_good = (want_orders || want_bids).then(|| Arc::new((*good).to_owned()));
            let mut open_saving = 0.0_f64;
            let mut normal_saving = 0.0_f64;
            let mut best: Option<(f64, Offer)> = None;
            let mut replacement = f64::INFINITY;
            let seek_quote = pricing && restock >= 0.001 && daily_deficit > 0.
                && q.allocated_stock_units < funded;
            if pricing && !seek_quote { continue; }
            let offset = world.macro_economy.commodity_index(good).unwrap() * indices.len();
            for &(index, from, route, ask, wholesale, supply, potential) in sources {
                let ordinary = ask < local_price;
                let available = restock >= 0.001 && supply >= 0.001 && wholesale < local_price;
                let quote_stock = seek_quote && supply >= 0.001;
                if from == *to || !ordinary && industrial.is_none() && !available && !quote_stock { continue; }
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
                if want_premiums { open_saving = open_saving.max(saving(rate)); }
                if !pricing && orders.is_none() && bids.is_none() { continue; }
                let route_units = mass.units_fitting(rate.slots);
                let duty_bp = *duty_rates[index].get_or_insert_with(|| {
                    endpoints[target_index].customs.uniform_rate(&endpoints[index].customs,
                        endpoints[index].pool.unit == endpoints[target_index].pool.unit)
                });
                let offer = |price, bid, quantity| Offer {
                    source: offset + center_indices[index], target: offset + center_indices[target_index], aggregate: false, pair: target_index * centers.len() + index,
                    origin: Arc::clone(&endpoints[index]), destination: Arc::clone(&endpoints[target_index]),
                    good: Arc::clone(order_good.as_ref().unwrap()), mass, modes, ask: price, bid,
                    margin: bid - price - mass.tonnes(1.) * rate.fare as f64, supply, need: quantity,
                    duty_bp, fare_floor: rate.fare, minutes: rate.minutes, route_units,
                };
                // An empty shelf may have no local price discovery. Keep
                // the cheapest indicative landed offer for actual surplus.
                // No reservation, purchase or income until a trade clears.
                if quote_stock {
                    let units = restock.min(route_units).min(supply);
                    if units >= 0.001 {
                        let value = (units * wholesale).ceil() as i64;
                        let freight = mass.tonnes(units).ceil() * rate.fare as f64;
                        let duty = endpoints[target_index].customs.duty_from(&endpoints[index].customs,
                            endpoints[index].pool.unit == endpoints[target_index].pool.unit, value);
                        replacement = replacement.min((value as f64 + freight + duty as f64) / units);
                    }
                }
                if pricing { continue; }
                // Apply the one-slot floor before allocating a candidate
                // during settlement. Indicative and forward bids use their
                // own volumes and are never filtered by today's inventory.
                let viable = |price: f64, bid: f64, quantity: f64| {
                    if inbound.is_none() { return true; }
                    let units = supply.min(uncovered(quantity, urgent, incoming, near));
                    can_pay_freight(units, price, bid, mass, rate.fare, duty_bp)
                };
                if available && viable(wholesale, local_price, restock) && (!ordinary || wholesale < ask) && industrial.is_none_or(|(quantity, _)| quantity < restock)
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
                        let lot = quantity.min(route_units);
                        if lot >= 0.001 {
                            let duty = candidate.duties((ask * lot).ceil() as i64);
                            let delivered = landed + duty as f64 / lot;
                            if delivered < bid && best.as_ref().is_none_or(|(cost,_)| delivered < *cost) {
                                best = Some((delivered, candidate));
                            }
                        }
                    }
                    if supply < 0.001 { continue; }
                    let price = if is_restock { wholesale } else { ask };
                    if price + mass.tonnes(1.) * rate.fare as f64 >= bid || !viable(price, bid, quantity) { continue; }
                    if let Some(list) = orders.as_mut() {
                        list.push(offer(price, bid, quantity));
                    }
                }
            }
            if replacement.is_finite() && replacement > local_price {
                replacements.push(((*key).to_owned(), (*good).to_owned(), replacement));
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
        (orders, bids, premiums, replacements)
    };
    let results: Vec<_> = if only_target.is_some() {
        centers.iter().position(|(key, ..)| Some(*key) == only_target)
            .map(match_target).into_iter().collect()
    } else {
        (0..centers.len()).into_par_iter().with_min_len(4).map(match_target).collect()
    };
    if let Some(out) = orders.as_mut() {
        out.reserve(results.iter().filter_map(|r| r.0.as_ref()).map(Vec::len).sum());
    }
    for (sales, restocks, changes, replacements) in results {
        replacement_quotes.extend(replacements);
        if let (Some(out), Some(rows)) = (orders.as_mut(), sales) { out.extend(rows); }
        if let (Some(out), Some(rows)) = (bids.as_mut(), restocks) { out.extend(rows); }
        if let (Some(out), Some(rows)) = (premiums.as_mut(), changes) {
            for (center, goods) in rows { out.entry(center).or_default().extend(goods); }
        }
    }
    replacement_quotes
}

#[derive(Clone,Copy)]
struct AbTicket{index:usize,units:f64}
fn ab_read_targets(day:i64,offers:&[Offer],queue:&[Candidate])->std::collections::HashMap<(usize,bool),AbTicket>{
    let mut queued=std::collections::HashMap::new();
    let mut refs=std::collections::HashMap::new();
    let p=std::path::PathBuf::from(std::env::var_os("AB_ARCHIVE").unwrap());
    let file=std::fs::read_to_string(p.join(format!("refs/r{day}.csv"))).unwrap();
    for line in file.lines(){
        let c:Vec<_>=line.split(',').collect();
        refs.insert((c[0],c[1],c[2],c[3]=="true"),AbTicket{index:c[4].parse().unwrap(),units:c[5].parse().unwrap()});
    }
    for c in queue{
        let o=&offers[c.index];
        if let Some(r)=refs.get(&(o.origin.pool.stock.as_str(),o.destination.pool.stock.as_str(),o.good.as_str(),c.spot)){
            queued.insert((c.index,c.spot),*r);
        }
    }
    queued
}

impl Offer{
    fn ab_trace(&self,world:&InitialWorld,c:&Candidate,path:&DispatchPath,inv:f64,cap:f64,used:f64,incoming:f64,near:f64,cutoff:i64,b:&DailyBuyer,r:AbTicket)->io::Result<()>{
        let d=&self.destination.pool;let e=&world.macro_economy;
        let day=world.clock.current_day();
        let id=r.index;
        let q=r.units;
        let domestic=self.origin.pool.unit==d.unit;
        let avail=(self.supply-used).min(inv);
        let need=c.need-if c.spot{near}else{incoming};
        let miss=|cause:&str|{crate::diag_ab::log("reject",format_args!("{id},{day},{cause},{avail},{need}"));Ok(())};
        if q>avail || q>need {return miss("stock_or_need");}
        let Some(route)=path.primary.as_deref() else{return miss("no_primary")};
        let slots=self.mass.slots(q)?;
        let now=world.clock.snapshot().total_minutes;
        let Some(plan)=std::iter::once(route).chain(path.wider.as_deref()).filter(|r|r.ceiling>=slots)
            .filter_map(|r|world.transport.quote_bulk(r,slots,now,now+MINUTES_PER_DAY-1).ok())
            .filter(|p|p.arrival_minute()<=cutoff || q<=self.need-incoming).min_by_key(|p|p.fare_centimes()) else{return miss("route_or_deadline")};
        let value=(q*self.ask).ceil() as i64;
        let fare=plan.fare_centimes();
        let duty=self.duties(value);
        let landed=value+fare+duty;
        if landed as f64>=self.bid*q {return miss("landed_margin");}
        let principal=if domestic {0}else{value};
        let bill=principal+fare+duty;
        let market=&e.markets()[&d.unit];
        let payer=crate::formal_ledger::Ledger::market_account_id(&market.id);
        let a=world.ledger.default_account(&market.id);
        let cash=a.as_ref().map_or(0,|a|a.cash);
        let locked=a.as_ref().map_or(0,|a|a.reserved);
        let common=e.trade_budget(&d.unit,&world.ledger);
        let staple=e.staple_trade_budget(&d.unit,&self.good,&world.ledger);
        let reorder=e.reorder_cash(&d.stock);
        let imports=if domestic {0}else{e.discretionary_import_budget(&d.unit)};
        let (due,protected)=e.ab_due(&d.unit);
        let (budget,separate)=b.limits(domestic,common,staple,reorder,imports);
        let [left,cq,c0,c1,c2,c3]=b.ab_line();
        let room=common+staple+reorder+imports.min(principal);
        let quota_room=budget+separate.min(principal);
        let matched_fee_room=common.min(c0)+staple.min(c1)+reorder.min(c2);
        let matched=left.min(matched_fee_room+imports.min(c3).min(principal));
        let effective=cap.min(cq as f64);
        let outcome=if room<bill {"cash"}else if cap<value as f64 {"live_capital"}
            else if effective<value as f64 && quota_room<bill {"both_caps"}
            else if effective<value as f64 {"receiving_cap"}
            else if quota_room<bill {"source_cap"}else{"unchanged_limit"};
        let local_reorder=reorder>=bill;
        let backing=market.convertible();
        let a_duty:i64=if locked>0 {world.ledger.all_import_duty_holds().filter_map(|(_,p,n)|(p==payer.as_str()).then_some(n)).sum()}else{0};
        let old_limit=LotLimit{mass:self.mass,amount:avail.min(need),ask:self.ask,capital:cap,budget:common+staple+reorder,separate:if domestic{MAX_AMOUNT}else{imports},whole_units:false};
        let new_limit=self.limit(world,inv,cap,(self.supply-used).min(need),common,b);
        let quote=|l:&LotLimit|->io::Result<f64>{
            let wider=path.wider.as_deref().filter(|_| c.spot && l.mass.tonnes(l.amount.min(l.capital/l.ask))>f64::from(route.ceiling));
            let lot=self.quote_routes(world,l,route,&mut path.full.clone(),wider,&mut path.wider_full.clone())?;
            Ok(lot.filter(|x|x.plan.arrival_minute()<=cutoff || x.units<=self.need-incoming).map_or(0.,|x|x.units))
        };
        let old_units=quote(&old_limit)?;
        let new_units=if let Some(l)=&new_limit{quote(l)?}else{0.};
        if matches!(id, 1428 | 2182 | 4483 | 10552 | 14279) {
            if let Some(l)=&new_limit {
                let window = DeliveryWindow { cutoff, ordinary: self.need - incoming };
                let compare = c.spot && l.mass.tonnes(l.amount.min(l.capital/l.ask)) > f64::from(route.ceiling);
                let mut chosen: Option<Lot> = None;
                for (label, route, mut full) in std::iter::once(("primary",route,path.full))
                    .chain(path.wider.as_deref().filter(|_| compare).map(|w|("wider",w,path.wider_full))) {
                    let mut legacy_full = full;
                    let before = l.quote_departure(world,route,now,|v|self.duties(v),&mut legacy_full)?;
                    let after = self.ab_fixed_quote_path(world,l,route,&mut full,window)?;
                    let gauge = |lot:&Lot| (lot.units,lot.value,lot.landed,lot.plan.load_units(),lot.plan.arrival_minute(),
                        window.admits(lot),(lot.landed as f64)<self.bid*lot.units);
                    crate::diag_ab::log("proof",format_args!("{id},{day},{label}, {q}, {}, {}, {}, {}, {cutoff}, {}, {:?}, {:?}",
                        self.ask,self.bid,l.budget,l.capital,window.ordinary,
                        before.as_ref().map(gauge),after.as_ref().map(gauge)));
                    if let Some(a)=after {
                        let fees = |lot:&Lot| (lot.landed - lot.value) as f64 / lot.units;
                        if chosen.as_ref().is_none_or(|first|fees(&a)<fees(first)) {chosen=Some(a);}
                    }
                }
                crate::diag_ab::log("proof_filled",format_args!("{id},{day},{q},{old_units},{new_units},{}",chosen.map_or(0.,|x|x.units)));
            }
        }
        crate::diag_ab::log("reject",format_args!("{id},{day},{outcome},{avail},{need},{payer},{q},{value},{fare},{duty},{principal},{bill},{cash},{locked},{a_duty},{due},{protected},{backing},{common},{staple},{reorder},{imports},{cap},{left},{cq},{c0},{c1},{c2},{c3},{room},{quota_room},{matched},{local_reorder},{old_units},{new_units}"));
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct DeliveryWindow {
    cutoff: i64,
    ordinary: f64,
}

impl DeliveryWindow {
    fn admits(self, lot: &Lot) -> bool {
        lot.plan.arrival_minute() <= self.cutoff || lot.units <= self.ordinary
    }
}


impl Offer {
    fn ab_fixed_quote_path(&self, world: &InitialWorld, limit: &LotLimit, route: &BulkRoute, full: &mut bool,
        window: DeliveryWindow) -> io::Result<Option<Lot>> {
        if *full { return Ok(None); }
        let units = limit.amount.min(limit.capital / limit.ask).min(limit.mass.units_fitting(route.ceiling));
        if !can_pay_freight(units, self.ask, self.bid, self.mass, route.route.cost_units, self.duty_bp) { return Ok(None); }
        let now = world.clock.snapshot().total_minutes;
        let duties = |value| self.duties(value);
        let Some(lot) = limit.quote_departure(world, route, now, duties, full)? else { return Ok(None); };
        let accepts = |lot: &Lot| (lot.landed as f64) < self.bid * lot.units && window.admits(lot);
        if accepts(&lot) { return Ok(Some(lot)); }

        // An affordable lot can have negative margin just above a whole-slot
        // boundary, or be too large for the timely schedule. Try the adjacent
        // slot boundary and the smallest whole load. Reuse the original quote
        // engine against the same voucher; this never frees or moves any hold.
        let load = lot.plan.load_units();
        let previous = if load > 1 { limit.mass.units_fitting(load - 1) } else { 0. };
        let first = if load > 2 { limit.mass.units_fitting(1) } else { 0. };
        let ordinary = if window.admits(&lot) { 0. } else { window.ordinary };
        let mut sizes = [previous, first, ordinary];
        sizes.sort_unstable_by(|a, b| b.total_cmp(a));
        for (i, &amount) in sizes.iter().enumerate() {
            if amount <= 0. || amount >= lot.units || i > 0 && amount == sizes[i - 1] { continue; }
            let reduced = LotLimit { amount, ..*limit };
            if let Some(smaller) = reduced.quote_departure(world, route, now, duties, full)?.filter(&accepts) {
                return Ok(Some(smaller));
            }
        }
        Ok(None)
    }


}

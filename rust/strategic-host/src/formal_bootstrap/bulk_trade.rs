//! Daily orders between distinct market catchments. Each reservation carries both physical stock endpoints.
use super::{administration::MarketBook, organization_diplomacy::TradeRestrictions, InitialWorld};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_macro::{MAX_DAILY_SHIPMENTS, PRICE_SCALE},
    transport::ModeSet,
};
use std::{borrow::Cow, collections::{BTreeMap, BTreeSet}, io};

const SPOT_DAYS: f64 = 2.;

#[derive(Default)]
pub(crate) struct TradePolicy {
    owners: BTreeMap<String, Vec<String>>,
    restrictions: BTreeMap<String, BTreeMap<String, TradeRestrictions>>,
}

impl TradePolicy {
    pub(super) fn is_empty(&self) -> bool { self.restrictions.is_empty() }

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
        for unit in self.macro_economy.markets().keys() {
            let owners: Vec<_> = self.customs_shares(unit, None).into_keys().flatten().collect();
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
        for row in self.macro_economy.shipments() {
            let Some(c) = &row.carriage else { continue };
            if c.held { continue; }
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
        let count = self.dispatch_center_offers(offers)?;
        self.macro_economy.dispatch_shortages(self.clock.current_hour(), &mut self.transport, &mut self.ledger, &policy, &center_units, count)?;
        for node in self.macro_economy.local.values_mut() { node.export_bids.clear(); }
        let inbound = self.bulk_inbound();
        let mut reserved_cash = BTreeMap::<String, f64>::new();
        for bid in bids {
            let available = reserved_cash.entry(bid.buyer.clone())
                .or_insert(self.macro_economy.local[&bid.buyer].producer_cash);
            let incoming = inbound.get(&(bid.buyer, bid.good.clone())).copied().unwrap_or_default();
            let outstanding = (bid.need - incoming).min(bid.ceiling)
                .min(*available / bid.landed_price);
            if outstanding >= 1. {
                *available -= outstanding * bid.landed_price;
                *self.macro_economy.local.get_mut(&bid.supplier).unwrap()
                    .export_bids.entry(bid.good).or_default() += outstanding;
            }
        }
        self.transport.advance(now);
        Ok(())
    }

    fn dispatch_center_offers(&mut self, mut offers: Vec<Offer>) -> io::Result<usize> {
        let now = self.clock.snapshot().total_minutes;
        // Keep the existing industrial and margin order for longer-term restocking.
        offers.sort_by(|a,b| b.industry_restock.cmp(&a.industry_restock)
            .then_with(|| b.margin.total_cmp(&a.margin))
            .then_with(|| (&a.to, &a.good, &a.from).cmp(&(&b.to, &b.good, &b.from))));
        let mut used = BTreeMap::<_, f64>::new();
        let mut ordered = self.bulk_inbound();
        // Only the shortfall in the spot buffer can jump the queue. Otherwise a
        // single empty warehouse could take its entire multi-month target first.
        let mut urgent = Vec::new();
        for offer in &offers {
            if !matches!(offer.good.as_str(), "coal" | "raw_cotton" | "cotton_cloth")
                && !self.macro_economy.is_staple(&offer.good) { continue; }
            let buyer = &self.macro_economy.local[&offer.target_stock];
            let daily = buyer.funded_daily_orders(&offer.good);
            if daily <= 0. { continue; }
            let stock = buyer.goods[&offer.good].inventory;
            let incoming = ordered.get(&(offer.target_stock.clone(), offer.good.clone())).copied().unwrap_or_default();
            let spot_need = (SPOT_DAYS * daily - stock).min(offer.need);
            let lot = (spot_need - incoming).min(offer.supply).min(offer.route_units)
                .min(buyer.producer_cash / offer.ask).floor();
            if lot < 1. { continue; }
            // The live freight rate is already in margin. Estimate customs for
            // this lot only; actual timetable, fare and duties are checked below.
            let value = (lot * offer.ask).ceil() as i64;
            let margin = offer.margin - offer.duties(self, value) as f64 / lot;
            urgent.push(((stock + incoming) / daily, margin, offer, spot_need));
        }
        urgent.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.total_cmp(&a.1)));
        let spot = urgent.into_iter().map(|(_, _, offer, need)| (offer, need));
        let mut count = 0;
        for (offer, need) in spot.chain(offers.iter().map(|offer| (offer, offer.need))) {
            let source = (offer.source_stock.clone(), offer.good.clone());
            let target = (offer.target_stock.clone(), offer.good.clone());
            let amount = (offer.supply - used.get(&source).unwrap_or(&0.0))
                .min(need - ordered.get(&target).unwrap_or(&0.0))
                .min(self.macro_economy.local[&offer.source_stock].goods[&offer.good].inventory);
            if amount < 1.0 { continue; }
            let budget = self.macro_economy.trade_budget(&offer.buyer, &self.ledger);
            let (mass, _, _) = self.macro_economy.freight_terms(&offer.good).expect("freight offer");
            let Some(path) = self.transport.bulk_route(&offer.from, &offer.to, offer.modes) else { continue };
            let affordable = self.macro_economy.local[&offer.target_stock].producer_cash / offer.ask;
            let desired = amount.min(affordable).min(mass.units_fitting(path.ceiling)).floor();
            if desired < 1. { continue; }
            let slots = mass.slots(desired)?;
            // The published congestion supplement is at most one quarter of base fare.
            // Only marginal budgets need a separate one-slot indicative quote.
            let base = path.route.cost_units as i128;
            let worst_fare = i128::from(slots) * ((base * 5 + 3) / 4);
            let units = if i128::from(budget) >= (offer.ask * desired).ceil() as i128 + worst_fare {
                desired
            } else {
                let Ok(sample) = self.transport.quote_bulk(&path, 1, now, i64::MAX) else { continue };
                desired.min(mass.affordable_units(path.ceiling, offer.ask, sample.fare_centimes(), budget)).floor()
            };
            if units < 1. { continue; }
            let Ok(plan) = self.transport.quote_bulk(&path, mass.slots(units)?, now, now + MINUTES_PER_DAY - 1) else { continue };
            let value = (offer.ask * units).ceil() as i64;
            let duties = offer.duties(self, value);
            let landed = value.saturating_add(plan.fare_centimes()).saturating_add(duties);
            if value as f64 > self.macro_economy.local[&offer.target_stock].producer_cash || landed > budget || landed as f64 >= offer.bid * units { continue; }
            self.macro_economy.book_trade(&offer.seller, &offer.buyer, &offer.good, units, value,
                plan, Some([offer.from.clone(), offer.to.clone()]), Some([offer.source_stock.clone(), offer.target_stock.clone()]), &mut self.transport, &mut self.ledger, self.clock.current_hour())?;
            *used.entry(source).or_default() += units;
            *ordered.entry(target).or_default() += units;
            count += 1;
            if count == MAX_DAILY_SHIPMENTS { break; }
        }
        Ok(count)
    }

    fn bulk_inbound(&self) -> BTreeMap<(String, String), f64> {
        let mut orders = BTreeMap::new();
        for row in self.macro_economy.fulfillable_shipments() {
            let to = self.macro_economy.receiving_market(row);
            *orders.entry((to, row.commodity.clone())).or_default() += row.units;
        }
        orders
    }
}

pub(super) struct Offer {
    source_stock: String, target_stock: String,
    from: String, to: String, seller: String, buyer: String, good: String,
    modes: ModeSet, ask: f64, bid: f64, margin: f64, supply: f64, need: f64,
    industry_restock: bool, route_units: f64,
}

impl Offer {
    fn duties(&self, world: &InitialWorld, value: i64) -> i64 {
        world.import_duties(&self.seller, &self.buyer, Some((&self.from, &self.to)), value)
            .into_iter().map(|(_, amount)| amount).sum()
    }
}

#[cfg(test)]
pub(in crate::formal_bootstrap) mod tests;

pub(super) struct SupplyBid {
    supplier: String,
    buyer: String,
    good: String,
    need: f64,
    ceiling: f64,
    landed_price: f64,
}

type Premiums = BTreeMap<String, BTreeMap<String, i64>>;

/// Scan distinct quoted centers once. A reverse search shares the route costs across all goods.
/// Keep two days of spot stock and replenish the longer buffer for net local demand. Require a 5%
/// spread before freight. The final booking must still earn a positive margin after the actual fare.
pub(super) fn match_centers(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    orders: Option<&mut Vec<Offer>>, premiums: Option<&mut Premiums>, bids: Option<&mut Vec<SupplyBid>>,
) {
    match_quotes(world, book, policy, None, None, orders, premiums, bids);
}

pub(super) fn current_premium(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy, center: &str, good: &str) -> i64 {
    let mut premiums = BTreeMap::new();
    match_quotes(world, book, policy, Some(good), Some(center), None, Some(&mut premiums), None);
    premiums.get(center).and_then(|goods| goods.get(good)).copied().unwrap_or(0)
}

fn match_quotes(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    current_good: Option<&str>, only_target: Option<&str>,
    mut orders: Option<&mut Vec<Offer>>, mut premiums: Option<&mut Premiums>, mut bids: Option<&mut Vec<SupplyBid>>,
) {
    let net = world.transport.network();
    let current_good = current_good.and_then(|id| world.macro_economy.district_commodities().find(|good| good.id == id));
    let centers: Vec<_> = book.nodes.iter().filter_map(|(key, node)| {
        // Residents without a finer census binding keep their existing domestic
        // quote and dispatch through the statistical market's registered area station.
        let place = key.strip_prefix("market:center:").or_else(|| net.area_node(&node.unit))?;
        let route = world.transport.freight_station(place)?;
        let quotes: Vec<_> = if let Some(good) = &current_good {
            MarketBook::base_quote(world, key, node, good).into_iter().map(|quote| (good.id, Cow::Owned(quote))).collect()
        } else {
            node.quotes.iter().map(|(good, quote)| (good.as_str(), Cow::Borrowed(quote.as_ref()))).collect()
        };
        (!quotes.is_empty() && net.unit_at(place) == Some(node.unit.as_str()))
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
    let mut sellers = BTreeMap::<_, Vec<_>>::new();
    for (key, place, route, node, quotes) in &centers {
        for (good, q) in quotes {
            let Some((_, _, liquidity)) = world.macro_economy.freight_terms(good) else { continue };
            let supply = (q.allocated_stock_units - SPOT_DAYS * demand(key, good, q.demand_units_per_day)).min(liquidity);
            let potential = bids.is_some() && node.population.annual_civilian_labor_hours > 0
                && (q.production_units_per_day > 0.
                    || named_outputs.contains(&(*key, *good))
                    || world.macro_economy.commodity_index(good).is_some_and(|i| node.resources.produces(i)));
            if supply >= 1.0 || potential {
                sellers.entry(*good).or_default().push((*key, *place, *route, node.unit.as_str(),
                    quote(key, good, q.unit_centimes), supply.max(0.), potential));
            }
        }
    }
    for (key, to, destination, node, quotes) in &centers {
        if only_target.is_some_and(|target| target != *key) { continue; }
        let rates = |modes, nominal| world.transport.freight_rates(*destination, modes, nominal);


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
            let mut open_saving = 0.0_f64;
            let mut normal_saving = 0.0_f64;
            let mut best = None;
            for &(source_stock, from, route, seller, ask, supply, potential) in sources {
                let ordinary = ask * 1.05 <= local_price;
                if from == *to || !ordinary && industrial.is_none() { continue; }
                let access = policy.access(from, to);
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
                if access.embargo { continue; }
                let live = world.transport.freight_rates_from(route, *destination, modes, false);
                let Some(rate) = live[route].as_ref() else { continue };
                let landed = cost(rate.fare);
                open_saving = open_saving.max(saving(rate));
                for (is_restock, (quantity, bid)) in industrial.into_iter().map(|o| (true, o))
                    .chain(ordinary.then_some((false, (need, local_price))))
                {
                    if landed >= bid { continue; }
                    if potential && best.is_none_or(|(cost,_,_,_)| landed < cost) {
                        let funded = world.macro_economy.local[*key].producer_cash / landed;
                        best = Some((landed,source_stock,quantity,mass.units_fitting(rate.slots).min(funded).min(liquidity)));
                    }
                    if supply < 1. { continue; }
                    if let Some(list) = orders.as_deref_mut() {
                        list.push(Offer { source_stock: source_stock.into(), target_stock: (*key).into(), from: from.into(), to: (*to).into(), seller: seller.into(),
                            buyer: node.unit.clone(), good: (*good).into(), modes, ask, bid, margin: bid - landed, supply, need: quantity,
                            industry_restock: is_restock, route_units: mass.units_fitting(rate.slots) });
                    }
                }
            }
            if let (Some((cost, source, quantity, limit)), Some(list)) = (best, bids.as_deref_mut()) {
                list.push(SupplyBid {
                    supplier: source.into(), buyer: (*key).into(), good: (*good).into(),
                    need: quantity, ceiling: limit, landed_price: cost,
                });
            }
            if normal_saving > open_saving {
                if let Some(changes) = premiums.as_deref_mut() {
                    // A missing low-cost replenishment matters in proportion to the missing stock buffer.
                    let shortage = ((target - q.allocated_stock_units) / target).clamp(0., 1.);
                    let premium = ((normal_saving - open_saving) * shortage).ceil() as i64;
                    changes.entry((*key).into()).or_default().insert((*good).into(), premium);
                }
            }
        }
    }
}

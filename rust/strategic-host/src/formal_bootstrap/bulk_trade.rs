//! Daily orders between distinct market catchments. Goods and money remain in the macro market book.
use super::{administration::MarketBook, organization_diplomacy::TradeRestrictions, InitialWorld};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_macro::MAX_DAILY_SHIPMENTS,
    transport::{operations::Traffic, ModeSet, TransportMode},
};
use std::{collections::{BTreeMap, BTreeSet}, io};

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
                    result.blockade |= restriction.blockade;
                }
            }
        }
        result
    }

    pub(crate) fn modes(&self, origin: &str, destination: &str, centers: Option<&[String; 2]>) -> Option<ModeSet> {
        let (from, to) = centers.map_or((origin, destination), |[a,b]| (a.as_str(), b.as_str()));
        let restriction = self.access(from, to);
        if restriction.embargo { None }
        else if restriction.blockade { Some(ModeSet::ALL.without(TransportMode::Shipping)) }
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
            }
        }
        // Aggregate fallback has no more precise contracting government. Its route
        // must be open to the represented jurisdictions. Located centers use their own controller.
        for unit in self.macro_economy.markets().keys() {
            let owners: Vec<_> = self.customs_shares(unit, None).into_keys().flatten().collect();
            if let Some(place) = self.transport.network().area_node(unit) {
                policy.owners.insert(place.into(), owners.clone());
            }
            policy.owners.insert(unit.clone(), owners);
        }
        policy
    }

    pub(super) fn enforce_trade_restrictions(&mut self) -> io::Result<()> {
        let policy = self.trade_policy();
        self.hold_restricted_trade(&policy)
    }

    fn hold_restricted_trade(&mut self, policy: &TradePolicy) -> io::Result<()> {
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
        let mut center_units = BTreeSet::new();
        if let Some(book) = self.administrative_market_book() {
            for (key, _) in book.districts.values() {
                let node = &book.nodes[key];
                if !node.quotes.is_empty() { center_units.insert(node.unit.clone()); }
            }
            match_centers(self, book, &policy, Some(&mut offers), None);
        }
        offers.sort_by(|a,b| b.margin.cmp(&a.margin)
            .then_with(|| (&a.to, &a.good, &a.from).cmp(&(&b.to, &b.good, &b.from))));
        let mut used = BTreeMap::<_, f64>::new();
        let mut ordered = self.bulk_inbound();
        let mut count = 0;
        for offer in offers {
            let source = (offer.from.clone(), offer.good.clone());
            let target = (offer.to.clone(), offer.good.clone());
            let amount = (offer.supply - used.get(&source).unwrap_or(&0.0))
                .min(offer.need - ordered.get(&target).unwrap_or(&0.0))
                .min(self.macro_economy.markets()[&offer.seller].commodities[&offer.good].inventory);
            if amount < 1.0 { continue; }
            let budget = self.macro_economy.markets()[&offer.buyer].trade_budget(&self.ledger);
            let (mass, _, _) = self.macro_economy.bulk_terms(&offer.good).expect("bulk offer");
            let Ok(sample) = self.transport.quote_service(&offer.from, &offer.to, offer.modes, 1, now, Traffic::Trade) else { continue };
            let ceiling = sample.route().legs.iter().filter_map(|leg| self.transport.service_capacity(&leg.segment_id, &leg.from))
                .map(|c| c.cargo_limit.min(c.line_limit)).min().unwrap_or(0);
            let units = amount.min(mass.affordable_units(ceiling, offer.ask, sample.fare_centimes(), budget)).floor();
            if units < 1.0 { continue; }
            let Ok(plan) = self.transport.quote_service(&offer.from, &offer.to, offer.modes, mass.slots(units)?, now, Traffic::Trade) else { continue };
            let value = (offer.ask as f64 * units).ceil() as i64;
            let duties: i64 = self.import_duties(&offer.seller, &offer.buyer, Some((&offer.from, &offer.to)), value)
                .into_iter().map(|(_, amount)| amount).sum();
            let landed = value.saturating_add(plan.fare_centimes()).saturating_add(duties);
            if landed > budget || landed as f64 >= offer.bid as f64 * units
                || plan.first_departure_minute() >= now + MINUTES_PER_DAY { continue; }
            self.macro_economy.book_trade(&offer.seller, &offer.buyer, &offer.good, units, value,
                plan, Some([offer.from, offer.to]), &mut self.transport, &mut self.ledger, self.clock.current_hour())?;
            *used.entry(source).or_default() += units;
            *ordered.entry(target).or_default() += units;
            count += 1;
            if count == MAX_DAILY_SHIPMENTS { break; }
        }
        self.macro_economy.dispatch_shortages(self.clock.current_hour(), &mut self.transport, &mut self.ledger, &policy, &center_units, count)?;
        self.transport.advance(now);
        Ok(())
    }

    fn bulk_inbound(&self) -> BTreeMap<(String, String), f64> {
        let mut orders = BTreeMap::new();
        for row in self.macro_economy.shipments() {
            if let Some([_, to]) = row.carriage.as_ref().and_then(|c| c.centers.as_ref()) {
                *orders.entry((to.clone(), row.commodity.clone())).or_default() += row.units;
            }
        }
        orders
    }
}

pub(super) struct Offer {
    from: String, to: String, seller: String, buyer: String, good: String,
    modes: ModeSet, ask: i64, bid: i64, margin: i64, supply: f64, need: f64,
}

#[cfg(test)]
mod tests;

type Premiums = BTreeMap<String, BTreeMap<String, i64>>;

/// Scan distinct quoted centers once. A reverse search shares the route costs across all goods.
/// Keep two days of seller stock, replenish up to the catalogue target, and require a 5%
/// spread before freight. The final booking must still earn a positive margin after the actual fare.
pub(super) fn match_centers(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    mut orders: Option<&mut Vec<Offer>>, mut premiums: Option<&mut Premiums>,
) {
    let net = world.transport.network();
    let quoted_markets: BTreeSet<_> = book.districts.values().map(|(id, _)| id).collect();
    let centers: Vec<_> = quoted_markets.into_iter().filter_map(|key| {
        let node = &book.nodes[key];
        // Residents without a finer census binding keep their existing domestic
        // quote and dispatch through the statistical market's registered area station.
        let place = key.strip_prefix("market:center:").or_else(|| net.area_node(&node.unit))?;
        let route = net.routing_node(place)?;
        (!node.quotes.is_empty() && net.unit_at(place) == Some(node.unit.as_str()))
            .then_some((key, place, route, node))
    }).collect();
    let stations: BTreeSet<_> = centers.iter().map(|(_, _, route, _)| *route).collect();
    let mut sellers = BTreeMap::<_, Vec<_>>::new();
    for &(_, place, route, node) in &centers {
        for (good, q) in &node.quotes {
            let Some((_, _, liquidity)) = world.macro_economy.bulk_terms(good) else { continue };
            let supply = (q.allocated_stock_units - 2.0 * q.demand_units_per_day).min(liquidity);
            if supply >= 1.0 {
                sellers.entry(good.as_str()).or_default().push((place, route, &node.unit, q.unit_centimes, supply));
            }
        }
    }
    for (key, to, _, node) in centers {
        let rates = |modes, nominal| world.transport.freight_rates(to, modes, nominal,
            |station| stations.contains(station.id.as_str()).then_some(station.id.as_str()));
        let mut open = None;
        let mut land = None;
        let mut nominal = None;
        for (good, q) in &node.quotes {
            let Some(sources) = sellers.get(good.as_str()) else { continue };
            let (mass, days, liquidity) = world.macro_economy.bulk_terms(good).expect("bulk supplier");
            let target = days * q.demand_units_per_day;
            let need = (target - q.allocated_stock_units).min(liquidity);
            if need < 1.0 { continue; }
            let bid = q.unit_centimes;
            let mut open_saving = 0.0_f64;
            let mut normal_saving = 0.0_f64;
            for &(from, route, seller, ask, supply) in sources {
                if from == to || ask * 105 > bid * 100 { continue; }
                let access = policy.access(from, to);
                let land_only = ModeSet::ALL.without(TransportMode::Shipping);
                let modes = if access.blockade { land_only } else { ModeSet::ALL };
                let cost = |rate: u64| ask + (mass.tonnes(1.) * rate as f64).ceil() as i64;
                let saving = |route: &crate::transport::operations::FreightAccess| {
                    let volume = need.min(supply).min(mass.units_fitting(route.slots));
                    (bid - cost(route.fare)).max(0) as f64 * (volume / need)
                };
                if premiums.is_some() {
                    if let Some(rate) = nominal.get_or_insert_with(|| rates(ModeSet::ALL, true)).get(route) {
                        normal_saving = normal_saving.max(saving(rate));
                    }
                }
                if access.embargo { continue; }
                let live = if access.blockade { land.get_or_insert_with(|| rates(land_only, false)) }
                    else { open.get_or_insert_with(|| rates(ModeSet::ALL, false)) };
                let Some(rate) = live.get(route) else { continue };
                let landed = cost(rate.fare);
                open_saving = open_saving.max(saving(rate));
                if landed < bid {
                    if let Some(list) = orders.as_deref_mut() {
                        list.push(Offer { from: from.into(), to: to.into(), seller: seller.clone(),
                            buyer: node.unit.clone(), good: good.clone(), modes, ask, bid, margin: bid - landed, supply, need });
                    }
                }
            }
            if normal_saving > open_saving {
                if let Some(changes) = premiums.as_deref_mut() {
                    // A missing low-cost replenishment matters in proportion to the missing stock buffer.
                    let shortage = ((target - q.allocated_stock_units) / target).clamp(0., 1.);
                    let premium = ((normal_saving - open_saving) * shortage).ceil() as i64;
                    changes.entry(key.clone()).or_default().insert(good.clone(), premium);
                }
            }
        }
    }
}

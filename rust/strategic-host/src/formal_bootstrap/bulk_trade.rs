//! Daily orders between distinct market catchments. Each reservation carries both physical stock endpoints.
use super::{administration::MarketBook, organization_diplomacy::TradeRestrictions, InitialWorld};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_macro::{find_trade_lot, trade_goods_value, TradeLotQuote, MAX_DAILY_SHIPMENTS},
    transport::{ModeSet, TransportMode},
};
use std::{borrow::Cow, collections::{BTreeMap, BTreeSet}, io};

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
        self.settle_earned_transport_services(self.clock.snapshot().total_minutes)?;
        let first = self.macro_economy.last_arrivals().len();
        self.macro_economy.settle_transport(&mut self.transport, &mut self.ledger, self.clock.snapshot().total_minutes)?;
        self.assess_arrivals(first)
    }

    /// A quotation never books capacity or spends money. The accepted tuple
    /// retains the exact plan and invoice that passed the live financial checks.
    fn quote_funded_center_lot(
        &self, offer: &Offer, path: &crate::transport::operations::BulkRoute, maximum: u64,
    ) -> Option<(u64, crate::transport::operations::Plan, i64)> {
        let now = self.clock.snapshot().total_minutes;
        let budget = self.macro_economy.markets()[&offer.buyer].trade_budget(&self.ledger);
        let goods_cash = self.macro_economy.local[&offer.target_stock].producer_cash;
        // Even the smallest shipment pays one whole tonne's base fare. Avoid
        // repeated calendar searches when no positive funded lot can exist.
        if maximum == 0 || offer.ask <= 0 || goods_cash < offer.ask as f64
            || budget < path.base_fare_per_tonne() { return None; }
        let (mass, _, _) = self.macro_economy.bulk_terms(&offer.good)?;
        let (quantity, (plan, value)) = find_trade_lot(maximum, |q| mass.lower_tonne_boundary(q, 1000), |quantity| {
            let Some(milli) = quantity.checked_mul(1000) else { return TradeLotQuote::TooLarge };
            let Some(value) = trade_goods_value(milli, offer.ask) else { return TradeLotQuote::TooLarge };
            let Ok(slots) = mass.slots_milli(milli as i64) else { return TradeLotQuote::TooLarge };
            let Ok(plan) = self.transport.quote_bulk(path, slots, now, now + MINUTES_PER_DAY - 1)
                else { return TradeLotQuote::TooLarge };
            let duties = self.import_duties(&offer.seller, &offer.buyer, Some((&offer.from, &offer.to)), value)
                .into_iter().try_fold(0_i64, |sum, (_, amount)| sum.checked_add(amount));
            let Some(charges) = duties.and_then(|d| plan.fare_centimes().checked_add(d))
                else { return TradeLotQuote::TooLarge };
            if value as f64 > goods_cash || charges > budget { return TradeLotQuote::TooLarge; }
            let landed = i128::from(value) + i128::from(charges);
            if landed * 1000 >= i128::from(offer.bid) * i128::from(milli) {
                return TradeLotQuote::Unprofitable;
            }
            TradeLotQuote::Ready((plan, value))
        })?;
        Some((quantity, plan, value))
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
        offers.sort_by(|a,b| b.margin.cmp(&a.margin)
            .then_with(|| (&a.to, &a.good, &a.from).cmp(&(&b.to, &b.good, &b.from))));
        let mut used = BTreeMap::<_, f64>::new();
        let mut ordered = self.bulk_inbound();
        let mut count = 0;
        for offer in offers {
            let source = (offer.source_stock.clone(), offer.good.clone());
            let target = (offer.target_stock.clone(), offer.good.clone());
            let amount = (offer.supply - used.get(&source).unwrap_or(&0.0))
                .min(offer.need - ordered.get(&target).unwrap_or(&0.0))
                .min(self.macro_economy.local[&offer.source_stock].goods[&offer.good].inventory);
            if amount < 1.0 { continue; }
            let (mass, _, _) = self.macro_economy.bulk_terms(&offer.good).expect("bulk offer");
            let Some(path) = self.transport.bulk_route(&offer.from, &offer.to, offer.modes) else { continue };
            let affordable = self.macro_economy.local[&offer.target_stock].producer_cash / offer.ask as f64;
            let desired = amount.min(affordable).min(mass.units_fitting(path.ceiling)).floor();
            if desired < 1. { continue; }
            let Some((quantity, plan, value)) = self.quote_funded_center_lot(&offer, &path, desired as u64)
                else { continue };
            let units = quantity as f64;
            self.macro_economy.book_trade(&offer.seller, &offer.buyer, &offer.good, units, value,
                plan, Some([offer.from, offer.to]), Some([offer.source_stock,offer.target_stock]), &mut self.transport, &mut self.ledger, self.clock.current_hour())?;
            *used.entry(source).or_default() += units;
            *ordered.entry(target).or_default() += units;
            count += 1;
            if count == MAX_DAILY_SHIPMENTS { break; }
        }
        self.macro_economy.dispatch_shortages(self.clock.current_hour(), &mut self.transport, &mut self.ledger, &policy, &center_units, count)?;
        for node in self.macro_economy.local.values_mut() { node.export_bids.clear(); }
        let inbound = self.bulk_inbound();
        for (supplier, buyer, good, need, ceiling) in bids {
            let outstanding = (need - inbound.get(&(buyer,good.clone())).copied().unwrap_or(0.)).min(ceiling);
            if outstanding >= 1. {
                *self.macro_economy.local.get_mut(&supplier).unwrap().export_bids.entry(good).or_default() += outstanding;
            }
        }
        self.transport.advance(now);
        Ok(())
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

/// Read-only terminal probes for a real stock center and good. Native matching
/// supplies the accepted candidate order. If fewer than the requested number
/// match, cheaper stocked centers are also shown explicitly as supply-only
/// probes, so an empty result cannot hide a tariff or routing rejection.
pub(super) fn headless_trade_probes(world: &mut InitialWorld, center: &str, good: &str, limit: usize) -> serde_json::Value {
    use serde_json::json;
    let policy = world.trade_policy();
    let (target, mut candidates, matched) = {
        let Some(book) = world.administrative_market_book() else { return json!({"error": "missing market book"}); };
        let Some(node) = book.nodes.get(center) else { return json!({"center": center, "good": good, "error": "unknown stock center"}); };
        let Some(commodity) = world.macro_economy.district_commodities().find(|row| row.id == good) else {
            return json!({"center": center, "good": good, "error": "unknown commodity"});
        };
        let Some(q) = MarketBook::base_quote(world, center, node, &commodity) else {
            return json!({"center": center, "good": good, "error": "missing live quote"});
        };
        let Some((_, days, liquidity)) = world.macro_economy.bulk_terms(good) else {
            return json!({"center": center, "good": good, "error": "not a bulk commodity"});
        };
        let Some(to) = center.strip_prefix("market:center:").or_else(|| world.transport.network().area_node(&node.unit)) else {
            return json!({"center": center, "good": good, "error": "no destination station"});
        };
        let spot = days.min(2.);
        let need = (spot*q.demand_units_per_day + (days-spot)*(q.demand_units_per_day-q.production_units_per_day).max(0.)
            - q.allocated_stock_units).min(liquidity);
        let target = json!({"center": center, "good": good, "station": to, "unit": node.unit,
            "unit_price_minor": q.unit_centimes, "inventory_units": q.allocated_stock_units,
            "demand_units_per_day": q.demand_units_per_day, "production_units_per_day": q.production_units_per_day,
            "unmet_units_per_day": q.unmet_units_per_day, "requested_stock_units": need,
            "producer_cash": world.macro_economy.local[center].producer_cash,
            "national_trade_cash": world.macro_economy.markets()[&node.unit].trade_budget(&world.ledger)});
        let mut offers = Vec::new();
        match_quotes(world, book, &policy, Some(good), Some(center), Some(&mut offers), None, None);
        offers.sort_by(|a,b| b.margin.cmp(&a.margin)
            .then_with(|| (&a.to, &a.good, &a.from).cmp(&(&b.to, &b.good, &b.from))));
        let matched = offers.len();
        let mut candidates: Vec<_> = offers.into_iter().take(limit).map(|offer| (offer, true)).collect();
        if candidates.len() < limit {
            let mut other = Vec::new();
            for (key, source) in &book.nodes {
                if key == center || candidates.iter().any(|(o,_)| &o.source_stock == key) { continue; }
                let Some(from) = key.strip_prefix("market:center:").or_else(|| world.transport.network().area_node(&source.unit)) else { continue };
                if from == to || world.transport.network().unit_at(from) != Some(source.unit.as_str()) { continue; }
                let Some(qs) = MarketBook::base_quote(world, key, source, &commodity) else { continue };
                let supply = (qs.allocated_stock_units - 2.*qs.demand_units_per_day).min(liquidity);
                if supply < 1. { continue; }
                let Some(modes) = policy.modes(&source.unit, &node.unit, Some(&[from.into(), to.into()])) else { continue; };
                other.push(Offer { source_stock: key.clone(), target_stock: center.into(),
                    from: from.into(), to: to.into(), seller: source.unit.clone(), buyer: node.unit.clone(),
                    good: good.into(), modes, ask: qs.unit_centimes, bid: q.unit_centimes,
                    margin: 0, supply, need });
            }
            other.sort_by(|a,b| a.ask.cmp(&b.ask).then_with(|| a.source_stock.cmp(&b.source_stock)));
            candidates.extend(other.into_iter().take(limit-candidates.len()).map(|offer| (offer,false)));
        }
        (target, candidates, matched)
    };
    let now = world.clock.snapshot().total_minutes;
    let inbound = world.bulk_inbound().get(&(center.into(),good.into())).copied().unwrap_or(0.);
    let (mass, _, _) = world.macro_economy.bulk_terms(good).expect("validated bulk commodity");
    let mut probes = Vec::new();
    for (offer, accepted) in candidates.drain(..) {
        let cash = world.macro_economy.local[center].producer_cash;
        let amount = offer.supply.min((offer.need-inbound).max(0.))
            .min(world.macro_economy.local[&offer.source_stock].goods[good].inventory)
            .min(cash / offer.ask.max(1) as f64).floor();
        let load = mass.slots(amount).unwrap_or(0);
        let mut probe = world.transport.headless_trade_probe(&offer.from, &offer.to, offer.modes, load, now);
        let quoted = probe["quoted_load_tonnes"].as_u64().unwrap_or(0) as u32;
        let units = amount.min(mass.units_fitting(quoted));
        let value = (offer.ask as f64*units).ceil() as i64;
        let duties: i64 = world.import_duties(&offer.seller, &offer.buyer, Some((&offer.from,&offer.to)), value)
            .into_iter().map(|(_, amount)| amount).sum();
        let budget = world.macro_economy.markets()[&offer.buyer].trade_budget(&world.ledger);
        let public_charges = probe["full_lot"]["fare_minor"].as_i64().map(|fare| fare.saturating_add(duties));
        let invoice = public_charges.map(|charges| value.saturating_add(charges));
        probe["source_center"] = json!(offer.source_stock);
        probe["source_unit"] = json!(offer.seller);
        probe["native_nominal_match"] = json!(accepted);
        probe["source_price_minor"] = json!(offer.ask);
        probe["source_surplus_units"] = json!(offer.supply);
        probe["nominal_margin_minor_per_unit"] = if accepted { json!(offer.margin) } else { json!(null) };
        probe["requested_units_after_inbound_and_producer_cash"] = json!(amount);
        probe["quoted_units"] = json!(units);
        probe["customs_minor"] = json!(duties);
        probe["landed_invoice_minor"] = json!(invoice);
        probe["landed_minor_per_unit"] = json!(invoice.filter(|_| units > 0.).map(|n| n as f64/units));
        probe["goods_invoice_minor"] = json!(value);
        probe["national_charges_minor"] = json!(public_charges);
        probe["fits_producer_cash"] = json!(value as f64 <= cash);
        probe["fits_national_cash"] = json!(public_charges.map(|n| n <= budget));
        probe["below_destination_bid"] = json!(invoice.map(|n| (n as f64) < offer.bid as f64*units));
        probes.push(probe);
    }
    json!({"target": target, "fulfillable_inbound_units": inbound,
        "native_nominal_offer_count": matched, "global_daily_dispatch_limit": MAX_DAILY_SHIPMENTS,
        "notes": "Unbooked terminal quotes use live calendars. A supply-only probe is not a native accepted order. Earlier daily dispatches can have consumed today's capacity.",
        "probes": probes})
}

pub(super) struct Offer {
    source_stock: String, target_stock: String,
    from: String, to: String, seller: String, buyer: String, good: String,
    modes: ModeSet, ask: i64, bid: i64, margin: i64, supply: f64, need: f64,
}

#[cfg(test)]
pub(in crate::formal_bootstrap) mod tests;

type SupplyBid = (String,String,String,f64,f64);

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
    let mut sellers = BTreeMap::<_, Vec<_>>::new();
    for (key, place, route, node, quotes) in &centers {
        for (good, q) in quotes {
            let Some((_, _, liquidity)) = world.macro_economy.bulk_terms(good) else { continue };
            let supply = (q.allocated_stock_units - 2.0 * q.demand_units_per_day).min(liquidity);
            let potential = bids.is_some() && node.population.annual_civilian_labor_hours > 0
                && world.macro_economy.commodity_index(good).is_some_and(|i| node.resources.produces(i));
            if supply >= 1.0 || potential {
                sellers.entry(*good).or_default().push((*key, *place, *route, node.unit.as_str(), q.unit_centimes, supply.max(0.), potential));
            }
        }
    }
    for (key, to, destination, node, quotes) in &centers {
        if only_target.is_some_and(|target| target != *key) { continue; }
        let rates = |modes, nominal| world.transport.freight_rates(*destination, modes, nominal);


        let mut nominal = None;
        for (good, q) in quotes {
            let Some(sources) = sellers.get(good) else { continue };
            let (mass, days, liquidity) = world.macro_economy.bulk_terms(good).expect("bulk supplier");
            // Residents and workshops need an immediate reserve. Only the part not
            // replenished by local production needs imports over the catalogue horizon.
            let spot_days = days.min(2.);
            let daily_deficit = (q.demand_units_per_day - q.production_units_per_day).max(0.);
            let target = spot_days*q.demand_units_per_day + (days-spot_days)*daily_deficit;
            let need = (target - q.allocated_stock_units).min(liquidity);
            if need < 1.0 { continue; }
            let bid = q.unit_centimes;
            let mut open_saving = 0.0_f64;
            let mut normal_saving = 0.0_f64;
            let mut best = None;
            for &(source_stock, from, route, seller, ask, supply, potential) in sources {
                if from == *to || ask * 105 > bid * 100 { continue; }
                let access = policy.access(from, to);
                let land_only = ModeSet::ALL.without(TransportMode::Shipping);
                let modes = if access.blockade { land_only } else { ModeSet::ALL };
                let cost = |rate: u64| ask + (mass.tonnes(1.) * rate as f64).ceil() as i64;
                let saving = |route: &crate::transport::operations::FreightAccess| {
                    let volume = need.min(supply).min(mass.units_fitting(route.slots));
                    (bid - cost(route.fare)).max(0) as f64 * (volume / need)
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
                if landed < bid {
                    if potential && best.is_none_or(|(cost,_,_)| landed < cost) {
                        let funded = world.macro_economy.local[*key].producer_cash / landed.max(1) as f64;
                        best = Some((landed,source_stock, mass.units_fitting(rate.slots).min(funded).min(liquidity)));
                    }
                    if supply < 1. { continue; }
                    if let Some(list) = orders.as_deref_mut() {
                        list.push(Offer { source_stock: source_stock.into(), target_stock: (*key).into(), from: from.into(), to: (*to).into(), seller: seller.into(),
                            buyer: node.unit.clone(), good: (*good).into(), modes, ask, bid, margin: bid - landed, supply, need });
                    }
                }
            }
            if let (Some((_,source,limit)),Some(list)) = (best,bids.as_deref_mut()) {
                list.push((source.into(),(*key).into(),(*good).into(),need,limit));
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

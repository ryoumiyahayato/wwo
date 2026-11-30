//! Daily orders between distinct market catchments. Each reservation carries both physical stock endpoints.
use super::{administration::MarketBook, organization_diplomacy::TradeRestrictions, InitialWorld};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_macro::MAX_DAILY_SHIPMENTS,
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
            let budget = self.macro_economy.markets()[&offer.buyer].trade_budget(&self.ledger);
            let (mass, _, _) = self.macro_economy.regional_freight(&offer.good).expect("bulk offer");
            let Some(path) = self.transport.bulk_route(&offer.from, &offer.to, offer.modes) else { continue };
            let affordable = self.macro_economy.local[&offer.target_stock].producer_cash / offer.ask as f64;
            let desired = amount.min(affordable).min(mass.units_fitting(path.ceiling)).floor();
            if desired < 1. { continue; }
            let slots = mass.slots(desired)?;
            // The published congestion supplement is at most one quarter of base fare.
            // Only marginal budgets need a separate one-slot indicative quote.
            let base = path.route.cost_units as i128;
            let worst_fare = i128::from(slots) * ((base * 5 + 3) / 4);
            let units = if i128::from(budget) >= worst_fare {
                desired
            } else {
                let Ok(sample) = self.transport.quote_bulk(&path, 1, now, i64::MAX) else { continue };
                desired.min(mass.units_at_fare(path.ceiling, sample.fare_centimes(), budget)).floor()
            };
            if units < 1. { continue; }
            let Ok(plan) = self.transport.quote_bulk(&path, mass.slots(units)?, now, now + MINUTES_PER_DAY - 1) else { continue };
            let value = (offer.ask as f64 * units).ceil() as i64;
            let duties: i64 = self.import_duties(&offer.seller, &offer.buyer, Some((&offer.from, &offer.to)), value)
                .into_iter().map(|(_, amount)| amount).sum();
            let landed = value.saturating_add(plan.fare_centimes()).saturating_add(duties);
            // The local wholesaler already funds the goods. Domestic payments move
            // between local tills; for imports book_trade converts that same payment
            // at the clearing house. Only freight and customs need additional float.
            if value as f64 > self.macro_economy.local[&offer.target_stock].producer_cash
                || plan.fare_centimes().saturating_add(duties) > budget || landed > crate::formal_ledger::MAX_AMOUNT
                || landed as f64 >= offer.bid as f64 * units { continue; }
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

    /// A cloth mill can pay more to deliver a tonne of coal than the local
    /// household coal quote when the shipment unlocks a profitable shift.
    /// Only quote a fortnight of actual input requirements against executable
    /// output orders and wholesale cash. The regular freight booking still
    /// debits real money, reserves real slots and transfers existing stock.
    fn industrial_freight_bids(&self) -> BTreeMap<String, BTreeMap<String, (i64, f64)>> {
        const PROCUREMENT_DAYS: f64 = 14.;
        const FREIGHT_SHARE_OF_MARGIN: f64 = 0.5;
        let mut bids = BTreeMap::<String, BTreeMap<String, (i64, f64)>>::new();
        for (plant, completed) in self.industrial_plants() {
            if plant.inputs.is_empty() || self.administration().get(plant.district_id).is_some_and(|d| d.contested)
                || self.dynamic_crises.strikes(plant.district_id,self.clock.current_day()) { continue; }
            let Some(center) = self.administrative_market_book().and_then(|b|b.plant_center(plant)) else {continue;};
            let node = &self.macro_economy.local[center];
            let site = self.private_credit().sites.get(&plant.organization());
            if site.is_some_and(|s| !matches!(s.status,
                super::finance::private_credit::EnterpriseStatus::Operating | super::finance::private_credit::EnterpriseStatus::Acquired)) {continue;}
            let financed = site.map(|s|plant.financed(s,completed));
            let p = financed.as_ref().unwrap_or(plant);
            let orders = p.outputs.iter().map(|(id,&q)| {
                let g=&node.goods[id];
                let daily=g.demanded+g.exports+node.input_orders.get(id).copied().unwrap_or(0.)+node.export_bids.get(id).copied().unwrap_or(0.);
                ((daily*PROCUREMENT_DAYS-g.inventory).max(0.)*1000./q as f64).ceil()
            }).fold(0.,f64::max).min(p.daily_capacity as f64*PROCUREMENT_DAYS);
            let value = |items: &BTreeMap<String,i64>| items.iter().map(|(g,q)|
                node.goods[g].price_centimes as f64 * *q as f64 / 1000.).sum::<f64>();
            let revenue=value(&p.outputs);
            let cost=value(&p.inputs);
            let wages=self.macro_economy.industrial_wage_bill(p,p.workers_per_batch,
                self.dynamic_crises.wage_bp(p.district_id,self.clock.current_day()));
            let margin=revenue-cost-wages;
            if orders<1. || cost<=0. || margin<=0. || node.producer_cash<revenue {continue;}
            // Co-inputs already on the shelf do not compete for the freight
            // premium of a missing input. Across all missing materials the
            // marginal premiums still consume at most half a batch's surplus.
            let missing_cost:f64=p.inputs.iter().filter(|(g,q)| {
                let stock=node.goods[g.as_str()].inventory*1000.+p.remaining_material_milli(g,completed) as f64;
                stock+1000.<=orders*(**q as f64)
            }).map(|(g,q)|node.goods[g].price_centimes as f64 * *q as f64 / 1000.).sum();
            if missing_cost<=0. {continue;}
            for (g,&per_batch) in &p.inputs {
                let local=&node.goods[g];
                let need=(orders*per_batch as f64-p.remaining_material_milli(g,completed) as f64)/1000.-local.inventory;
                if need < 1. {continue;}
                let ceiling=(local.price_centimes as f64*(1.+FREIGHT_SHARE_OF_MARGIN*margin/missing_cost)).floor() as i64;
                let e=bids.entry(center.clone()).or_default().entry(g.clone()).or_default();
                if ceiling>e.0 {*e=(ceiling,need);} else if ceiling==e.0 {e.1=e.1.max(need);}
            }
        }
        bids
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
    let industrial = orders.is_some().then(||world.industrial_freight_bids()).unwrap_or_default();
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
        let can_offer = bids.is_some() && node.population.annual_civilian_labor_hours > 0;
        let processing = if can_offer { world.macro_economy.available_export_recipes(key) } else { BTreeSet::new() };
        for (good, q) in quotes {
            let Some((_, _, liquidity)) = world.macro_economy.regional_freight(good) else { continue };
            let supply = (q.allocated_stock_units - 2.0 * q.demand_units_per_day).min(liquidity);
            let potential = can_offer && (processing.contains(*good)
                || world.macro_economy.commodity_index(good).is_some_and(|i| node.resources.produces(i)));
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
            let (mass, days, liquidity) = world.macro_economy.regional_freight(good).expect("bulk supplier");
            // Residents and workshops need an immediate reserve. Only the part not
            // replenished by local production needs imports over the catalogue horizon.
            let spot_days = days.min(2.);
            let daily_deficit = (q.demand_units_per_day - q.production_units_per_day).max(0.);
            let target = spot_days*q.demand_units_per_day + (days-spot_days)*daily_deficit;
            let need = (target - q.allocated_stock_units).min(liquidity);
            let mill = industrial.get(*key).and_then(|v|v.get(*good)).copied();
            if need < 1.0 && mill.is_none() { continue; }
            let bid = q.unit_centimes;
            let highest = mill.map_or(bid, |m|bid.max(m.0));
            let mut open_saving = 0.0_f64;
            let mut normal_saving = 0.0_f64;
            let mut best = None;
            let domestic_only = world.macro_economy.bulk_terms(good).is_none();
            for &(source_stock, from, route, seller, ask, supply, potential) in sources {
                let industrial_import = domestic_only && seller != node.unit;
                // Regional stock normally clears domestically. A named mill can
                // import a physically quoted input when its own demand and
                // processing margin cover the actual international freight.
                if industrial_import && mill.is_none() { continue; }
                if from == *to || ask * 105 > highest * 100 { continue; }
                let access = policy.access(from, to);
                let land_only = ModeSet::ALL.without(TransportMode::Shipping);
                let modes = if access.blockade { land_only } else { ModeSet::ALL };
                let cost = |rate: u64| ask + (mass.tonnes(1.) * rate as f64).ceil() as i64;
                let saving = |route: &crate::transport::operations::FreightAccess| {
                    let volume = need.min(supply).min(mass.units_fitting(route.slots));
                    // Capacity and the quoted price are per trading day, while
                    // the replenishment backlog spans the catalogue's stock
                    // horizon. Weight the unavailable offer by the day's demand.
                    let daily = q.demand_units_per_day.max(need / days.max(1.)).min(need).max(1.);
                    (bid - cost(route.fare)).max(0) as f64 * (volume / daily).min(1.)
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
                if need>=1. {open_saving = open_saving.max(saving(rate));}
                if let (Some((ceiling, volume)), Some(list)) = (mill, orders.as_deref_mut()) {
                    if supply >= 1. && landed < ceiling && ceiling > bid {
                        list.push(Offer { source_stock: source_stock.into(), target_stock: (*key).into(), from: from.into(), to: (*to).into(),
                            seller: seller.into(), buyer: node.unit.clone(), good: (*good).into(), modes, ask, bid:ceiling,
                            margin:ceiling-landed, supply, need:volume.min(liquidity) });
                    }
                }
                let ordinary = !industrial_import && need >= 1. && landed < bid && ask * 105 <= bid * 100;
                let mill_order = mill.filter(|(ceiling, _)| landed < *ceiling).map_or(0., |(_, volume)| volume);
                let requested = mill_order.max(if ordinary { need } else { 0. });
                // Transmit the funded order to an eligible quarry or processor
                // even when it has no finished stock today. Freight can book
                // only after actual extraction or processing puts goods on sale.
                if potential && requested >= 1. && best.is_none_or(|(cost,_,_,_)| landed < cost) {
                    let funded = world.macro_economy.local[*key].producer_cash / landed.max(1) as f64;
                    best = Some((landed, source_stock, mass.units_fitting(rate.slots).min(funded).min(liquidity), requested));
                }
                if ordinary {
                    if supply < 1. { continue; }
                    if let Some(list) = orders.as_deref_mut() {
                        list.push(Offer { source_stock: source_stock.into(), target_stock: (*key).into(), from: from.into(), to: (*to).into(), seller: seller.into(),
                            buyer: node.unit.clone(), good: (*good).into(), modes, ask, bid, margin: bid - landed, supply, need });
                    }
                }
            }
            if let (Some((_,source,limit,requested)),Some(list)) = (best,bids.as_deref_mut()) {
                list.push((source.into(),(*key).into(),(*good).into(),requested,limit));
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

//! A failed sailing can motivate a coal purchase. Its inquiry never enters
//! the calendar, stores or ledger. Only the separate coal auction can ship.
use super::*;
use crate::{
    formal_bootstrap::freight::pooled_quay_open,
    formal_ledger::TRANSPORT_ACCOUNT,
    formal_macro::MacroEconomy,
    transport::{TransportMode, operations::{BunkerCall, Traffic}},
};

type Room = BTreeMap<String, (i64, i64)>;

struct Sailing {
    first_shortage: f64,
    offer: usize,
    target: usize,
    cost: i64,
    shortage: f64,
}

#[derive(Default)]
pub(super) struct Reserve {
    pub(super) room: (Room, Room),
    failed: Vec<usize>,
    pub(super) carrier: i64,
    pub(super) aden_forecast: i64,
    loading: BTreeMap<String, f64>,
    alternatives: BTreeMap<String, Vec<Sailing>>,
    selected: BTreeMap<usize, usize>,
    supplied: BTreeMap<String, (usize, f64)>,
    pub(super) forecast: i64,
}

fn carrier_cash(world: &InitialWorld) -> i64 {
    world.ledger.registered_account_owner(TRANSPORT_ACCOUNT)
        .and_then(|owner| world.ledger.default_account(owner))
        .filter(|balance| balance.account_id == TRANSPORT_ACCOUNT)
        .map_or(0, |balance| balance.available)
}

// Keep the same berth, slot, loaded displacement and timetable checks as
// settlement. Replace only the missing stock test with the quay's live tariff.
pub(super) fn probe_sea(world: &InitialWorld, plan: Plan, latest: i64) -> io::Result<Plan> {
    let blocked = || io::Error::from(io::ErrorKind::WouldBlock);
    world.transport.price_pooled_steam(plan, Traffic::Trade, latest, |shore, kg| {
        if world.economic_opening.industry_quay_rail() && shore == crate::formal_macro::susu::SHORE {
            return world.macro_economy.quote_pooled_call(&world.transport, shore, kg);
        }
        let (unit, center) = world.macro_economy.pooled_bunker_market(&world.transport, shore)
            .ok_or_else(blocked)?;
        if shore == crate::formal_macro::aden::SHORE && center == crate::formal_macro::aden::CENTER {
            let estimate = world.macro_economy.aden_rate(kg, true)?;
            return Ok(BunkerCall { unit: unit.into(), center, good: "coal".into(), kg, estimate });
        }
        let local = &world.macro_economy.local[&center];
        let stock = local.goods.get("coal").ok_or_else(blocked)?;
        if !(1..=1_000_000_000).contains(&kg) || stock.price_centimes <= 0 { return Err(blocked()); }
        let ticks = stock.ask_ticks_at(stock.price_centimes);
        let cost = crate::formal_household::demand::precise_expense(kg as u64, ticks as u64);
        if cost == 0 || cost > (MAX_AMOUNT - local.receipts_due).max(0) as u64 { return Err(blocked()); }
        Ok(BunkerCall { unit: unit.into(), center, good: "coal".into(), kg, estimate: cost as i64 })
    })
}

fn domestic_rail(world: &InitialWorld, offer: &Offer, route: &crate::transport::Route) -> bool {
    let unit = offer.origin.pool.unit.as_str();
    let network = world.transport.network();
    world.economic_opening.industry_quay_rail() && offer.good.as_str() == "coal"
        && unit == offer.destination.pool.unit && !offer.aggregate
        && route.legs.iter().any(|l| l.mode == TransportMode::Rail)
        && route.legs.iter().all(|l| matches!(l.mode, TransportMode::Rail | TransportMode::Road | TransportMode::Domestic)
            && network.unit_at(&l.from) == Some(unit) && network.unit_at(&l.to) == Some(unit))
}

impl Reserve {
    pub(super) fn freeze(&mut self, world: &InitialWorld, buyers: &BTreeMap<usize, DailyBuyer>) {
        self.room = world.macro_economy.unassigned_coal_room(&world.ledger, buyers);
        self.carrier = carrier_cash(world);
    }

    pub(super) fn approve(&self, day: i64, buyers: &mut BTreeMap<usize, DailyBuyer>) {
        MacroEconomy::approve_coal_buyers(day, buyers, &self.room);
    }

    pub(super) fn failed(&mut self, index: usize, offer: &Offer) {
        if offer.good.as_str() != "coal" && offer.origin.pool.stock != offer.destination.pool.stock {
            self.failed.push(index);
        }
    }

    pub(super) fn collect(&mut self, world: &mut InitialWorld, book: &mut InboundBook,
        offers: &[Offer], buyers: &[Option<DailyBuyer>], used: &[f64]) -> io::Result<()> {
        if self.failed.is_empty() && !world.economic_opening.industry_aden_coal() || self.carrier <= 0 { return Ok(()); }
        // New paid voyages and shipments in the ordinary auction take priority.
        book.bunkers = BunkerOrders::funded(world);
        self.carrier = self.carrier.min(carrier_cash(world));
        // The funded book also contains private shipowners. Identify the
        // actual stops by reference, even for two identical timetables.
        let public: BTreeSet<_> = world.transport.active_bunker_tickets()
            .filter(|(_, plan, _)| plan.pooled_steam())
            .flat_map(|(_, plan, _)| plan.bunker_stops().map(|(_, call)| std::ptr::from_ref(call)))
            .collect();
        let aden_calls = aden::calls(world);
        let mut susu_booked = None;
        for (_, call) in world.funded_bunker_calls() {
            if !public.contains(&std::ptr::from_ref(call)) { continue; }
            if aden_calls.contains(&std::ptr::from_ref(call)) || world.economic_opening.industry_quay_rail()
                && call.center == crate::formal_macro::susu::CENTER {
                self.carrier = self.carrier.saturating_sub(call.estimate).max(0);
                continue;
            }
            let stock = world.macro_economy.local[&call.center].goods["coal"];
            let ticks = stock.ask_ticks_at(stock.price_centimes);
            let payable = crate::formal_household::demand::precise_expense(call.kg as u64, ticks as u64);
            self.carrier = self.carrier.saturating_sub(payable as i64).max(0);
        }
        if self.carrier == 0 { return Ok(()); }
        let paid = book.bunkers.target(crate::formal_macro::aden::SHORE, "coal");
        let covered = aden::covered(world);
        if paid > covered {
            book.quay_coal.insert(crate::formal_macro::aden::SHORE.into(), paid);
        }
        let mut seen = BTreeSet::new();
        for &index in &self.failed {
            let o = &offers[index];
            if !seen.insert(index) { continue; }
            let Some(buyer) = buyers[o.target].as_ref().filter(|b| b.has_room()) else { continue };
            let d = &o.destination.pool;
            let incoming = book.all.get(&(d.stock.clone(), o.good.as_ref().clone())).copied().unwrap_or_default();
            let amount = (o.need - incoming).min(o.supply - used[o.source]);
            let source = &world.macro_economy.local[&o.origin.pool.stock];
            let capital = world.macro_economy.local[&d.stock].producer_cash.floor();
            let budget = world.macro_economy.trade_budget(&d.unit, &world.ledger);
            let Some(limit) = o.limit(world, source.bulk_inventory(&o.good),
                capital, amount, budget, buyer) else { continue };
            let Some(path) = world.transport.station_route(o.origin.station, o.destination.station, o.modes, 1) else { continue };
            if !path.route.legs.iter().any(|leg| leg.mode == TransportMode::Shipping) { continue; }
            let window = DeliveryWindow { cutoff: world.spot_cutoff(), ordinary: o.baseline - incoming };
            let now = world.clock.snapshot().total_minutes;
            let Some(lot) = o.price_path(world, &limit, &path, &mut false, window, now, true)? else { continue };
            let mut ports = BTreeMap::<String, (i64, i64)>::new();
            let mut first = None;
            let mut valid = true;
            for (port, call) in lot.plan.bunker_stops() {
                if !pooled_quay_open(&world.transport, &world.administrative_opening,
                    &world.administrative_state, port, call) { valid = false; break; }
                let address = if call.center == crate::formal_macro::aden::CENTER
                    && world.transport.bunker_shore(port) == Some(crate::formal_macro::aden::SHORE) {
                    crate::formal_macro::aden::SHORE.into()
                } else { call.center.clone() };
                let entry = ports.entry(address.clone()).or_default();
                entry.0 += call.kg;
                entry.1 = entry.1.saturating_add(call.estimate);
                if world.economic_opening.industry_quay_rail() && first.is_none()
                    && address != crate::formal_macro::aden::SHORE && address != crate::formal_macro::susu::CENTER {
                    let stock = world.macro_economy.local[&address].goods["coal"].inventory;
                    let missing = book.bunkers.target(&address, "coal") + entry.0 as f64 / 1000. - stock;
                    // An inbound train is neither bunker stock nor a reason to
                    // re-order the same load at this or a later call.
                    if missing > 1e-9 {
                        let incoming = book.all.get(&(address.clone(), "coal".into())).copied().unwrap_or_default();
                        first = Some((address, (missing - incoming).max(0.)));
                    }
                }
            }
            if !valid || ports.is_empty() { continue; }
            let cost = ports.values().fold(0_i64, |total, p| total.saturating_add(p.1));
            if cost > self.carrier { continue; }
            if world.economic_opening.industry_quay_rail() {
                // Susu is a private quay. Never post a shortage to the
                // inland refinery. Multiple calls use the same physical bin.
                if let Some((kg, _)) = ports.remove(crate::formal_macro::susu::CENTER) {
                    let booked = *susu_booked.get_or_insert_with(|| {
                        let mut total = 0_i64;
                        for (ticket, _, _) in world.transport.active_bunker_tickets() {
                            for (_, _, call, _, boarded) in world.transport.booked_bunker_calls(ticket) {
                                if !boarded && call.center == crate::formal_macro::susu::CENTER && call.good == "coal" {
                                    total = total.saturating_add(call.kg);
                                }
                            }
                        }
                        total
                    });
                    if world.macro_economy.quote_pooled_call(&world.transport,
                        crate::formal_macro::susu::SHORE, kg.saturating_add(booked)).is_err() { continue; }
                }
            }
            if let Some((kg, _)) = ports.remove(crate::formal_macro::aden::SHORE) {
                let target = paid + kg as f64 / 1000.;
                if target > covered {
                    if ports.iter().all(|(id, &(amount, _))| world.macro_economy.local[id].goods["coal"].inventory
                        >= book.bunkers.target(id,"coal") + amount as f64 / 1000.) {
                        let peak = book.quay_coal.entry(crate::formal_macro::aden::SHORE.into()).or_default();
                        if *peak < target {
                            *peak = target;
                            self.aden_forecast = cost;
                        }
                    }
                    continue;
                }
            }
            let mut needs = Vec::new();
            for (center, (kg, _)) in ports {
                let local = &world.macro_economy.local[&center];
                let stock = local.goods["coal"].inventory;
                let inbound = book.all.get(&(center.clone(), "coal".into())).copied().unwrap_or_default();
                let needed = book.bunkers.target(&center, "coal") + kg as f64 / 1000.;
                if stock + inbound + 1e-9 >= needed { continue; }
                let (cash, capital) = self.room.1.get(&center).copied().unwrap_or_default();
                let common = self.room.0.get(&local.unit).map_or(0, |r| r.0);
                if capital <= 0 || cash.max(common) <= 0 { valid = false; break; }
                needs.push((center, needed, needed - stock - inbound));
            }
            if !valid || needs.is_empty() { continue; }
            // No hold for an indicative route. Preserve alternate suppliers
            // until the coal auction actually chooses a payable shipment.
            for (center, needed, shortage) in needs {
                let first_shortage = first.as_ref().filter(|(id, _)| *id == center)
                    .map_or(0., |(_, q)| q.min(shortage));
                let peak = book.quay_coal.entry(center.clone()).or_default();
                *peak = (*peak).max(needed);
                self.alternatives.entry(center).or_default().push(Sailing {
                    offer: index, target: o.target, cost, shortage, first_shortage,
                });
            }
        }
        Ok(())
    }

    pub(super) fn offers(&self, world: &mut InitialWorld, book: &InboundBook) -> Vec<Offer> {
        let mut offers = Vec::new();
        if let Some(markets) = world.administrative_market_book() {
            match_quotes(world, markets, &world.trade_policy(), Some(&BTreeSet::from(["coal"])), None,
                Some(&mut offers), None, None, Some(book));
        }
        let mut routes = BunkerRoutes::default();
        offers.retain_mut(|o| {
            if o.origin.pool.stock == o.destination.pool.stock
                || book.quay_coal.contains_key(&o.origin.pool.stock) { return false; }
            let Some(path) = o.stock_route(world, &mut routes, 1) else { return false };
            let mut legs = path.route.legs.iter().filter(|leg| leg.mode == TransportMode::Shipping);
            let Some(leg) = legs.next() else {
                if !domestic_rail(world, o, &path.route) { return false; }
                let center = &o.destination.pool.stock;
                let Some(options) = self.alternatives.get(center) else { return false };
                let peak = options.iter().map(|s| s.first_shortage).fold(0_f64, f64::max);
                if peak < 0.001 { return false; }
                let incoming = book.all.get(&(center.clone(), "coal".into())).copied().unwrap_or_default();
                o.need = o.need.min(incoming + peak);
                o.baseline = o.baseline.min(o.need);
                return o.can_cover_fare(o.supply.min(peak));
            };
            let at = |port: &str, stock: &str| world.transport.bunker_shore(port)
                .filter(|&shore| !world.economic_opening.industry_aden_coal() || shore != crate::formal_macro::aden::SHORE)
                .and_then(|shore| world.macro_economy.pooled_bunker_market(&world.transport, shore))
                .is_some_and(|(_, center)| center == stock);
            legs.next().is_none() && at(&leg.from, &o.origin.pool.stock) && at(&leg.to, &o.destination.pool.stock)
        });
        offers
    }

    pub(super) fn allow_coal(&mut self, world: &InitialWorld, offer: &Offer, plan: &Plan,
        units: f64, paid: &BunkerOrders) -> bool {
        if domestic_rail(world, offer, plan.route()) {
            if plan.bunker_stops().next().is_some() { return false; }
            let source = &offer.origin.pool.stock;
            let node = &world.macro_economy.local[source];
            let committed = paid.target(source, "coal") + self.loading.get(source).copied().unwrap_or_default();
            let reserve = available_reserve("coal", node.funded_daily_orders("coal"),
                node.public_flows("coal").1, SPOT_DAYS).max(node.reserve_shelf("coal"));
            if node.goods["coal"].inventory < units + committed.max(reserve) { return false; }
            // The train pays the normal dispatch invoice. Only the failed
            // voyage draws on the hypothetical carrier allowance here.
            return self.select_sailing(offer.destination.pool.stock.clone(), units,
                self.carrier.saturating_sub(self.aden_forecast), true);
        }
        let mut legs = plan.route().legs.iter().filter(|l| l.mode == TransportMode::Shipping);
        let Some(leg) = legs.next() else { return false };
        if legs.next().is_some() || offer.good.as_str() != "coal" { return false; }
        let Some(shore) = world.transport.bunker_shore(&leg.to) else { return false };
        let Some((_, destination)) = world.macro_economy.pooled_bunker_market(&world.transport, shore) else { return false };
        let Some((port, call)) = plan.bunker_stops().next() else { return false };
        if world.economic_opening.industry_aden_coal() && (shore == crate::formal_macro::aden::SHORE
            || world.transport.bunker_shore(port) == Some(crate::formal_macro::aden::SHORE)) { return false; }
        if destination != offer.destination.pool.stock || call.center != offer.origin.pool.stock
            || call.center == destination || call.estimate > self.carrier || !world.can_supply_bulk_quay(port, call.kg) {
            return false;
        }
        let node = &world.macro_economy.local[&call.center];
        let loading = self.loading.get(&call.center).copied().unwrap_or_default();
        let fuel = call.kg as f64 / 1000.;
        let committed = paid.target(&call.center, "coal") + loading;
        let daily = node.funded_daily_orders("coal");
        let (_, produced) = node.public_flows("coal");
        let domestic = available_reserve("coal", daily, produced, SPOT_DAYS).max(node.reserve_shelf("coal"));
        if node.goods["coal"].inventory < units + fuel + committed.max(domestic) { return false; }
        let left = self.carrier - call.estimate;
        if !self.select_sailing(destination, units, left, false) { return false; }
        self.loading.insert(call.center.clone(), loading + fuel);
        self.carrier -= call.estimate;
        true
    }

    fn select_sailing(&mut self, destination: String, units: f64, left: i64, rail: bool) -> bool {
        let Some(options) = self.alternatives.get(&destination) else { return false };
        let previous = self.supplied.get(&destination);
        let total = units + previous.map_or(0., |p| p.1);
        // A purchased reserve can support one first sailing at this port.
        // Its later calls share the same forecast. No payment for that
        // future trip is posted, nor can another port reuse its allowance.
        let Some(sailing) = options.iter().find(|s| {
            let cap = if rail { s.first_shortage } else { s.shortage };
            if total > cap + 1e-9 || previous.is_some_and(|p| p.0 != s.offer) { return false; }
            match self.selected.get(&s.target) {
                Some(&index) => s.offer == index && self.forecast <= left,
                None => s.cost <= left - self.forecast,
            }
        }) else { return false };
        if self.selected.insert(sailing.target, sailing.offer).is_none() {
            self.forecast += sailing.cost;
        }
        self.supplied.insert(destination, (sailing.offer, total));
        true
    }
}

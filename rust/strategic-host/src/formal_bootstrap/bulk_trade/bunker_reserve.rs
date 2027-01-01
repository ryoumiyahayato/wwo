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
    // The last alternative is a stopped paid lot, never a wholesale index.
    kit: Option<(usize, u64, u64, i64, Option<(i64, i64)>)>,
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
    use crate::formal_macro::susu::{CENTER, SHORE, SG};
    // Only the dedicated outward oil leg can start the bunker inquiry.
    // Actual offers, kit forecasts and the inbound coal carrier still need
    // their own physical fuel. Never price another port on this exception.
    if world.economic_opening.industry_susu_probe() && plan.route().from == SHORE
        && plan.route().to == SG && plan.route().legs.iter().any(|l| l.segment_id == crate::transport::SUSU_SEA) {
        return world.transport.price_pooled_steam(plan, Traffic::Trade, latest, |shore, kg| {
            let economy = &world.macro_economy;
            if shore != SHORE { return economy.quote_pooled_call(&world.transport, shore, kg); }
            let (unit, center) = economy.pooled_bunker_market(&world.transport, shore)
                .filter(|(_, center)| center == CENTER)
                .ok_or_else(|| io::Error::from(io::ErrorKind::WouldBlock))?;
            let estimate = economy.susu_probe_cost(kg)?;
            Ok(BunkerCall { unit: unit.into(), center, good: "coal".into(), kg, estimate })
        });
    }
    probe_sea_as(world, plan, Traffic::Trade, latest)
}

fn probe_sea_as(world: &InitialWorld, plan: Plan, traffic: Traffic, latest: i64) -> io::Result<Plan> {
    let blocked = || io::Error::from(io::ErrorKind::WouldBlock);
    world.transport.price_pooled_steam(plan, traffic, latest, |shore, kg| {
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
        offers: &[Offer], buyers: &mut [Option<DailyBuyer>], used: &[f64]) -> io::Result<()> {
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
        let susu_booked = std::sync::OnceLock::new();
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
        let started = std::time::Instant::now();
        let now = world.clock.snapshot().total_minutes;
        let mut seen = vec![false; offers.len()];
        // This probe sees the post-auction ledger, before any reserve sale.
        // Source and target include the commodity offset. Only the import
        // allowance differs between domestic and foreign offers to a buyer.
        let mut targets = vec![None; buyers.len()];
        let mut inventory = vec![None; used.len()];
        let cutoff = world.spot_cutoff();
        let mut forecasts = Vec::new();
        let mut restarts = Vec::new();
        for &index in &self.failed {
            let o = &offers[index];
            if std::mem::replace(&mut seen[index], true) { continue; }
            let Some(buyer) = buyers[o.target].as_ref() else { continue };
            let restart = !buyer.has_room();
            if restart && (!world.economic_opening.industry_rubber_reserve() || o.aggregate
                || o.good.as_str() != "natural_rubber" || o.fallback.is_none()) { continue; }
            let d = &o.destination.pool;
            let (incoming, capital, budget, allowances) = targets[o.target].get_or_insert_with(|| {
                let inbound = book.all.get(&(d.stock.clone(), o.good.as_ref().clone())).copied().unwrap_or_default();
                (inbound, world.macro_economy.local[&d.stock].producer_cash.floor(),
                    world.macro_economy.trade_budget(&d.unit, &world.ledger), [None; 2])
            });
            let (incoming, capital, budget) = (*incoming, *capital, *budget);
            let amount = (o.need - incoming).min(o.supply - used[o.source]);
            let stock = *inventory[o.source].get_or_insert_with(||
                world.macro_economy.local[&o.origin.pool.stock].bulk_inventory(&o.good));
            let mut account = None;
            let limit = if restart {
                if o.fallback != Some(o.need - incoming) { continue; }
                let market = &world.macro_economy.local[&d.stock];
                let Some((payer, cap)) = world.macro_economy.rubber_buyer(&d.stock, o.bid,
                    incoming, book.paid_rubber.get(&d.stock).copied().unwrap_or_default(), &world.ledger) else { continue };
                let Some(request) = world.macro_economy.rubber_requests(&d.stock, market.bulk_inventory(&o.good),
                    incoming, o.need, o.bid, &world.ledger).into_iter().find(|r| r.bid == o.bid
                        && world.macro_economy.input_inquiries[&d.stock]["natural_rubber"]
                            .buyers.get(&r.firm).is_some_and(|p| p == payer)) else { continue };
                let amount = amount.min(stock).min(cap - incoming).min(request.maximum);
                if !o.can_cover_fare(amount) { continue; }
                let (budget, separate, capital) = buyer.restart_limits(&self.room,
                    o.origin.pool.unit == d.unit, budget, world.macro_economy.reorder_cash(&d.stock),
                    world.macro_economy.discretionary_import_budget(&d.unit), capital);
                if capital < 1. || budget <= 0 { continue; }
                account = Some(payer.to_owned());
                LotLimit { mass: o.mass, amount, ask: o.ask, capital, budget, separate, whole_units: false }
            } else {
                let domestic = usize::from(o.origin.pool.unit == d.unit);
                let Some(limit) = o.limit_from(world, stock, capital, amount, buyer, ||
                    *allowances[domestic].get_or_insert_with(|| o.buyer_limits(world, buyer, budget)))
                    else { continue };
                limit
            };
            let Some(path) = world.transport.station_route(o.origin.station, o.destination.station, o.modes, 1) else { continue };
            if !path.route.legs.iter().any(|leg| leg.mode == TransportMode::Shipping) { continue; }
            let window = DeliveryWindow { cutoff, ordinary: o.baseline - incoming };
            forecasts.push((index, account, limit, path, window));
        }
        crate::runtime_perf::stage(now - 15, "reserve.routes", started.elapsed());
        let pricing = std::time::Instant::now();
        // Failed sailings are inquiries against the same post-auction calendar.
        // Each inquiry sees the same paid calls and inbound coal, never the
        // tentative maxima in quay_coal. Release its plan on the pricing worker.
        enum Inquiry {
            Aden { target: f64, cost: i64 },
            Ordinary { needs: Vec<(String, f64, f64)>, first: Option<(String, f64)>,
                cost: i64, landed: i64, value: i64 },
        }
        let coal: BTreeMap<_, _> = book.all.iter().filter(|((_, good), _)| good == "coal")
            .map(|((id, _), &amount)| (id.as_str(), amount)).collect();
        let quotes: Vec<_> = forecasts.par_iter().with_min_len(32).map(|(index, account, limit, path, window)|
            -> io::Result<Option<Inquiry>> {
            let Some(lot) = offers[*index].price_path(world, limit, path, &mut false, *window, now, true)?
                else { return Ok(None) };
            let restart = account.is_some();
            let mut ports = BTreeMap::<&str, (i64, i64)>::new();
            let mut first = None;
            for (port, call) in lot.plan.bunker_stops() {
                if !pooled_quay_open(&world.transport, &world.administrative_opening,
                    &world.administrative_state, port, call) { return Ok(None); }
                let address = if call.center == crate::formal_macro::aden::CENTER
                    && world.transport.bunker_shore(port) == Some(crate::formal_macro::aden::SHORE) {
                    crate::formal_macro::aden::SHORE
                } else { call.center.as_str() };
                let entry = ports.entry(address).or_default();
                entry.0 += call.kg;
                entry.1 = entry.1.saturating_add(call.estimate);
                if world.economic_opening.industry_quay_rail() && first.is_none()
                    && address != crate::formal_macro::aden::SHORE && address != crate::formal_macro::susu::CENTER {
                    let stock = world.macro_economy.local[address].goods["coal"].inventory;
                    let missing = book.bunkers.target(address, "coal") + entry.0 as f64 / 1000. - stock;
                    // An inbound train is neither bunker stock nor a reason to
                    // re-order the same load at this or a later call.
                    if missing > 1e-9 {
                        let incoming = coal.get(address).copied().unwrap_or_default();
                        first = Some((address, (missing - incoming).max(0.)));
                    }
                }
            }
            if ports.is_empty() { return Ok(None); }
            let cost = ports.values().fold(0_i64, |total, p| total.saturating_add(p.1));
            if cost > self.carrier { return Ok(None); }
            if world.economic_opening.industry_quay_rail() {
                // Susu is a private quay. Never post a shortage to the
                // inland refinery. Multiple calls use the same physical bin.
                if let Some((kg, _)) = ports.remove(crate::formal_macro::susu::CENTER) {
                    let booked = *susu_booked.get_or_init(|| {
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
                        crate::formal_macro::susu::SHORE, kg.saturating_add(booked)).is_err() { return Ok(None); }
                }
            }
            if let Some((kg, _)) = ports.remove(crate::formal_macro::aden::SHORE) {
                let target = paid + kg as f64 / 1000.;
                if target > covered {
                    if restart { return Ok(None); }
                    let ready = ports.iter().all(|(&id, &(amount, _))| world.macro_economy.local[id].goods["coal"].inventory
                        >= book.bunkers.target(id,"coal") + amount as f64 / 1000.);
                    return Ok(ready.then_some(Inquiry::Aden { target, cost }));
                }
            }
            let mut needs = Vec::new();
            for (center, (kg, _)) in ports {
                let local = &world.macro_economy.local[center];
                let stock = local.goods["coal"].inventory;
                let inbound = coal.get(center).copied().unwrap_or_default();
                let needed = book.bunkers.target(center, "coal") + kg as f64 / 1000.;
                if stock + inbound + 1e-9 >= needed {
                    if restart && stock + 1e-9 < needed { return Ok(None); }
                    continue;
                }
                let (cash, capital) = self.room.1.get(center).copied().unwrap_or_default();
                let common = self.room.0.get(&local.unit).map_or(0, |r| r.0);
                if capital <= 0 || cash.max(common) <= 0 { return Ok(None); }
                needs.push((center.to_owned(), needed, needed - stock - inbound));
            }
            if needs.is_empty() { return Ok(None); }
            Ok(Some(Inquiry::Ordinary { needs, first: first.map(|(id, q)| (id.to_owned(), q)),
                cost, landed: lot.landed, value: lot.value }))
        }).collect();
        crate::runtime_perf::stage(now - 15, "reserve.quotes", pricing.elapsed());
        // Keep original first-failure ordering for errors, ties and alternatives.
        for ((index, account, ..), result) in forecasts.into_iter().zip(quotes) {
            let (mut needs, first, cost, landed, value) = match result? {
                None => continue,
                Some(Inquiry::Aden { target, cost }) => {
                    let peak = book.quay_coal.entry(crate::formal_macro::aden::SHORE.into()).or_default();
                    if *peak < target {
                        *peak = target;
                        self.aden_forecast = cost;
                    }
                    continue;
                }
                Some(Inquiry::Ordinary { needs, first, cost, landed, value }) => (needs, first, cost, landed, value),
            };
            let o = &offers[index];
            let d = &o.destination.pool;
            if let Some(account) = account {
                // Only a single missing ordinary quay can justify a new
                // residual voucher. Neither an inland depot nor a forecast
                // delivery supplies an earlier leg.
                if needs.len() != 1 { continue; }
                let (center, needed, shortage) = needs.pop().unwrap();
                let Some((id, first_shortage)) = first else { continue };
                if id != center || first_shortage < 0.001 || shortage > first_shortage + 1e-9 { continue; }
                let foreign = o.origin.pool.unit != d.unit;
                let bill = if foreign { landed } else { landed - value };
                if bill <= 0 { continue; }
                restarts.push((bill, value, index, foreign, account, center, needed,
                    Sailing {offer:index, target:o.target, cost, shortage, first_shortage}));
                continue;
            }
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
        // Allocate only after the last ordinary restart and detour.
        // This temporary allowance ends with the coal clearing. There is
        // no rubber booking, claim on stock or carry-over to the next day.
        if !restarts.is_empty() {
            restarts.sort_by_key(|r| (r.0, r.1, r.2));
            let mut accounts = BTreeSet::new();
            let mut sources = BTreeSet::new();
            let mut grants = BTreeMap::new();
            let prior_units: BTreeSet<_> = book.quay_coal.keys().filter_map(|key| {
                let stock = if key == crate::formal_macro::aden::SHORE {
                    crate::formal_macro::aden::CENTER
                } else { key.as_str() };
                world.macro_economy.local.get(stock).map(|m| m.unit.as_str())
            }).collect();
            restarts.retain(|(bill,value,index,foreign,account,center,_,_)| {
                let o = &offers[*index];
                if grants.contains_key(&o.target) || accounts.contains(account) || sources.contains(&o.source)
                    || prior_units.contains(o.destination.pool.unit.as_str())
                    || prior_units.contains(world.macro_economy.local[center].unit.as_str()) { return false; }
                accounts.insert(account.clone());
                sources.insert(o.source);
                grants.insert(o.target, (*value,*bill,*foreign));
                true
            });
            MacroEconomy::approve_restarts(world.clock.current_day(), buyers, &grants, &mut self.room);
            for (bill,value,index,foreign,_,center,needed,sailing) in restarts {
                let o = &offers[index];
                let d = &o.destination.pool;
                let buyer = buyers[o.target].as_ref().unwrap();
                let (fees, principal) = buyer.limits(!foreign, world.macro_economy.trade_budget(&d.unit, &world.ledger),
                    0, world.macro_economy.reorder_cash(&d.stock), world.macro_economy.discretionary_import_budget(&d.unit));
                let imported = if foreign { principal.min(value) } else { 0 };
                if !buyer.has_room() || buyer.receiving_cap(world.macro_economy.local[&d.stock].producer_cash.floor()) < value as f64
                    || fees < bill - imported { continue; }
                let peak = book.quay_coal.entry(center.clone()).or_default();
                *peak = (*peak).max(needed);
                self.alternatives.entry(center).or_default().push(sailing);
            }
        }
        if world.economic_opening.industry_kit_coal() && self.kit.is_none() {
            let left = self.carrier.saturating_sub(self.aden_forecast);
            let need = world.stopped_kit_coal(left, probe_sea_as, |w, center| {
                let unit = &w.macro_economy.local.get(center)?.unit;
                if book.quay_coal.keys().any(|key| {
                    let stock = if key == crate::formal_macro::aden::SHORE {
                        crate::formal_macro::aden::CENTER
                    } else { key.as_str() };
                    w.macro_economy.local.get(stock).is_some_and(|m| &m.unit == unit)
                }) { return None; }
                let (cash, capital) = self.room.1.get(center).copied().unwrap_or_default();
                let common = self.room.0.get(unit).map_or(0, |r| r.0);
                if capital <= 0 || cash.max(common) <= 0 { return None; }
                Some((book.bunkers.target(center, "coal"),
                    book.all.get(&(center.to_owned(), "coal".into())).copied().unwrap_or_default()))
            });
            if let Some(n) = need {
                self.kit = Some((offers.len(), n.lot, n.ticket, n.fare, n.tranche));
                book.quay_coal.insert(n.center.clone(), n.target);
                self.alternatives.entry(n.center).or_default().push(Sailing {
                    offer: offers.len(), target: buyers.len(), cost: n.cost,
                    shortage: n.shortage, first_shortage: n.shortage,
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
            return self.select_sailing(world, plan, offer.destination.pool.stock.clone(), units,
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
        if !self.select_sailing(world, plan, destination, units, left, false) { return false; }
        self.loading.insert(call.center.clone(), loading + fuel);
        self.carrier -= call.estimate;
        true
    }

    fn select_sailing(&mut self, world: &InitialWorld, plan: &Plan, destination: String,
        units: f64, left: i64, rail: bool) -> bool {
        let Some(options) = self.alternatives.get(&destination) else { return false };
        let previous = self.supplied.get(&destination);
        let total = units + previous.map_or(0., |p| p.1);
        // A purchased reserve can support one first sailing at this port.
        // Its later calls share the same forecast. No payment for that
        // future trip is posted, nor can another port reuse its allowance.
        let Some(sailing) = options.iter().find(|s| {
            let cap = if rail { s.first_shortage } else { s.shortage };
            if total > cap + 1e-9 || previous.is_some_and(|p| p.0 != s.offer) { return false; }
            if let Some((key, lot, ticket, fare, tranche)) = self.kit {
                if key == s.offer {
                    let extra = if previous.is_some() { 0 } else { s.cost };
                    let current = match tranche {
                        Some((price, by)) => previous.is_none() && total + 1e-9 >= cap
                            && world.tranche_coal_current(lot, ticket, price, plan.arrival_minute(), by),
                        None => world.kit_coal_current(lot, ticket, fare, plan.arrival_minute()),
                    };
                    if !current
                        || !rail && self.forecast.saturating_add(extra) > left.saturating_sub(self.aden_forecast)
                    { return false; }
                }
            }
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

//! Non-binding rubber collection inquiries after spot dispatch and ordinary bids.
//! Only unloaded stock can be sold, at a fresh clearing on the actual day.
use super::*;
mod accumulation;

impl InitialWorld {
    pub(crate) fn validate_rubber_inquiries(&self) -> io::Result<()> {
        for (id, market) in &self.macro_economy.local {
            let Some((_, quantity)) = market.rubber_collection_bid else { continue };
            let bad = || crate::formal_save::invalid("rubber inquiry outside a collecting district");
            let index = self.macro_economy.commodity_index("natural_rubber").ok_or_else(bad)?;
            let node = self.administrative_market_book().and_then(|b| b.nodes.get(id)).ok_or_else(bad)?;
            let limit = node.resources.connected_rubber_limit(index, |d| self.mature_tract_capacity(d));
            if limit <= 0. || quantity > limit + 1e-9 * limit {
                return Err(bad());
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Requests {
    pub extra: Vec<Offer>,
    targets: BTreeSet<usize>,
    accounts: BTreeSet<String>,
}

impl Requests {
    pub fn prior(&mut self, world: &InitialWorld, bid: &Offer) {
        self.targets.insert(bid.target);
        if let Some(row) = world.macro_economy.input_inquiries.get(&bid.destination.pool.stock)
            .and_then(|rows| rows.get("natural_rubber")) {
            self.accounts.extend(row.buyers.values().cloned());
        }
    }

    pub fn place(mut self, world: &mut InitialWorld,
        inputs: &BTreeMap<String, crate::formal_macro::LocalInputs>, inbound: &InboundBook,
        capital: &mut BTreeMap<String, f64>, budgets: &mut BTreeMap<String, i64>,
        imports: &mut BTreeMap<String, i64>, reorders: &mut BTreeMap<String, i64>,
        routes: &mut BunkerRoutes) -> io::Result<()> {
        const GOOD: &str = "natural_rubber";
        if !world.economic_opening.industry_susu() { return Ok(()); }
        let carts = world.economic_opening.industry_rubber_carts();
        let mut calendars = BTreeMap::new();
        let mut retry = BTreeSet::new();
        let mut delayed = BTreeSet::new();
        let landing = world.economic_opening.industry_rubber_landing();
        let balance = world.economic_opening.industry_rubber_balance();
        let windows_enabled = world.economic_opening.industry_rubber_windows();
        let mut skipped = BTreeMap::<usize, Vec<accumulation::Window>>::new();
        let minimum_draw = world.macro_economy.rubber_draw_minimum();
        // Exhaust single and uninterrupted lots for all buyers first.
        for (accumulate, after_gap, revisit) in [
            (false, false, false), (true, false, false), (true, true, false), (true, false, true)
        ] {
          if revisit && skipped.is_empty() { break; }
          if after_gap && delayed.is_empty() { continue; }
          if accumulate && !after_gap && !revisit && retry.is_empty() { continue; }
          for (index, bid) in self.extra.iter().enumerate() {
            if revisit {
                if !skipped.contains_key(&index) { continue; }
            } else if after_gap {
                if !delayed.contains(&index) { continue; }
            } else if accumulate && !retry.contains(&index) { continue; }
            if self.targets.contains(&bid.target) { continue; }
            let from = &bid.origin.pool;
            let to = &bid.destination.pool;
            let economy = &world.macro_economy;
            let incoming = inbound.all.get(&(to.stock.clone(), GOOD.into())).copied().unwrap_or_default();
            let paid = inbound.paid_rubber.get(&to.stock).copied().unwrap_or_default();
            let Some((payer, cap, cover)) = economy.rubber_buyer_window(&to.stock, bid.bid, incoming, paid, &world.ledger) else { continue };
            if self.accounts.contains(payer) { continue; }
            let open = bid.need.min(cap) - incoming;
            // Any actual sale since matching retires this extra request.
            if Some(open) != bid.fallback || from.stock == to.stock { continue; }
            let Some(input) = inputs.get(&from.stock) else { continue };
            let seller = &economy.local[&from.stock];
            if seller.export_bids.contains_key(GOOD) || seller.rubber_collection_bid.is_some() { continue; }
            let (_, days, _) = economy.center_terms(GOOD).expect("rubber terms");
            let protected = available_reserve(GOOD, seller.funded_daily_orders(GOOD),
                seller.public_flows(GOOD).1, days).max(seller.reserve_shelf(GOOD));
            let shelf = (seller.bulk_inventory(GOOD) - protected).max(0.);
            let held = shelf + economy.pending_rubber(&from.stock, input);
            if open - held < minimum_draw { continue; }

            // Keep the collecting district's own wage and haulage pools
            // separate from the machine buyer's freight and invoice limits.
            let float = *capital.entry(from.stock.clone()).or_insert_with(|| seller.producer_cash.floor());
            let wage = 0.72 * seller.goods[GOOD].unit_price();
            let room = (open - held).min(float / wage);
            let (shift, delay, cart) = if accumulate || carts {
                let Some((q, days, fee)) = seller.short_legs.rubber_room_today(world.clock.current_day()) else { continue };
                (room.min(q), days, fee)
            } else { economy.rubber_shift(&from.stock, input, room) };
            if shift < minimum_draw || delay < 1 { continue; }
            let haul = *budgets.entry(from.unit.clone()).or_insert_with(|| economy.trade_budget(&from.unit, &world.ledger));
            if haul < cart { continue; }
            let now = world.clock.snapshot().total_minutes;
            let horizon = cover.min(days).min(120.).floor() as i64;
            let deadline = now.saturating_add(horizon.saturating_mul(MINUTES_PER_DAY));
            let windows = if revisit {
                // Each candidate retained its original day, paid unloads and
                // handling costs. Other inquiries can only reduce shared cash.
                let mut options = skipped.remove(&index).unwrap_or_default();
                options.retain(|w| w.haul_cost <= haul && w.first <= shift);
                options.sort_by_key(|w| w.next);
                options.dedup_by_key(|w| w.next);
                options
            } else if carts {
                if horizon < 1 { continue; }
                let Some(store) = seller.warehouse.as_ref() else { continue };
                let calendar = calendars.entry((from.stock.clone(), horizon)).or_insert_with(||
                    economy.rubber_cart_window(&from.stock, world.clock.current_day(), horizon as usize));
                let Some(calendar) = calendar.as_ref() else { continue };
                let mut options = accumulation::windows(store, now, seller.bulk_inventory(GOOD),
                    protected, room, shift, delay, cart, haul, calendar.clone(), accumulate, after_gap, minimum_draw);
                // A loading day can also be an earlier cart's unloading day.
                // The calendar already nets paid traffic of every commodity.
                if landing && !accumulate && !options.is_empty()
                    && calendar.iter().enumerate().any(|(i, &(paid, free))|
                        (paid > 0. && i as i64 > delay + 1)
                        || (i > 1 && i <= 30 && free < shift + 0.001)
                        || (i as i64 > delay + 1 && i as i64 <= delay + 30 && free < 0.001)) {
                    delayed.insert(index);
                }
                if !accumulate && options.first().is_some_and(|w| room - w.first >= minimum_draw) {
                    retry.insert(index);
                }
                if balance {
                    // An anticipated arrival cannot raise the buyer's net ceiling.
                    for w in &mut options { w.amount = w.amount.min(open); }
                }
                options.retain(|w| w.next < deadline && w.amount > w.prior
                    && w.yield_first > 0. && bid.can_cover_fare(w.amount));
                // Keep the earliest indicative load, a larger intermediate
                // load and the last. Actual departure and taxes can reject all.
                if options.len() > 3 {
                    let middle = options.len() / 2;
                    let last = options.len() - 1;
                    options = options.into_iter().enumerate().filter_map(|(i,w)| {
                        if i == 0 || i == middle || i == last { return Some(w); }
                        if windows_enabled { skipped.entry(index).or_default().push(w); }
                        None
                    }).collect();
                }
                options
            } else {
                let (amount, next, haul_cost) = if accumulate {
                    let Some(store) = seller.warehouse.as_ref() else { continue };
                    let Some(projection) = accumulation::project(store, now, shelf, room,
                        shift, delay, cart, haul, cover.min(days)) else { continue };
                    projection
                } else {
                    (open.min(held + shift), now + (2 + delay) * MINUTES_PER_DAY, cart)
                };
                vec![accumulation::Window { amount, next, haul_cost, prior: held, first: shift, yield_first: 1. }]
            };
            if windows.is_empty() { continue; }
            let available = *budgets.entry(to.unit.clone()).or_insert_with(|| economy.trade_budget(&to.unit, &world.ledger));
            let cash = *capital.entry(to.stock.clone()).or_insert_with(|| economy.local[&to.stock].producer_cash.floor());
            let reorder = *reorders.entry(to.stock.clone()).or_insert_with(|| economy.reorder_cash(&to.stock));
            let foreign = from.unit != to.unit;
            let separate = if foreign {
                *imports.entry(to.unit.clone()).or_insert_with(|| economy.discretionary_import_budget(&to.unit))
            } else { MAX_AMOUNT };
            let payer = payer.to_owned();
            let mut route = None;
            // Collect before production each day. Tomorrow's shift can load
            // the following day and must still complete the cart journey.
            let window = DeliveryWindow { cutoff: world.spot_cutoff(), ordinary: open };
            let mut selected = None;
            let mut probes = 0;
            let mut route_terms = None;
            for w in windows {
                let fees = available - if foreign { 0 } else { w.haul_cost };
                let budget = fees.saturating_add(reorder).min(MAX_AMOUNT);
                if budget <= 0 || cash < 1. { continue; }
                let later = !carts && !accumulate && world.economic_opening.industry_rubber_lots() && w.amount < open;
                if !bid.can_cover_fare(w.amount) {
                    if later { retry.insert(index); }
                    continue;
                }
                if route.is_none() { route = bid.stock_route(world, routes, 1); }
                let Some(path) = route.as_ref() else { break };
                let limit = LotLimit { mass: bid.mass, amount: w.amount, ask: bid.ask, capital: cash,
                    budget, separate, whole_units: false };
                if revisit {
                    // At most four further dispatch checks across both cart
                    // patterns. A later load never revives a sampled day.
                    if probes >= 4 { break; }
                    let (last, bp) = *route_terms.get_or_insert_with(|| {
                        let minutes = i64::try_from(path.route.travel_minutes).unwrap_or(i64::MAX);
                        let last = deadline.saturating_sub(minutes)
                            .saturating_sub(world.rail_interchange_wait(&path.route));
                        let bp = if foreign { world.transport.marine_cover_bp(&path.route) } else { 0 };
                        (last, bp)
                    });
                    if w.next > last || path.ceiling == 0 { break; }
                    if !w.worth_repricing(bid, path.route.cost_units, &limit, bp) { continue; }
                    probes += 1;
                }
                let Some(lot) = bid.quote_path_at(world, &limit, path, &mut false, window, w.next)? else {
                    if later { retry.insert(index); }
                    continue;
                };
                if carts {
                    if lot.plan.arrival_minute() > deadline || lot.units <= w.prior { continue; }
                } else if accumulate && (lot.units <= held + shift || lot.plan.arrival_minute() >
                    now.saturating_add((cover.min(days) * MINUTES_PER_DAY as f64).floor() as i64)) { continue; }
                let net = ((lot.units - w.prior) / w.yield_first).min(w.first);
                // minimum_restart still prices a whole-kg ticket. Request only
                // its uncovered collection after losses, never the full ticket.
                if net < minimum_draw || !net.is_finite() { continue; }
                selected = Some((lot, fees, net));
                break;
            }
            let Some((lot, fees, net)) = selected else { continue };
            let dedicated = lot.value.min(separate);
            let shared = lot.landed - dedicated;
            let local = (shared - fees).max(0);
            *capital.get_mut(&from.stock).unwrap() -= wage * net;
            *budgets.get_mut(&from.unit).unwrap() -= cart;
            *capital.get_mut(&to.stock).unwrap() -= lot.value as f64;
            *budgets.get_mut(&to.unit).unwrap() -= shared - local;
            *reorders.get_mut(&to.stock).unwrap() -= local;
            if foreign { *imports.get_mut(&to.unit).unwrap() -= dedicated; }
            self.targets.insert(bid.target);
            self.accounts.insert(payer);
            #[cfg(test)]
            if let Some(row) = world.macro_economy.input_inquiries.get_mut(&to.stock)
                .and_then(|rows| rows.get_mut(GOOD)) {
                row.restart_routes.push(format!("collection_from={} inquiry_t={net} held_t={held} priced_t={} landed_centimes={} cart_days={delay}",
                    from.stock, lot.units, lot.landed));
            }
            world.macro_economy.local.get_mut(&from.stock).unwrap().rubber_collection_bid =
                Some((world.clock.current_day(), net));
          }
        }
        Ok(())
    }
}

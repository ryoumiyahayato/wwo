//! Last-resort stock lots for cash-backed machine inputs. The same calendar,
//! receiving capital and daily voucher apply to every candidate size.
use super::*;

impl InitialWorld {
    // The ordinary auction has closed. Only a still-unfilled account may
    // ask for an increment. Quote against the remaining real timetable
    // before assigning any of the opening cash left over for port coal.
    pub(super) fn prepare_restarts(&mut self, retries: Vec<Candidate>, offers: &mut [Offer],
        incoming: &[f64], used: &[f64], buyers: &mut [Option<DailyBuyer>],
        reserve: &mut bunker_reserve::Reserve, paths: &mut Vec<DispatchPath>,
        routes: &mut BunkerRoutes, secondary: bool, last: bool, rail: &mut Vec<Candidate>,
        detours: &mut steel::Detours) -> io::Result<Vec<Candidate>> {
        let day = self.clock.current_day();
        let mut queue = Vec::new();
        let mut quotes = BTreeMap::new();
        for mut candidate in retries {
            let o = &mut offers[candidate.index];
            let open = o.need - incoming[o.target];
            if o.fallback != Some(open) { continue; }
            let d = &o.destination.pool;
            let source = &o.origin.pool;
            let amount = open.min(o.supply - used[o.source])
                .min(self.macro_economy.local[&source.stock].goods[o.good.as_str()].inventory);
            if !o.can_cover_fare(amount) { continue; }
            let domestic = source.unit == d.unit;
            let buyer = buyers[o.target].get_or_insert_with(|| DailyBuyer::request(day, &d.unit, &d.stock, &o.good));
            let (budget, separate, capital) = buyer.restart_limits(&reserve.room, domestic,
                self.macro_economy.trade_budget(&d.unit, &self.ledger),
                self.macro_economy.reorder_cash(&d.stock),
                self.macro_economy.discretionary_import_budget(&d.unit),
                self.macro_economy.local[&d.stock].producer_cash.floor());
            if capital < 1. || budget <= 0 { continue; }
            if let Some(row) = self.macro_economy.input_inquiries.get_mut(&d.stock)
                .and_then(|rows| rows.get_mut(o.good.as_str())) { row.cash_checked += 1; }
            let limit = LotLimit { mass: o.mass, amount, ask: o.ask, capital, budget, separate, whole_units: false };
            let window = DeliveryWindow { cutoff: self.spot_cutoff(), ordinary: open };
            let quote = if last {
                candidate.quote_steel_detour(self, o, paths, limit, window, detours)?
            } else if secondary {
                candidate.quote_rail(self, o, paths, limit, window)?
            } else {
                o.quote_stock(self, limit, false, &mut paths[o.pair], window, routes)?
            };
            if secondary && quote.is_none() {
                if !last && domestic && self.economic_opening.industry_steel()
                    && o.good.as_str() == "steel" && !o.aggregate && !candidate.spot {
                    rail.push(candidate);
                }
                continue;
            }
            let path = &paths[o.pair];
            #[cfg(test)]
            if !secondary {
                if let Some(route) = &path.primary {
                    restart_rail::record(self, o, limit, route, false, path.full, quote.as_ref());
                }
            }
            if let Some(row) = self.macro_economy.input_inquiries.get_mut(&o.destination.pool.stock)
                .and_then(|rows| rows.get_mut(o.good.as_str())) {
                row.route_checked += usize::from(path.primary.is_some());
                row.departures += usize::from(path.primary.is_some() && !path.full);
                if let Some(lot) = &quote {
                    if row.minimum.is_none_or(|(units, bill)| (lot.units, lot.landed) < (units, bill)) {
                        row.minimum = Some((lot.units, lot.landed));
                    }
                }
            }
            let Some(lot) = quote else {
                if path.primary.is_none() && (buyer.has_room()
                    || self.economic_opening.industry_rubber_reserve() && !secondary
                        && o.good.as_str() == "natural_rubber" && !o.aggregate) {
                    reserve.failed(candidate.index, o);
                }
                if !secondary && self.economic_opening.industry_service() && path.primary.is_some() {
                    rail.push(candidate);
                }
                continue;
            };
            let bill = if domestic { lot.landed - lot.value } else { lot.landed };
            if bill <= 0 { continue; }
            let cost = (lot.value, bill, !domestic);
            let choice = quotes.entry(o.target).or_insert(cost);
            if (bill, lot.value) < (choice.1, choice.0) { *choice = cost; }
            queue.push(candidate);
        }
        // Another seller at the original terms has priority. Check the
        // whole book before considering an alternative for this buyer.
        rail.retain(|candidate| !quotes.contains_key(&offers[candidate.index].target));
        crate::formal_macro::MacroEconomy::approve_restarts(day, buyers, &quotes, &mut reserve.room);
        Ok(queue)
    }
}

impl Offer {
    pub(super) fn minimum_restart(&self, world: &InitialWorld, limit: &LotLimit,
        route: &BulkRoute, full: &mut bool, window: DeliveryWindow, now: i64, probe: bool,
        duties: impl Fn(i64) -> i64) -> io::Result<Option<Lot>> {
        let cap = limit.amount.min(limit.capital / limit.ask).min(limit.mass.units_fitting(route.ceiling));
        // Every leg charges its base tariff per whole tonne. Higher loads
        // cannot repair a spread below even the unrounded base tariff.
        if cap < 0.001 || limit.ask + limit.mass.tonnes(1.) * route.route.cost_units as f64 >= self.bid {
            return Ok(None);
        }
        // The ordinary auction and its alternate routes have already run.
        // A profitable smaller load cannot satisfy the extra steel request.
        let first_kg = if let Some(request) = self.steel_request.as_ref()
            .filter(|_| world.economic_opening.industry_steel_lot()) {
            let Some(kg) = request.first_extra_kg(self.fallback.unwrap_or_default()) else {
                return Ok(None);
            };
            if kg as f64 / 1000. > cap { return Ok(None); }
            kg
        } else { 1 };
        let last = limit.mass.slots(cap)?.min(route.ceiling);
        for load in 1..=last {
            let amount = cap.min(limit.mass.units_fitting(load));
            // One quote at the top of the slot finds the affordable upper
            // bound. All smaller quantities in this slot use the same plan.
            let bounded = LotLimit { amount, ..*limit };
            let Some(mut lot) = bounded.quote_departure(world, route, now, &duties, full, false, probe)?
                else { break };
            if lot.plan.load_units() != load { break; }
            let price = self.bid * saleable_at(world, &self.origin.pool.stock, &self.good, &lot.plan, now);
            let spread = price - limit.ask;
            if spread <= 0. { continue; }
            let fare = lot.plan.fare_centimes();
            let mut milli = limit.mass.milli_fitting(load - 1) + 1;
            let high = lot.units;
            // Round lower bounds down and check the strict comparison on
            // the real invoice. Rounded goods, duty and premium never fall
            // within a slot. Skip straight to the quantity covering both
            // the current bill and freight plus tax at the unrounded spread.
            let lower = |cost: i64, rate: f64| (cost as f64 * 1000. / rate).floor() as i64;
            milli = milli.max(first_kg).max(lower(fare, spread));
            while milli as f64 / 1000. <= high {
                let units = milli as f64 / 1000.;
                let value = (units * limit.ask).ceil() as i64;
                let fees = fare.saturating_add(duties(value));
                let landed = value.saturating_add(fees);
                if (landed as f64) < price * units && limit.mass.slots(units)? == load {
                    lot.units = units;
                    lot.value = value;
                    lot.landed = landed;
                    if window.admits(&lot) { return Ok(Some(lot)); }
                    break;
                }
                milli = (milli + 1).max(lower(landed, price)).max(lower(fees, spread));
            }
        }
        Ok(None)
    }
}

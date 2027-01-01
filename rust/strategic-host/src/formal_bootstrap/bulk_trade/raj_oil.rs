//! Household lamp receipts for markets with separate purchase and burn records.
//! Private lamp oil offsets only the owning wallet's next burns.
//! The auction still subtracts public shelves and inbound cargo once.
use super::{InitialWorld, SPOT_DAYS};
use crate::formal_macro::LocalMarket;

pub(in crate::formal_bootstrap) struct Lamps {
    first_checkout: Option<i64>,
    pub(super) arrival_replacement: bool,
    classes: [[f64; 2]; 5],
    held: [f64; 5],
    pending: f64,
    wallet_bids: Option<[u64; 5]>,
    other: f64,
    protected_other: f64,
}

// A quotation for the next refinery shift, not a household cash hold.
// The ordinary spot order survives. The extra is at most one day's
// replacement when the actual ship reaches this same receiving shelf.
pub(super) struct RefineryCall<'a> {
    pub(super) lamps: &'a Lamps,
    pub(super) days: f64,
    pub(super) produced: f64,
    pub(super) covered: f64,
    pub(super) ordinary: f64,
    pub(super) outstanding: f64,
    pub(super) incoming: f64,
    pub(super) timed: &'a [(i64, f64)],
}

impl RefineryCall<'_> {
    pub(super) fn limit(&self, horizon: f64) -> f64 {
        self.with_cover(horizon, self.covered)
    }

    fn with_cover(&self, horizon: f64, covered: f64) -> f64 {
        let end = horizon.min(self.days).max(0.);
        // Differences of cumulative purchases use each class's private
        // stock once. An unpaid balance cannot become a recurring burn.
        let marginal = self.lamps.purchase(end) - self.lamps.purchase((end - 1.).max(0.))
            - self.produced;
        let deficit = self.lamps.target(end, self.produced) - covered;
        self.ordinary.max(marginal.min(deficit)).min(self.outstanding).max(0.)
    }

    pub(super) fn delivered(&self, now: i64, arrival: i64) -> f64 {
        let elapsed = arrival.saturating_sub(now).max(0);
        let horizon = elapsed as f64 / super::MINUTES_PER_DAY as f64;
        if horizon > self.days { return self.ordinary.min(self.outstanding).max(0.); }
        // Midnight unloading precedes checkout. A later paid lot still
        // reduces outstanding for the full horizon, but cannot light this day.
        let day = horizon.ceil();
        let close = now.saturating_add((day as i64).saturating_mul(super::MINUTES_PER_DAY));
        let later = self.timed.iter().filter(|(eta, _)| *eta > close)
            .map(|(_, units)| *units).sum::<f64>().min(self.incoming);
        self.with_cover(day, self.covered - later)
    }
}

impl InitialWorld {
    pub(super) fn lamp_port(&self, unit: &str) -> bool {
        self.economic_opening.industry_lamp_ports()
            && matches!(unit, "german_empire" | "british_isles_1900" | "country_fra" | "empire_of_japan")
            || self.economic_opening.industry_romanian_lighting() && unit == "kingdom_of_romania"
    }

    // Keep the full cargo book for space, title and future commitments.
    // Only the cap on a short replacement can disregard an unusable lot.
    pub(in crate::formal_bootstrap) fn raj_outside_cover(&self, unit: &str, good: &str,
        eta: i64, reservation: Option<u64>) -> bool {
        if good != "kerosene" || unit != "cshapes_gw_750"
            || !self.economic_opening.industry_raj_oil_trade() { return false; }
        let Some((_, days, _)) = self.macro_economy.center_terms(good) else { return false };
        let now = self.clock.snapshot().total_minutes;
        let end = now.saturating_add((days * super::MINUTES_PER_DAY as f64) as i64);
        if let Some(id) = reservation {
            if self.transport.held(id).is_some() || self.transport.return_arrival_minute(id).is_some() {
                return true;
            }
            let Some(plan) = self.transport.plan(id) else { return true };
            if plan.arrival_minute() > end || plan.arrival_minute() < now && self.transport.completed(id).is_none() {
                return true;
            }
        }
        eta > end
    }

    pub(in crate::formal_bootstrap) fn distribution_surplus(&self, unit: &str, good: &str) -> f64 {
        let economy = &self.macro_economy;
        let node = &economy.local[&economy.markets()[unit].id];
        let Some(oil) = self.raj_lamps(node, good) else { return economy.aggregate_surplus(unit, good); };
        let Some((_, days, liquidity)) = economy.freight_terms(good) else { return 0. };
        // Retain the fallback warehouse's ten days of physical demand.
        let stock = node.goods[good];
        let keep = (stock.demanded * 10.).max(oil.reserve(days, node.public_flows(good).1));
        (stock.inventory - keep).min(liquidity - stock.exports).max(0.)
    }

    pub(in crate::formal_bootstrap) fn raj_lamps(&self, node: &LocalMarket, good: &str) -> Option<Lamps> {
        if good != "kerosene" { return None; }
        let eligible = match node.unit.as_str() {
            "cshapes_gw_750" => self.economic_opening.industry_raj_distribution(),
            "qing_empire" | "cshapes_gw_850" => self.economic_opening.industry_lamp_orders(),
            unit => self.economic_opening.industry_lamp_orders()
                && self.economic_opening.kerosene_only_checkout(unit),
        };
        if !eligible { return None; }
        // The resident settlement writes these receipts before advancing
        // last_settlement_hour. Freight clears before the trade tape closes.
        // At restart the same receipts survive, unlike the live oil meter.
        let day = self.macro_economy.last_settlement_hour() / 24;
        if day <= 0 || !(0..=1).contains(&(self.clock.current_day() - day)) { return None; }
        let classes = node.class_checkout.as_ref()?.get(good)?.amounts;
        let held = node.seasonal.pantry.get(good).copied().unwrap_or_default();
        let [sold, pending] = node.funded_household_orders(good);
        let other = (node.funded_daily_orders(good) - sold - pending).max(0.);
        let household = classes.iter().map(|q| q[0]).sum::<f64>();
        let protected_other = (node.public_flows(good).0 - household).max(other);
        // A funded refinery inquiry can also cover the day of delivery.
        // Eligibility is tied to this receiving shelf's settled wallets.
        let arrival_replacement = match node.unit.as_str() {
            "cshapes_gw_750" => self.economic_opening.industry_raj_oil_trade(),
            "united_states_1900" => self.economic_opening.industry_american_oil_trade(),
            "german_empire" => self.economic_opening.industry_german_lighting(),
            "kingdom_of_romania" => self.economic_opening.industry_romanian_lighting(),
            "british_isles_1900" | "country_fra" | "empire_of_japan" => self.economic_opening.industry_lamp_imports(),
            _ => false,
        };
        let wallet_bids = if self.economic_opening.industry_lamp_room() { node.lamp_ticket(day) } else { None };
        let first_checkout = (self.economic_opening.industry_still_arrivals() && wallet_bids.is_some())
            .then(|| (day + 1) * super::MINUTES_PER_DAY);
        Some(Lamps { first_checkout, classes, held, pending, wallet_bids, other, protected_other, arrival_replacement })
    }
}

impl Lamps {
    // Hiring after close and production at the next midnight use the same
    // receipt date. A shipment unloading at that midnight precedes checkout.
    // Return the gross shelf target: the caller nets earlier shifts once.
    pub(in crate::formal_bootstrap) fn timely_refill(&self, book: &super::InboundBook,
        center: &str, node: &LocalMarket, plant: &crate::formal_enterprise::IndustrialPlant,
        days: f64, sold: f64, incoming: f64, committed: f64) -> f64 {
        let Some(first) = self.first_checkout else { return 0. };
        let Some(timed) = book.paid_lamps.get(center) else { return 0. };
        let good = "kerosene";
        let Some(&qty) = plant.outputs.get(good) else { return 0. };
        if qty <= 0 || sold <= committed || incoming <= 0. || days <= 0. { return 0.; }
        let stock = node.bulk_inventory(good);
        let produced = node.public_flows(good).1;
        // Even late ships consume room over the full purchasing horizon.
        let room = self.target(days, produced) - stock - incoming;
        if room <= committed { return 0.; }
        let mut peak = 0_f64;
        for d in 1..=days.min(7.).ceil() as i64 {
            let close = first + (d - 1) * super::MINUTES_PER_DAY;
            // Unknown dates, merchant lots and unverified tickets stay
            // covered. Do not release a second order for the same deficit.
            let late = timed.iter().filter(|(eta, _)| *eta > close)
                .map(|(_, q)| *q).sum::<f64>().min(incoming);
            if late <= 0. { break; }
            let horizon = days.min(d as f64);
            let need = self.reserve(horizon, produced).min(self.target(horizon, produced));
            peak = peak.max(need - stock - (incoming - late));
        }
        let request = peak.min(sold).min(room);
        if request <= committed { return 0.; }
        // The normal remainder rule may round a small deficit to a whole
        // charge. Never let that charge overflow the full-period ceiling.
        let lots = plant.output_lots(good, qty);
        let n = lots.funded_batches(request - committed);
        if n <= 0 { return 0.; }
        if lots.total(n) as f64 / 1000. > room - committed {
            return committed + lots.total(n - 1) as f64 / 1000.;
        }
        request
    }

    pub(super) fn russian_replacement(&self, world: &InitialWorld, bid: &super::Offer) -> bool {
        world.economic_opening.industry_russian_delivery()
            && self.wallet_bids.is_some()
            && bid.destination.pool.unit == "russian_empire"
            && bid.origin.pool.unit == bid.destination.pool.unit
            && bid.origin.pool.stock != bid.destination.pool.stock
            && bid.shift_supply.is_some()
    }

    // A domestic shelf pair can still be routed through a foreign port.
    // Only the extra delivery-day call requires a wholly domestic path.
    pub(super) fn domestic_path(world: &InitialWorld, path: &super::BulkRoute) -> bool {
        let net = world.transport.network();
        !path.route.legs.is_empty() && path.route.legs.iter().all(|leg|
            net.unit_at(&leg.from) == Some("russian_empire")
                && net.unit_at(&leg.to) == Some("russian_empire"))
    }

    fn total(&self, days: f64, protect: bool) -> f64 {
        // Checkout records [need after vegetable substitution, actual burn].
        // A funded shortfall is one outstanding lot, never a daily rate.
        let index = if protect { 0 } else { 1 };
        let non_household = if protect { self.protected_other } else { self.other };
        if let Some(bids) = self.wallet_bids {
            return days * non_household + LocalMarket::lamp_window(&self.classes, self.held, bids, days, protect);
        }
        let net = self.classes.iter().zip(self.held).map(|(row, held)|
            (days * row[index] - held).max(0.)).sum::<f64>();
        days * non_household + net.max(self.pending)
    }

    pub(in crate::formal_bootstrap) fn purchase(&self, days: f64) -> f64 {
        self.total(days, false)
    }

    // Cover the full spot window. Count replacement output only for the
    // later days, without applying private stock to a second interval.
    fn cover(&self, days: f64, produced: f64, protect: bool) -> f64 {
        let first = SPOT_DAYS.min(days);
        self.total(first, protect).max(self.total(days, protect) - (days - first) * produced)
    }

    pub(in crate::formal_bootstrap) fn target(&self, days: f64, produced: f64) -> f64 {
        self.cover(days, produced, false)
    }

    pub(in crate::formal_bootstrap) fn reserve(&self, days: f64, produced: f64) -> f64 {
        self.cover(days.min(7.), produced, true)
    }
}

#[cfg(test)]
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn observe_raj_distribution(&self, day: i64, days: f64) {
        use std::collections::BTreeMap;
        let economy = &self.macro_economy;
        let good = "kerosene";
        let bookings = self.economic_opening.industry_raj_oil_trade().then(|| self.inbound_book());
        for id in ["market:center:hub:cshapes_gw_750:yenangyaung", "market:center:place:rangoon",
            "market:center:place:kolkata", "market:center:place:bombay"] {
            let Some(node) = economy.local.get(id) else {
                eprintln!("B3 D{day} market={id} raj_oil=unbound");
                continue;
            };
            if id.ends_with(":yenangyaung") {
                let (waiting, transit) = node.short_legs.origin_and_transit("crude_petroleum");
                eprintln!("B3 D{day} market={id} crude_waiting_t={waiting} crude_short_haul_t={transit}");
            }
            let Some(oil) = self.raj_lamps(node, good) else { continue };
            let produced = node.public_flows(good).1;
            let shelf = node.goods[good].inventory;
            let keep = oil.reserve(days, produced).max(node.reserve_shelf(good));
            eprintln!("B3 D{day} market={id} kerosene_t shelf={shelf} spot={} target={} protected={keep} spare={} pending={} producer_cash_centimes={}",
                oil.purchase(SPOT_DAYS), oil.target(days, produced), (shelf - keep).max(0.), oil.pending, node.producer_cash);
            if let Some(book) = &bookings {
                let key = (id.to_owned(), good.to_owned());
                let near = (book.soon.get(&key).copied().unwrap_or_default()
                    - book.raj_unavailable_soon.get(id).copied().unwrap_or_default()).max(0.);
                let signed = book.all.get(&key).copied().unwrap_or_default();
                let due = (signed - book.raj_outside.get(id).copied().unwrap_or_default()).max(0.);
                let target = oil.target(days, produced);
                let short = (oil.purchase(SPOT_DAYS) - shelf - near).min(target - shelf - due).max(0.);
                let long = (target - shelf - signed).max(0.);
                let bought = node.funded_household_orders(good)[0];
                eprintln!("B3 D{day} market={id} kerosene_close_t need_burn={:?} bought={bought} pantry={:?} public_output={produced} near={near} due={due} signed={signed} spot_gap={short} horizon_gap={long}",
                    oil.classes, oil.held);
            }
        }
        // Stock addresses name the contracted warehouses. A held or returning
        // load is not a delivery. Only arrived lots contribute net weight.
        let mut routes = BTreeMap::<_, (usize, f64, f64)>::new();
        for (s, arrived) in economy.shipment_rows().map(|s| (s, false))
            .chain(economy.last_arrivals().iter().map(|s| (s, true)))
            .filter(|(s, _)| s.commodity == good && s.destination == "cshapes_gw_750") {
            let Some(c) = &s.carriage else { continue };
            let source = c.stock_markets.as_ref().map(|m| m[0].clone())
                .or_else(|| c.centers.as_ref().map(|m| format!("market:center:{}", m[0])))
                .filter(|id| economy.local.get(id).is_some_and(|n| n.unit == s.origin))
                .unwrap_or_else(|| economy.markets()[&s.origin].id.clone());
            let target = economy.receiving_market(s);
            let status = if c.returning { "return" } else if c.held { "held" } else if arrived { "arrived" }
                else if self.transport.moving(c.reservation) { "moving" } else { "booked" };
            let scope = if s.origin == s.destination { "domestic" } else { "foreign" };
            let entry = routes.entry((scope, source, target, status)).or_default();
            entry.0 += 1;
            entry.1 += s.units;
            if arrived && !c.returning && !c.held { entry.2 += s.received_units(); }
        }
        eprintln!("B3 D{day} raj_kerosene_inbound_count_gross_t_received_t={routes:?}");
    }
}

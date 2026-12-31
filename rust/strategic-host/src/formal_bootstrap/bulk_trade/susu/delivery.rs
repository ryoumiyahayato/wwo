//! One Singapore shelf. A pipeline estimate never conveys title or a berth.
use super::*;
use crate::formal_macro::susu_inquiry::{BuyerRoom, DeliveryTerms};

#[derive(Clone, Copy)]
pub(super) struct Delivery {
    pub(super) day: i64,
    pub(super) ready: i64,
    due: i64,
    first_close: i64,
    recurring: f64,
    pending: f64,
    output: f64,
    shelf: f64,
    days: f64,
}

impl Delivery {
    // Arrivals post before checkout at the same boundary. Count only
    // checkouts strictly before arrival, including today's if still open.
    pub(super) fn need(self, arrival: i64, inbound: f64) -> f64 {
        let elapsed = arrival.saturating_sub(self.first_close).max(0);
        let closes = if elapsed == 0 { 0 } else { 1 + (elapsed - 1) / MINUTES_PER_DAY };
        let beyond = ((closes as f64).min(self.days) - SPOT_DAYS).max(0.);
        let target = self.recurring * SPOT_DAYS + self.pending
            + beyond * (self.recurring - self.output).max(0.);
        (target - self.shelf - inbound).max(0.)
    }

    pub(super) fn estimate(self, inbound: f64) -> f64 { self.need(self.due, inbound) }
}

impl InitialWorld {
    pub(super) fn susu_delivery(&self, route: &BulkRoute, pump: bool, boundary: Option<i64>) -> Delivery {
        // Before checkout transport has advanced but the world clock has not.
        let now = boundary.unwrap_or_else(|| self.clock.snapshot().total_minutes);
        let before_checkout = boundary.is_some();
        let next = now + MINUTES_PER_DAY;
        // An inquiry after clearing can first load tomorrow, unload one
        // day later. Only already unloaded tank stock can board today.
        let ready = if pump { next + if before_checkout { 0 } else { MINUTES_PER_DAY } } else { now };
        let latest = ready + MINUTES_PER_DAY - 1;
        let due = self.transport.quote_bulk(route, 1, ready, latest)
            .and_then(|plan| bunker_reserve::probe_sea(self, plan, latest))
            .map_or_else(|_| ready + route.route.travel_minutes as i64, |p| p.arrival_minute());
        let buyer = &self.macro_economy.local[SG_CENTER];
        let good = "kerosene";
        let pending = buyer.funded_household_orders(good)[1];
        Delivery {
            day: now / MINUTES_PER_DAY, ready, due, first_close: if before_checkout { now } else { next },
            recurring: (buyer.funded_daily_orders(good) - pending).max(0.), pending,
            output: buyer.public_flows(good).1, shelf: buyer.bulk_inventory(good),
            days: self.macro_economy.target_stock_days(good).unwrap_or(SPOT_DAYS),
        }
    }

    pub(super) fn susu_delivery_terms(&self, inbound: f64, pump: bool) -> Option<DeliveryTerms> {
        if !self.economic_opening.industry_susu_delivery() { return None; }
        let route = self.transport.susu_route(SHORE, SG, "kerosene")?;
        let tank = self.susu_delivery(&route, false, None);
        let probe = if pump { self.susu_delivery(&route, true, None) } else { tank };
        Some(DeliveryTerms {
            recurring_t: tank.recurring, pending_once_t: tank.pending, local_output_t: tank.output,
            route_minutes: route.route.travel_minutes, fare_floor_per_slot: route.route.cost_units,
            tonnes_per_slot: self.macro_economy.freight_terms("kerosene")?.0.units_fitting(1),
            probe_ready: probe.ready, probe_due: probe.due, probe_need_t: probe.estimate(inbound),
            tank_due: tank.due, tank_need_t: tank.estimate(inbound), ..Default::default()
        })
    }
}

impl Inquiry {
    // Separate the commercial ceiling on the parcel from cash and the
    // existing shared grant. Cargo value, duty and fare are not additive
    // sources of buyer credit.
    pub(super) fn buyer_room(&self, w: &InitialWorld, buyer: &DailyBuyer, need: f64, supply: f64)
        -> io::Result<BuyerRoom> {
        let o = &self.offer;
        let d = &o.destination.pool;
        let economy = &w.macro_economy;
        let market = &economy.markets()[&d.unit].id;
        let trade_cash = economy.trade_budget(&d.unit, &w.ledger);
        let (fees, goods_only) = buyer.limits(false, trade_cash,
            economy.staple_trade_budget(&d.unit, &o.good, &w.ledger),
            economy.reorder_cash(&d.stock), economy.discretionary_import_budget(&d.unit));
        let tonnes = (need.min(supply).min(o.route_units).max(0.) * 1000.).floor() / 1000.;
        let slots = if tonnes > 0. { o.mass.slots(tonnes)? } else { 0 };
        let goods = (tonnes * o.ask).ceil() as i64;
        let premium = crate::formal_macro::marine_premium(w.transport.marine_cover_bp(&self.route.route), goods);
        Ok(BuyerRoom {
            market_held: w.ledger.default_account(market)
                .filter(|a| a.account_id == Ledger::market_account_id(market)).map(|a| a.reserved),
            trade_cash, receiving_limit: buyer.receiving_cap(economy.local[&d.stock].producer_cash.floor()),
            voucher_fees_and_goods: fees, voucher_goods_only: goods_only,
            tonnes, slots, fare_floor: o.fare_floor.saturating_mul(u64::from(slots)),
            goods, duties_and_premium: o.duties(goods).saturating_add(premium),
            bid_ceiling: tonnes * o.bid,
        })
    }
}

//! Requote a failed machine-input lot at the same two stations. The buyer
//! still needs a single shipment, a single voucher and a real departure.
use super::*;
use crate::transport::TransportMode;

impl Candidate {
    pub(super) fn quote_rail(&mut self, world: &mut InitialWorld, offer: &mut Offer,
        paths: &mut Vec<DispatchPath>, limit: LotLimit, window: DeliveryWindow) -> io::Result<Option<Lot>> {
        if !world.economic_opening.industry_service() || self.spot
            || offer.fallback.is_none() || offer.aggregate
            || !matches!(offer.good.as_str(), "steel" | "natural_rubber") {
            return Ok(None);
        }
        let modes = offer.modes.intersection(ModeSet::only(TransportMode::Rail)
            .with(TransportMode::Road).with(TransportMode::Domestic));
        if !modes.contains(TransportMode::Rail) { return Ok(None); }
        let Some(primary) = paths[offer.pair].primary.as_ref() else { return Ok(None) };
        if primary.route.legs.iter().all(|leg| modes.contains(leg.mode)) {
            return Ok(None);
        }
        // Never change the all-mode pair's full flag. Other goods may still
        // have a valid departure on that itinerary.
        let Some(route) = world.transport.station_route(offer.origin.station,
            offer.destination.station, modes, 1) else { return Ok(None) };
        if !route.route.legs.iter().any(|leg| leg.mode == TransportMode::Rail)
            || route.route.legs.iter().any(|leg| !modes.contains(leg.mode)) {
            return Ok(None);
        }
        let mut full = false;
        let quote = offer.quote_path(world, &limit, &route, &mut full, window)?;
        #[cfg(test)]
        record(world, offer, limit, &route, true, full, quote.as_ref());
        if quote.is_some() {
            // Re-enter the ordinary auction on the priced route. Stock,
            // grants and occupied lines are checked again before dispatch.
            offer.modes = modes;
            offer.pair = paths.len();
            offer.fare_floor = route.route.cost_units;
            offer.minutes = route.route.travel_minutes;
            offer.route_units = offer.mass.units_fitting(route.ceiling);
            offer.margin = offer.bid - offer.ask - offer.mass.tonnes(1.) * offer.fare_floor as f64;
            self.net = offer.ask + offer.margin;
            paths.push(DispatchPath { primary: Some(route), ..Default::default() });
        }
        Ok(quote)
    }
}

// Current occupancy only. A free slot now is not a confirmed departure.
#[cfg(test)]
fn unoccupied(world: &InitialWorld, route: &BulkRoute) -> Option<u32> {
    let mut free = route.ceiling;
    for leg in &route.route.legs {
        let c = world.transport.service_capacity(&leg.segment_id, &leg.from)?;
        free = free.min(c.line_limit.saturating_sub(c.line_used))
            .min(c.service_limit.saturating_sub(c.service_used))
            .min(c.cargo_limit.saturating_sub(c.cargo_used));
    }
    Some(free)
}

#[cfg(test)]
pub(super) fn record(world: &mut InitialWorld, offer: &Offer, limit: LotLimit,
    route: &BulkRoute, rail: bool, full: bool, lot: Option<&Lot>) {
    if !world.economic_opening.industry_service() { return; }
    let free = unoccupied(world, route);
    if let Some(row) = world.macro_economy.input_inquiries.get_mut(&offer.destination.pool.stock)
        .and_then(|rows| rows.get_mut(offer.good.as_str())) {
        let priced = lot.map(|l| (l.units, l.landed, l.plan.fare_centimes(), l.plan.first_departure_minute()));
        row.restart_routes.push(format!(
            "from={} rail_retry={rail} available_t={} ask={} bid={} fare_floor={} free_now={free:?} full={full} quote_t_landed_fare_departure={priced:?}",
            offer.origin.pool.stock, limit.amount, offer.ask, offer.bid, route.route.cost_units));
    }
}

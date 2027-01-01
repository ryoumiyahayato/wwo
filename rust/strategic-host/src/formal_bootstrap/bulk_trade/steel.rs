//! Last domestic rail option after both stock and land-only retries failed.
use super::*;
use crate::transport::TransportMode;

#[derive(Default)]
pub(super) struct Detours(BTreeMap<usize, Option<Arc<BulkRoute>>>);

impl Candidate {
    pub(super) fn quote_steel_detour(&mut self, world: &mut InitialWorld, offer: &mut Offer,
        paths: &mut Vec<DispatchPath>, limit: LotLimit, window: DeliveryWindow,
        detours: &mut Detours) -> io::Result<Option<Lot>> {
        if self.spot || offer.fallback.is_none() || offer.aggregate || offer.good.as_str() != "steel"
            || offer.origin.pool.unit != offer.destination.pool.unit { return Ok(None); }
        let modes = offer.modes.intersection(ModeSet::only(TransportMode::Rail)
            .with(TransportMode::Road).with(TransportMode::Domestic));
        if !modes.contains(TransportMode::Rail) { return Ok(None); }
        let Some(primary) = paths[offer.pair].primary.as_ref() else { return Ok(None) };
        // One filtered search per station pair in this clearing. Different
        // price tiers still pay their own rounded invoice and actual slot.
        let route = detours.0.entry(offer.pair).or_insert_with(|| {
            let land = if primary.route.legs.iter().all(|leg| modes.contains(leg.mode)) {
                Arc::clone(primary)
            } else {
                world.transport.station_route(offer.origin.station, offer.destination.station, modes, 1)?
            };
            let now = world.clock.snapshot().total_minutes;
            let ready = now.checked_add(world.rail_interchange_wait(&land.route))?;
            world.transport.steel_detour(&land, modes, &offer.origin.pool.unit,
                ready, now.checked_add(MINUTES_PER_DAY - 1)?)
        });
        let Some(route) = route.as_ref() else { return Ok(None) };
        let mut full = false;
        let quote = offer.quote_path(world, &limit, route, &mut full, window)?;
        if quote.is_some() {
            offer.modes = modes;
            offer.pair = paths.len();
            offer.fare_floor = route.route.cost_units;
            offer.minutes = route.route.travel_minutes;
            offer.route_units = offer.mass.units_fitting(route.ceiling);
            offer.margin = offer.bid - offer.ask - offer.mass.tonnes(1.) * offer.fare_floor as f64;
            self.net = offer.ask + offer.margin;
            paths.push(DispatchPath { primary: Some(Arc::clone(route)), ..Default::default() });
        }
        Ok(quote)
    }
}

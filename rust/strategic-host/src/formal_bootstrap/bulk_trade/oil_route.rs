//! Domestic kerosene, Salin's missing input and Yuzovka's first iron charge.
//! A nominally wide route may have no one-slot departure.
//! Keep the retry on the same offer, with the same origin and buyer voucher.
use super::*;
use crate::transport::TransportMode;

// One search per affected pair per clearing. None means no usable land
// itinerary, or that even one slot on that itinerary has since filled.
#[derive(Default)]
pub(super) struct RailQuotes(BTreeMap<usize, Option<Arc<BulkRoute>>>);

impl RailQuotes {
    pub(super) fn available(&self, enabled: bool, offer: &Offer, path: &DispatchPath) -> bool {
        enabled && !offer.aggregate && offer.fallback.is_none()
            && (offer.good.as_str() == "kerosene" || offer.rail_gap.is_some())
            && offer.origin.pool.unit == offer.destination.pool.unit
            && path.primary.is_some() && !matches!(self.0.get(&offer.pair), Some(None))
    }

    pub(super) fn route(&self, offer: &Offer) -> Option<&Arc<BulkRoute>> {
        self.0.get(&offer.pair)?.as_ref()
    }

    pub(super) fn quote(&mut self, world: &mut InitialWorld, offer: &Offer, path: &DispatchPath,
        limit: LotLimit, window: DeliveryWindow) -> io::Result<Option<Lot>> {
        let entry = self.0.entry(offer.pair).or_insert_with(|| {
            let primary = path.primary.as_ref()?;
            let now = world.clock.snapshot().total_minutes;
            domestic_rail(world, offer, primary, now, false)
        });
        let Some(route) = entry.as_ref() else { return Ok(None) };
        let mut full = false;
        let lot = offer.quote_path(world, &limit, route, &mut full, window)?;
        if full { *entry = None; }
        Ok(lot)
    }
}

// A next-shift inquiry has no reservation. Never reuse today's stock
// route cache or carry this quotation into tomorrow's dispatch.
pub(super) fn refinery_rail(world: &mut InitialWorld, offer: &Offer, primary: &BulkRoute,
    next: i64) -> Option<Arc<BulkRoute>> {
    if !world.economic_opening.industry_oil_inquiry() || offer.good.as_str() != "kerosene"
        || offer.aggregate || offer.fallback.is_some() || offer.shift_supply.is_none()
        || offer.origin.pool.unit != offer.destination.pool.unit { return None; }
    domestic_rail(world, offer, primary, next, true)
}

fn domestic_rail(world: &mut InitialWorld, offer: &Offer, primary: &BulkRoute, now: i64,
    inquiry: bool) -> Option<Arc<BulkRoute>> {
    let unit = offer.origin.pool.unit.as_str();
    let modes = offer.modes.intersection(ModeSet::only(TransportMode::Rail)
        .with(TransportMode::Road).with(TransportMode::Domestic));
    if !modes.contains(TransportMode::Rail) { return None; }
    let rail = if primary.route.legs.iter().all(|leg| modes.contains(leg.mode)) {
        // steel_detour requires an actual blocked one-slot link.
        let ready = now.checked_add(world.rail_interchange_wait(&primary.route))?;
        world.transport.steel_detour(primary, modes, unit, ready,
            now.checked_add(MINUTES_PER_DAY - 1)?)?
    } else {
        if inquiry {
            // A failed bunker quotation alone is insufficient. Check the
            // unpriced calendar, including the direct Black Sea loading lead.
            let lead = i64::from(now % MINUTES_PER_DAY == 0
                && matches!(primary.route.legs.as_slice(), [leg] if leg.segment_id == crate::transport::BLACK_SEA
                    && leg.mode == TransportMode::Shipping));
            let start = now.checked_add(lead)?;
            let ready = start.checked_add(world.rail_interchange_wait(&primary.route))?;
            let latest = start.checked_add(MINUTES_PER_DAY - 1)?;
            if ready > latest || world.transport.quote_bulk(primary, 1, ready, latest).is_ok() {
                return None;
            }
            // Discard the later plan. Only the original window can be priced.
            world.transport.quote_bulk(primary, 1, ready, latest.checked_add(MINUTES_PER_DAY)?).ok()?;
        }
        world.transport.station_route(offer.origin.station, offer.destination.station, modes, 1)?
    };
    let net = world.transport.network();
    if !rail.route.legs.iter().any(|leg| leg.mode == TransportMode::Rail)
        || rail.route.legs.iter().any(|leg| !modes.contains(leg.mode)
            || net.unit_at(&leg.from) != Some(unit) || net.unit_at(&leg.to) != Some(unit))
    { return None; }
    Some(rail)
}

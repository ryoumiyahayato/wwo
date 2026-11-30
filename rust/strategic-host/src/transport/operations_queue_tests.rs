//! The booking horizon applies to new quotes, not to historical accepted contracts.
use super::*;
use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};

fn block_real_segment_until(ops: &mut Operations, leg: &RouteLeg, target: i64) -> (i64, Vec<u64>) {
    let route = ops.direct_route(&leg.segment_id, &leg.from, &leg.to).unwrap();
    let load = ops.route_load_limit(&route, Traffic::Trade);
    assert!(load > 0);
    let mut starts = 0;
    let mut ids = Vec::new();
    // Every blocking interval is an actual valid reservation at the published
    // capacity and duration. No calendar entries or segment profiles are edited.
    while starts < target {
        let plan = ops.schedule(route.clone(), load, starts, Traffic::Trade, starts, None).unwrap();
        assert_eq!(plan.first_departure_minute(), starts);
        starts = plan.arrival_minute();
        ids.push(ops.reserve_trade(plan).unwrap());
    }
    (starts, ids)
}

#[test]
fn new_bulk_quote_limits_cumulative_wait_at_later_connections_atomically() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
    let path = ops.bulk_route("place:le_havre", "place:london", ModeSet::ALL).unwrap();
    let free = ops.quote_bulk(&path, 1, 0, MINUTES_PER_DAY - 1).unwrap();
    let short: Vec<_> = free.route.legs.iter().enumerate()
        .filter(|(_, leg)| leg.profile.travel_minutes <= 6 * 60)
        .take(2).map(|(i, leg)| (i, leg.clone())).collect();
    assert_eq!(short.len(), 2, "the formal cross-Channel route has two short access/handling legs");
    assert_ne!(short[0].1.segment_id, short[1].1.segment_id);
    let first_ready = free.windows[short[0].0].starts;
    let (first_free, _) = block_real_segment_until(&mut ops, &short[0].1, first_ready + MINUTES_PER_DAY / 2);
    let first_wait = first_free - first_ready;
    assert!(first_wait > 0 && first_wait < MINUTES_PER_DAY);
    let second_ready = free.windows[short[1].0].starts + first_wait;
    let (second_free, blockers) = block_real_segment_until(&mut ops, &short[1].1,
        second_ready + MAX_TRADE_QUEUE_MINUTES - first_wait + 1);
    let second_wait = second_free - second_ready;
    assert!(second_wait > 0 && second_wait <= MAX_TRADE_QUEUE_MINUTES,
        "each connection individually fits the limit; their combined wait does not");
    assert!(first_wait + second_wait > MAX_TRADE_QUEUE_MINUTES);
    let committed = serde_json::to_value(ops.state()).unwrap();
    assert!(ops.quote_bulk(&path, 1, 0, MINUTES_PER_DAY - 1).is_err(),
        "an available first departure cannot justify an excessively delayed downstream connection");
    assert_eq!(serde_json::to_value(ops.state()).unwrap(), committed,
        "rejected quotes cannot reserve capacity or alter accepted bookings");

    // Removing only the downstream committed reservations makes the same physical route
    // bookable; a finite queue does not disable the route or manufacture capacity.
    for id in blockers { ops.finish(id); }
    let resumed = ops.quote_bulk(&path, 1, 0, MINUTES_PER_DAY - 1).unwrap();
    let natural: i64 = resumed.route.legs.iter().map(|leg| i64::from(leg.profile.travel_minutes)).sum();
    assert_eq!(resumed.arrival_minute() - resumed.departure_minute() - natural, first_wait);
    assert_eq!(resumed.route(), free.route());
}

#[test]
fn queue_budget_is_inclusive_and_does_not_change_non_trade_bookings() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
    let segment = ops.network.segments().find(|segment|
        segment.mode == TransportMode::PortTransfer && segment.profile.travel_minutes > 0
            && MAX_TRADE_QUEUE_MINUTES % i64::from(segment.profile.travel_minutes) == 0).unwrap().clone();
    let route = ops.direct_route(&segment.id, &segment.from, &segment.to).unwrap();
    let leg = route.legs[0].clone();
    let (at_limit, _) = block_real_segment_until(&mut ops, &leg, MAX_TRADE_QUEUE_MINUTES);
    assert_eq!(at_limit, MAX_TRADE_QUEUE_MINUTES);
    let at_boundary = ops.schedule(route.clone(), 1, 0, Traffic::Trade, i64::MAX, None).unwrap();
    assert_eq!(at_boundary.first_departure_minute(), MAX_TRADE_QUEUE_MINUTES);

    let load = ops.route_load_limit(&route, Traffic::Trade);
    let extra = ops.schedule(route.clone(), load, at_limit, Traffic::Trade, at_limit, None).unwrap();
    let after_limit = extra.arrival_minute();
    ops.reserve_trade(extra).unwrap();
    assert!(ops.schedule(route.clone(), 1, 0, Traffic::Trade, i64::MAX, None).is_err());
    let player = ops.schedule(route, 1, 0, Traffic::PlayerFreight, i64::MAX, None).unwrap();
    assert_eq!(player.first_departure_minute(), after_limit,
        "the new automatic-trade policy does not change player freight scheduling");
}

#[test]
fn a_long_published_sea_passage_is_not_counted_as_queueing() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
    let sea = ops.network.segments().filter(|segment| segment.mode == TransportMode::Shipping)
        .max_by_key(|segment| segment.profile.travel_minutes).unwrap();
    let natural = i64::from(sea.profile.travel_minutes);
    assert!(natural > MAX_TRADE_QUEUE_MINUTES, "use an actual long-distance published sailing");
    let route = ops.direct_route(&sea.id, &sea.from, &sea.to).unwrap();
    let plan = ops.schedule(route, 1, 0, Traffic::Trade, MINUTES_PER_DAY - 1, None).unwrap();
    assert_eq!(plan.first_departure_minute(), 0);
    assert_eq!(plan.arrival_minute(), natural);
    assert_eq!(plan.fare_centimes(), i64::from(FreightTerms::CURRENT.fare_per_load(sea.profile.cost_units)));
}

#[test]
fn old_long_wait_booking_restores_and_keeps_its_original_refundable_fare() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
    let mut plan = ops.quote_service("place:paris", "place:rouen",
        ModeSet::only(TransportMode::Rail), 1, 0, Traffic::Trade).unwrap();
    plan.freight_terms = FreightTerms::Legacy;
    // A persisted contract made under the old unrestricted waiting policy.
    // Keep every real segment profile and duration, changing only its dated slots.
    for window in &mut plan.windows {
        window.starts += MAX_TRADE_QUEUE_MINUTES + MINUTES_PER_DAY;
        window.ends += MAX_TRADE_QUEUE_MINUTES + MINUTES_PER_DAY;
    }
    let fare = plan.fare_centimes();
    let arrival = plan.arrival_minute();
    let id = ops.reserve_trade(plan).unwrap();
    let saved = serde_json::to_value(ops.state()).unwrap();
    let mut restored = Operations::restore(bootstrap.sources(), 0, serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(restored.state()).unwrap(), saved);
    assert_eq!(restored.plan(id).unwrap().arrival_minute(), arrival);
    assert_eq!(restored.plan(id).unwrap().fare_centimes(), fare);
    restored.stop(id).unwrap();
    assert!(restored.held(id).is_some());
    assert_eq!(restored.unused_fare(id), Some(fare));
    let held = serde_json::to_value(restored.state()).unwrap();
    let restored = Operations::restore(bootstrap.sources(), 0, serde_json::from_value(held).unwrap()).unwrap();
    assert_eq!(restored.unused_fare(id), Some(fare));
}

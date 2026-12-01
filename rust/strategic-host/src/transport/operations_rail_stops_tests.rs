//! Source-backed station access must not create another train/capacity pool.
use super::*;
use crate::formal_bootstrap::{WorldBootstrap, freight::FreightState};

const PARENT: &str = "rail_paris_lille";
const FIRST: &str = "rail_paris_lille:paris_saint_denis";
const SECOND: &str = "rail_paris_lille:saint_denis_lille";
const PARIS: &str = "place:paris";
const STOP: &str = "place:saint_denis";
const LILLE: &str = "place:lille";
const FRANCE: &str = "country_fra";

fn opened(bootstrap: &WorldBootstrap) -> Operations {
    Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap()
}

fn round_trip(bootstrap: &WorldBootstrap, ops: &Operations) -> Operations {
    let saved = serde_json::to_value(ops.state()).unwrap();
    let restored = Operations::restore(bootstrap.sources(), ops.now,
        serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(restored.state()).unwrap(), saved);
    restored
}

fn through_stop(ops: &Operations) -> Route {
    let mut route = ops.direct_route(FIRST, PARIS, STOP).unwrap();
    let rest = ops.direct_route(SECOND, STOP, LILLE).unwrap();
    route.to = rest.to;
    route.travel_minutes += rest.travel_minutes;
    route.cost_units += rest.cost_units;
    route.risk_points += rest.risk_points;
    route.capacity_units = route.capacity_units.zip(rest.capacity_units).map(|(a, b)| a.min(b));
    route.legs.extend(rest.legs);
    route
}

#[test]
fn documented_stop_preserves_released_corridor_and_has_no_aggregate_shortcut() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut ops = opened(&bootstrap);
    let parent = ops.network.segment(PARENT).unwrap();
    assert_eq!((parent.from.as_str(), parent.to.as_str(), parent.mode, parent.bidirectional),
        (PARIS, LILLE, TransportMode::Rail, true));
    assert_eq!((parent.profile.travel_minutes, parent.profile.cost_units,
        parent.profile.capacity_units, parent.profile.risk_points), (306, 84, 120, 2));
    let through = through_stop(&ops);
    assert_eq!((through.travel_minutes, through.cost_units, through.risk_points, through.capacity_units),
        (306, 84, 2, Some(120)));
    assert!(through.legs.iter().all(|leg|
        leg.profile.travel_minutes > 0 && leg.profile.cost_units > 0
            && ops.network.service_id(&leg.segment_id) == Some(PARENT)));
    assert_eq!(ops.network.unit_at(STOP), Some(FRANCE));
    assert_eq!(ops.network.node(STOP).unwrap().kind, super::super::NodeKind::City);
    assert!(!ops.network.segments().any(|segment| segment.mode == TransportMode::Domestic
        && (segment.from == STOP || segment.to == STOP)),
        "the documented stop joins the existing Paris component, never a new country-area shortcut");
    assert!(ops.network.evidence(FIRST).unwrap().source.contains("rfn_272000"));
    assert!(ops.network.evidence(SECOND).unwrap().source.contains("Baedeker"));
    let route = ops.bulk_route(PARIS, STOP, ModeSet::only(TransportMode::Rail)).unwrap();
    let plan = ops.quote_bulk(&route, 1, 0, 0).unwrap();
    assert_eq!(plan.route.legs.len(), 1);
    assert_eq!(plan.route.legs[0].segment_id, FIRST);
    assert_eq!(plan.arrival_minute(), 14);
    assert!(plan.fare_centimes() > 0);
    let direct = ops.schedule(ops.direct_route(PARENT, PARIS, LILLE).unwrap(),
        1, 0, Traffic::Trade, 0, None).unwrap();
    let split = ops.schedule(through, 1, 0, Traffic::Trade, 0, None).unwrap();
    assert!(split.fare_centimes() >= direct.fare_centimes(),
        "admitted stops cannot discount a whole through journey");
}

#[test]
fn existing_through_contracts_share_stop_capacity_in_both_directions_after_restore() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut ops = opened(&bootstrap);
    let mut old = ops.schedule(ops.direct_route(PARENT, PARIS, LILLE).unwrap(),
        80, 0, Traffic::Trade, 0, None).unwrap();
    // A valid pre-v1 freight contract: 80 old capacity points, original
    // 84-unit fare per load, exact released segment/profile and endpoints.
    old.freight_terms = FreightTerms::Legacy;
    let old_fare = old.fare_centimes();
    let old_id = ops.reserve_trade(old).unwrap();
    let saved_plan = serde_json::to_value(ops.plan(old_id).unwrap()).unwrap();
    assert!(saved_plan.get("freight_terms").is_none());
    let mut ops = round_trip(&bootstrap, &ops);
    assert_eq!(ops.plan(old_id).unwrap().fare_centimes(), old_fare);
    assert_eq!(serde_json::to_value(ops.plan(old_id).unwrap()).unwrap(), saved_plan);
    let queued = ops.quote_service(PARIS, STOP, ModeSet::only(TransportMode::Rail),
        1, 0, Traffic::Trade).unwrap();
    assert_eq!(queued.first_departure_minute(), 306,
        "a new partial booking cannot bypass the old forward cargo allowance");
    // The physical line is shared between directions, while each direction
    // keeps its existing service/cargo share: 80,000 + 40,000 fills 120,000.
    let reverse = ops.schedule(ops.direct_route(PARENT, LILLE, PARIS).unwrap(),
        40_000, 0, Traffic::Trade, 0, None).unwrap();
    ops.reserve_trade(reverse).unwrap();
    let reverse_stop = ops.quote_service(STOP, PARIS, ModeSet::only(TransportMode::Rail),
        1, 0, Traffic::Trade).unwrap();
    assert_eq!(reverse_stop.first_departure_minute(), 306);
    for (segment, from, cargo) in [(FIRST, PARIS, 80_000), (FIRST, STOP, 40_000),
        (SECOND, STOP, 80_000), (SECOND, LILLE, 40_000)] {
        let capacity = ops.service_capacity(segment, from).unwrap();
        assert_eq!(capacity.line_used, 120_000);
        assert_eq!(capacity.cargo_used, cargo);
    }
    let mut ops = round_trip(&bootstrap, &ops);
    assert_eq!(ops.calendars.len(), 1);
    assert!(ops.calendars.contains_key(PARENT));
    ops.advance(306);
    assert_eq!(ops.completed(old_id), Some(LILLE));
    assert!(ops.calendars.is_empty());
    assert_eq!(ops.service_capacity(FIRST, PARIS).unwrap().line_used, 0);
}

#[test]
fn adjacent_stop_windows_do_not_double_book_or_release_another_parent_reservation() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut ops = opened(&bootstrap);
    let plan = ops.schedule(through_stop(&ops), 80_000, 0, Traffic::Trade, 0, None).unwrap();
    assert_eq!((plan.windows[0].starts, plan.windows[0].ends,
        plan.windows[1].starts, plan.windows[1].ends), (0, 14, 14, 306));
    let split_id = ops.reserve_trade(plan).unwrap();
    let other = ops.schedule(ops.direct_route(PARENT, LILLE, PARIS).unwrap(),
        40_000, 0, Traffic::Trade, 0, None).unwrap();
    let other_id = ops.reserve_trade(other).unwrap();
    assert_eq!(ops.calendars.len(), 1);
    assert!(ops.occupied.contains_key(FIRST) && ops.occupied.contains_key(SECOND)
        && ops.occupied.contains_key(PARENT), "actual legs remain distinct for movement/custody");
    assert!(ops.calendars[PARENT].changes.iter().all(|(_, used)| used.iter().sum::<i64>() <= 120_000),
        "the two half-open child windows never overlap themselves");
    let mut ops = round_trip(&bootstrap, &ops);
    ops.advance(14);
    assert!(ops.moving(split_id));
    assert_eq!(ops.state.reservations[&split_id].leg, 1);
    assert!(!ops.occupied.contains_key(FIRST));
    assert_eq!(ops.service_capacity(SECOND, STOP).unwrap().line_used, 120_000);
    let mut ops = round_trip(&bootstrap, &ops);
    // Cancelling the remaining partial contract must keep the independently
    // booked through train and its future capacity intervals.
    ops.finish(split_id);
    assert!(ops.moving(other_id));
    assert_eq!(ops.service_capacity(PARENT, LILLE).unwrap().cargo_used, 40_000);
    assert!(ops.calendars.contains_key(PARENT));
    let new_reverse = ops.quote_service(STOP, PARIS, ModeSet::only(TransportMode::Rail),
        50_000, 14, Traffic::Trade).unwrap();
    assert_eq!(new_reverse.first_departure_minute(), 306,
        "removing a child cannot erase another reservation's parent cargo quota");
    ops.advance(306);
    assert_eq!(ops.completed(other_id), Some(PARIS));
    assert!(ops.calendars.is_empty());
}

#[test]
fn closures_and_capacity_cuts_cannot_be_bypassed_through_the_stop_or_native_restore() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut ops = opened(&bootstrap);
    let through = ops.schedule(ops.direct_route(PARENT, PARIS, LILLE).unwrap(),
        1, 10, Traffic::Trade, 10, None).unwrap();
    let partial = ops.schedule(ops.direct_route(FIRST, PARIS, STOP).unwrap(),
        1, 10, Traffic::Trade, 10, None).unwrap();
    let through_id = ops.reserve_trade(through).unwrap();
    let stop_id = ops.reserve_trade(partial).unwrap();
    assert!(ops.bulk_route(PARIS, STOP, ModeSet::ALL).is_some());
    ops.set_closed(PARENT, true).unwrap();
    for id in [PARENT, FIRST, SECOND] { assert!(!ops.network.availability(id).unwrap().open); }
    assert!(ops.bulk_route(PARIS, STOP, ModeSet::ALL).is_none());
    assert_eq!(ops.network.restrictions().map(|(id, _)| id).collect::<Vec<_>>(), vec![PARENT]);
    let mut ops = round_trip(&bootstrap, &ops);
    ops.advance(10);
    assert_eq!(ops.held(through_id), Some(PARIS));
    assert_eq!(ops.held(stop_id), Some(PARIS));
    assert!(ops.calendars.is_empty());
    ops.set_closed(SECOND, false).unwrap();
    assert!(ops.state.restrictions.is_empty());
    for id in [PARENT, FIRST, SECOND] { assert!(ops.network.availability(id).unwrap().open); }
    ops.set_access(FIRST, true, 1).unwrap();
    assert_eq!(ops.state.restrictions.keys().map(String::as_str).collect::<Vec<_>>(), vec![PARENT]);
    let mut ops = round_trip(&bootstrap, &ops);
    for id in [PARENT, FIRST, SECOND] { assert_eq!(ops.network.availability(id).unwrap().capacity_units, 1); }
    assert!(ops.quote_service(PARIS, STOP, ModeSet::only(TransportMode::Rail),
        1_001, 10, Traffic::Trade).is_err());
    assert!(ops.quote_service(STOP, PARIS, ModeSet::only(TransportMode::Rail),
        1, 10, Traffic::Trade).is_ok());
    ops.set_closed(FIRST, true).unwrap();
    assert!(!ops.network.availability(PARENT).unwrap().open);
    assert!(ops.bulk_route(STOP, PARIS, ModeSet::ALL).is_none());
    round_trip(&bootstrap, &ops);
}

#[test]
fn bought_goods_pay_real_fare_and_arrive_at_saint_denis_across_native_restore() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create(FRANCE).unwrap();
    let good = "potatoes";
    let stock_before = world.macro_economy().markets()[FRANCE].commodities[good].inventory;
    let cash_before = world.balance().unwrap().cash;
    let price = world.quote_stock(good, 1000).unwrap().unit_centimes;
    let lot_id = world.buy_freight(good, 1000, price).unwrap();
    let plan = world.quote_freight(lot_id, STOP, ModeSet::only(TransportMode::Rail)).unwrap();
    let fare = plan.fare_centimes();
    let arrival = plan.arrival_minute();
    assert_eq!(plan.route().legs[0].segment_id, FIRST);
    assert_eq!(arrival, 14);
    assert!(fare > 0 && price > 0);
    world.dispatch_quoted_freight(lot_id, plan).unwrap();
    assert_eq!(world.balance().unwrap().cash, cash_before - price - fare);
    assert_eq!(world.macro_economy().markets()[FRANCE].commodities[good].inventory, stock_before - 1.0);
    let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    world.advance_migrated_domains(arrival, &BTreeMap::new()).unwrap();
    let lot = world.freight_lots().find(|lot| lot.id == lot_id).unwrap();
    assert_eq!(lot.state, FreightState::Delivered { destination: STOP.into() });
    assert_eq!((lot.good.as_str(), lot.quantity_milli, lot.origin.as_str()), (good, 1000, PARIS));
    assert_eq!((lot.purchase_centimes, lot.freight_centimes), (price, fare));
    assert_eq!(world.player_current_place(), Some(PARIS), "the consignment moves; the owner does not teleport");
    assert_eq!(world.balance().unwrap().cash, cash_before - price - fare);
    assert_eq!(world.macro_economy().markets()[FRANCE].commodities[good].inventory, stock_before - 1.0);
    assert_eq!(world.ledger().default_account("service:formal_transport").unwrap().cash, fare);
    let (actual, expected) = world.ledger().cash_conservation();
    assert_eq!(actual, expected);
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.freight_lots().find(|lot| lot.id == lot_id).unwrap().state,
        FreightState::Delivered { destination: STOP.into() });
}

#[test]
fn native_rejects_child_access_keys_that_could_reopen_a_closed_parent_by_map_order() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut ops = opened(&bootstrap);
    ops.set_closed(PARENT, true).unwrap();
    let parent_saved = serde_json::to_value(ops.state()).unwrap();
    round_trip(&bootstrap, &ops); // Exact old parent-only state stays readable.
    let mut conflicting = parent_saved.clone();
    conflicting["restrictions"][FIRST] = serde_json::to_value(SegmentAvailability {
        open: true, capacity_units: 120, cause: None,
    }).unwrap();
    assert!(Operations::restore(bootstrap.sources(), 0,
        serde_json::from_value(conflicting).unwrap()).is_err(),
        "a lexically later open child cannot undo the closed parent");
    let mut child_closed = parent_saved;
    child_closed["closed"] = serde_json::json!([SECOND]);
    assert!(Operations::restore(bootstrap.sources(), 0,
        serde_json::from_value(child_closed).unwrap()).is_err(),
        "new native state cannot give the same physical service two saved keys");
}

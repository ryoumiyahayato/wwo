use super::*;
use crate::formal_bootstrap::WorldBootstrap;

#[test]
fn l0_seasons_water_routes_and_freight_follow_365_days() {
    let world = WorldBootstrap::load().unwrap();
    let mut ops = Operations::restore(world.sources(), 0, OperationsState::default()).unwrap();
    let edges =
        ["sea:061", "river:volga_caspian:0"].map(|id| ops.network.segment(id).unwrap().clone());
    let mut partial = [false; 2];
    let mut delivered = Vec::new();
    for day in 0..365 {
        let now = day * MINUTES_PER_DAY;
        ops.advance(now);
        for (i, edge) in edges.iter().enumerate() {
            let access = ops.network.availability(&edge.id).unwrap();
            let units = access.capacity_units;
            assert_eq!(access.open, units > 0);
            assert_eq!(
                ops.service_capacity(&edge.id, &edge.from)
                    .unwrap()
                    .line_limit,
                units
            );
            let modes = ModeSet::only(edge.mode);
            let from = ops.network.node_ids[&edge.from];
            let to = ops.network.node_ids[&edge.to];
            assert_eq!(
                ops.freight_rates(to, modes, false)[from].is_some(),
                access.open
            );
            let route = ops.station_route(from, to, modes, 1);
            assert_eq!(route.is_some(), access.open, "{} day {day}", edge.id);
            if !access.open {
                assert!(ops.quote_direct(&edge.id, &edge.from, &edge.to).is_err());
            } else {
                partial[i] |= units < edge.profile.capacity_units;
                let ceiling = ops
                    .service_capacity(&edge.id, &edge.from)
                    .unwrap()
                    .cargo_limit
                    .min(units);
                assert_eq!(route.as_ref().unwrap().ceiling, ceiling);
                assert_eq!(
                    ops.freight_rates(to, modes, false)[from].unwrap().slots,
                    ceiling
                );
                if day == 304 && i == 0 {
                    ops.quote_bulk(route.as_ref().unwrap(), ceiling, now, now)
                        .unwrap();
                }
            }
            if day == 0 || day == 364 {
                assert!(!access.open, "winter {}", edge.id);
            }
            if day == 182 {
                let plan = ops.quote_bulk(&route.unwrap(), 1, now, now).unwrap();
                let id = ops.reserve_trade(plan).unwrap();
                assert!(ops.moving(id));
                delivered.push((id, edge.to.clone()));
            }
        }
        for id in ["river:yangtze:1", "river:nile:0", "river:amazon:0"] {
            assert!(ops.network.availability(id).unwrap().open, "{id} day {day}");
        }
    }
    assert_eq!(partial, [true, true]);
    for (id, destination) in delivered {
        assert_eq!(ops.completed(id), Some(destination.as_str()));
    }
    assert!(ops.state.restrictions.is_empty());
}

#[test]
fn l0_seasons_waterway_restore_handles_freeze_and_explicit_cuts() {
    let world = WorldBootstrap::load().unwrap();
    let summer = 182 * MINUTES_PER_DAY;
    let mut ops = Operations::restore(world.sources(), summer, OperationsState::default()).unwrap();
    let edge = ops.network.segment("sea:061").unwrap().clone();
    let modes = ModeSet::only(edge.mode);
    let mut plan = ops
        .quote_service(&edge.from, &edge.to, modes, 1, summer, Traffic::Trade)
        .unwrap();
    // Two opposite loads fit in October but exceed November's shared limit.
    let october = 303 * MINUTES_PER_DAY;
    let shipment = ops
        .quote_service(&edge.from, &edge.to, modes, 8, october, Traffic::Trade)
        .unwrap();
    let reverse = ops
        .quote_service(&edge.to, &edge.from, modes, 8, october, Traffic::Trade)
        .unwrap();
    let booked = ops.reserve_trade(shipment).unwrap();
    assert!(ops
        .quote_service(&edge.to, &edge.from, modes, 8, october, Traffic::Trade)
        .is_err());
    // The old timetable allowed both. Recheck the common November limit
    // in boarding order without counting either booking against itself.
    let mut old = Operations::restore(
        world.sources(),
        summer,
        serde_json::from_value(serde_json::to_value(ops.state()).unwrap()).unwrap(),
    )
    .unwrap();
    let excess = old.insert(reverse, Traffic::Trade, Status::Scheduled);
    let mut old = Operations::restore(world.sources(), summer, old.state).unwrap();
    old.advance(october);
    assert!(old.moving(booked));
    assert_eq!(old.held(excess), Some(edge.to.as_str()));
    ops.finish(booked);
    let crossing = (182..365)
        .map(|day| day * MINUTES_PER_DAY)
        .find(|&at| ops.quote(&edge.from, &edge.to, modes, 1, at).is_err())
        .unwrap();
    // A pre-season save can have an unstarted voyage crossing the freeze date.
    let duration = plan.windows[0].ends - plan.windows[0].starts;
    plan.departure = crossing;
    plan.windows[0] = Window {
        starts: crossing,
        ends: crossing + duration,
    };
    let lot = ops.insert(plan, Traffic::Trade, Status::Scheduled);
    let saved = serde_json::to_value(ops.state()).unwrap();
    let mut ops = Operations::restore(
        world.sources(),
        summer,
        serde_json::from_value(saved).unwrap(),
    )
    .unwrap();
    ops.advance(crossing);
    assert!(ops.network.availability(&edge.id).unwrap().open);
    assert_eq!(ops.held(lot), Some(edge.from.as_str()));
    let winter = 365 * MINUTES_PER_DAY;
    ops.advance(winter);
    let river = "river:volga_caspian:0";
    ops.set_closed(river, true).unwrap();
    ops.set_access(&edge.id, true, 2).unwrap();
    assert!(!ops.network.availability(&edge.id).unwrap().open);
    let mut ops = Operations::restore(world.sources(), winter, ops.state).unwrap();
    assert!(!ops.network.availability(&edge.id).unwrap().open);
    ops.advance(winter + 31 * MINUTES_PER_DAY);
    assert!(!ops.network.availability(&edge.id).unwrap().open);
    ops.advance(winter + summer);
    assert!(!ops.network.availability(river).unwrap().open);
    ops.set_closed(river, false).unwrap();
    assert!(ops.network.availability(river).unwrap().open);
    assert_eq!(
        ops.network.availability(&edge.id).unwrap().capacity_units,
        2
    );
    let plan = ops
        .quote_held_trade(lot, &edge.from, &edge.to, modes, 1, winter + summer)
        .unwrap();
    let arrival = plan.arrival_minute();
    let resumed = ops.reserve_trade(plan).unwrap();
    ops.advance(arrival);
    assert_eq!(ops.completed(resumed), Some(edge.to.as_str()));
}

use super::*;
use crate::{
    formal_bootstrap::{bulk_trade::tests::three_continent_markets, WorldBootstrap},
    formal_macro::{Agreement, Cargo},
    transport::{operations::Traffic, ModeSet},
};

const MILESTONE: &str = "interregional_rail_network";

#[test]
fn tech_rail_paid_dispatch_day_close_and_restore() -> io::Result<()> {
    // Controlled orders on actual lines. The host advances and settles one day.
    const UNIT: &str = "british_isles_1900";
    const LONDON: &str = "place:london";
    const YORK: &str = "place:york";
    const BIRMINGHAM: &str = "place:birmingham";
    let mut bootstrap = three_continent_markets(&[
        (531, LONDON, "administrative_region:gb_historic_surrey", UNIT, 2),
        (534, BIRMINGHAM, "administrative_region:gb_historic_warwickshire", UNIT, 2),
        (540, YORK, "administrative_region:gb_historic_yorkshire", UNIT, 2),
    ]);
    // London is already an operating city. Resolve the other place aliases
    // through the same dated network as the timetable, without inventing hubs.
    if let Some(opening) = std::sync::Arc::get_mut(&mut bootstrap.administrative_opening) {
        let network = crate::transport::map_data::load_world_network(&bootstrap.world, 0)?;
        for place in [LONDON, BIRMINGHAM, YORK] {
            let station = network.routing_node(place).expect("registered railway terminal");
            if opening.station_district(&network, station).is_none() {
                let district = opening.places[place];
                opening.places.insert(station.to_owned(), district);
            }
        }
    }
    let mut world = bootstrap.create(UNIT)?;
    let seller = world.market_firm(&world.market_org_id("organization:opening_london_merchant")?)?;
    let buyer = world.market_firm(&world.market_org_id("organization:opening_berlin_merchant")?)?;
    world.ledger.issue_currency("test:rail-orders", &buyer.account, 100_000, 0)?;
    let agreement = SettlementMode::InternalReference(Box::new(Agreement { seller, buyer, unit_centimes: 101 }));
    let source = world.stock_center(UNIT, LONDON);
    let from = source.strip_prefix("market:center:").expect("London warehouse");
    world.macro_economy.set_test_local_inventory(&source, "sugar", 10.);
    let mut orders = BTreeMap::new();
    for place in [BIRMINGHAM, YORK, BIRMINGHAM, YORK, BIRMINGHAM] {
        let target = world.stock_center(UNIT, place);
        let to = target.strip_prefix("market:center:").expect("receiving warehouse");
        let load = world.macro_economy.freight_mass("sugar")?.slots(1.)?;
        let plan = world.transport.quote_service(from, to, ModeSet::only(TransportMode::Rail), load, 0, Traffic::Trade)?;
        assert_eq!(plan.route().legs.len(), 1);
        assert_eq!(world.transport.freight_terminal(LONDON), Some(plan.route().from.as_str()));
        assert_eq!(world.transport.freight_terminal(place), Some(plan.route().to.as_str()));
        assert!(plan.arrival_minute() <= MINUTES_PER_DAY);
        let cargo = Cargo {
            origin: UNIT, receiver: UNIT, commodity: "sugar", units: 1.,
            centers: Some([from.into(), to.into()]), stock_markets: Some([source.clone(), target]),
        };
        world.macro_economy.dispatch_cargo(cargo, plan, agreement.clone(), 101,
            &mut world.transport, &mut world.ledger, 0)?;
        orders.insert(world.macro_economy.last_rail_order().unwrap().id.clone(), place);
    }
    assert_eq!(orders.len(), 5);
    assert!(world.macro_economy.last_arrivals().is_empty());
    assert!(arrivals(&world, world.macro_economy.shipments(), MINUTES_PER_DAY).is_empty());
    assert!(world.technology_v2.rail_evidence.is_empty());
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(world.clock().snapshot().total_minutes, MINUTES_PER_DAY);
    assert_eq!(world.macro_economy.last_settlement_hour(), 24);
    let rows: Vec<_> = world.macro_economy.last_arrivals().iter()
        .filter(|row| orders.contains_key(&row.id)).cloned().collect();
    assert_eq!(rows.len(), 5, "expected {orders:?}, received {:?}, still in transit {:?}, archived {:?}",
        rows.iter().map(|r| &r.id).collect::<Vec<_>>(),
        world.macro_economy.shipment_rows().filter(|r| orders.contains_key(&r.id)).collect::<Vec<_>>(),
        world.macro_economy.settled_cargo().iter().filter(|r| orders.contains_key(&r.id)).collect::<Vec<_>>());
    let lookup: BTreeMap<_, _> = countries(&world.sources).map(|(i, id)| (id, i)).collect();
    for row in &rows {
        let [departure, arrival] = paid_service(&world, row, MINUTES_PER_DAY, &lookup)
            .unwrap_or_else(|reason| panic!("received but rejected: {reason}, {row:?}"));
        for (stop, place) in [(departure, LONDON), (arrival, orders[&row.id])] {
            assert_eq!(Some(stop.origin.site_id.as_str()), world.transport.freight_terminal(place), "{}", row.id);
            assert_eq!(stop.district, world.administrative_opening.places[place], "{}", row.id);
            assert_eq!(stop.site.country, lookup[UNIT], "{}", row.id);
        }
    }
    let calls = arrivals(&world, &rows, MINUTES_PER_DAY);
    assert_eq!(calls.len(), 5, "accepted receipts must have distinct shipment and ticket IDs");
    for (place, count) in [(BIRMINGHAM, 3), (YORK, 2)] {
        let station = world.transport.freight_terminal(place).unwrap();
        assert_eq!(calls.iter().filter(|[_, to]| to.origin.site_id == station).count(), count);
    }
    assert!(arrivals(&world, &rows, 2 * MINUTES_PER_DAY).is_empty());
    assert_eq!(arrivals(&world, &[rows[0].clone(), rows[0].clone()], MINUTES_PER_DAY).len(), 1);
    let mut wrong_goods = rows[0].clone();
    wrong_goods.value_centimes += 1;
    let mut wrong_ticket = rows[0].clone();
    wrong_ticket.carriage.as_mut().unwrap().reservation = rows[1].carriage.as_ref().unwrap().reservation;
    let mut missing_station = rows[0].clone();
    missing_station.carriage.as_mut().unwrap().centers = None;
    let mut through = rows[0].clone();
    through.route_id = rows.iter().find(|r| r.route_id != through.route_id).unwrap().route_id.clone();
    assert!(arrivals(&world, &[wrong_goods, wrong_ticket, missing_station, through], MINUTES_PER_DAY).is_empty());
    let rail = world.live_technology_v2().chronicle().entries().iter()
        .filter(|e| e.milestone_id == MILESTONE).collect::<Vec<_>>();
    assert_eq!(rail.len(), 1);
    assert_eq!(rail[0].day, 1);
    assert_eq!(rail[0].origin, calls[0][0].origin);
    assert_eq!(rail[0].evidence, ObservedFact::InterregionalRailNetwork {
        regions_on_connected_rail_network: 3, completed_scheduled_interregional_freights: 5,
    });
    assert!(world.technology_v2.rail_evidence.is_empty());
    for [a, b] in &calls {
        for stop in [a, b] {
            assert!(world.live_technology_v2().diffusion().eligible(stop.site, "steam_railway"));
        }
    }
    let mut restored = bootstrap.restore_native(serde_json::from_value(world.snapshot())?)?;
    let receipts: Vec<_> = restored.macro_economy.last_arrivals().iter()
        .filter(|row| orders.contains_key(&row.id)).cloned().collect();
    assert_eq!(receipts, rows);
    assert_eq!(arrivals(&restored, &receipts, MINUTES_PER_DAY).len(), 5);
    assert_eq!(restored.live_technology_v2().chronicle(), world.live_technology_v2().chronicle());
    assert_eq!(restored.live_technology_v2().diffusion(), world.live_technology_v2().diffusion());
    assert!(record(&mut restored.technology_v2, &calls).is_empty());
    assert!(restored.technology_v2.rail_evidence.is_empty());
    assert!(restored.settle_technology_v2_contacts(restored.clock()).is_err());
    Ok(())
}

#[test]
#[ignore = "V164 current game with WWO_DATA_DIR and QWG, two autonomous day closes"]
fn tech_rail_v164_two_natural_closes() -> io::Result<()> {
    use crate::tech_v2::diffusion::Path;

    let data = crate::formal_population::default_data_directory()?;
    let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    let mut world = WorldBootstrap::load_current_game(&data, &water)?.create("country_fra")?;
    assert!(world.economic_opening == crate::formal_bootstrap::EconomicOpening::JointIndustryRetailLamps1900V164);
    assert_eq!(world.clock().snapshot().total_minutes, 0);
    assert!(world.live_technology_v2().chronicle().entries().iter().all(|e| e.milestone_id != MILESTONE));
    assert!(world.live_technology_v2().pending_comets().iter().all(|e| e.milestone_id != MILESTONE));
    assert!(world.technology_v2.rail_evidence.is_empty());

    // Keep the original order references across both days. The host clears
    // its station counters as soon as the first network enters the chronicle.
    let mut hubs = BTreeMap::<Origin, (BTreeSet<AdminId>, Vec<String>)>::new();
    let mut orders = BTreeSet::new();
    let mut tickets = BTreeSet::new();
    let mut first = None;
    for day in 1..=2 {
        world.advance_migrated_domains(1440, &Default::default())?;
        let minute = world.clock().snapshot().total_minutes;
        assert_eq!(minute, day * MINUTES_PER_DAY);
        assert_eq!(world.technology_v2.last_closed_day, Some(day as u32));
        let rows = world.macro_economy.last_arrivals();
        let lookup = countries(&world.sources).map(|(i, id)| (id, i)).collect();
        let state = world.live_technology_v2();
        let mut direct = 0;
        for row in rows {
            let Ok([from, to]) = paid_service(&world, row, minute, &lookup) else { continue };
            let carriage = row.carriage.as_ref().expect("paid carriage");
            assert!(orders.insert(row.id.clone()) && tickets.insert(carriage.reservation), "repeat {}", row.id);
            direct += 1;
            assert!(state.diffusion().eligible(from.site, "steam_railway"), "{}", row.id);
            let received = state.diffusion().learning(to.site, "steam_railway").expect("rail contact");
            assert!(received.eligible() || received.earned_basis_units(Path::DirectContact) > 0, "{}", row.id);
            if first.is_some() || from.site.country != to.site.country { continue; }
            let markets = carriage.stock_markets.as_ref().expect("contracted markets");
            for (root, other) in [(&from, &to), (&to, &from)] {
                let (regions, receipts) = hubs.entry(root.origin.clone()).or_default();
                regions.insert(root.district);
                let receipt = format!("D{day} {} carriage:{} {} {} -> {}",
                    row.id, carriage.reservation, row.commodity, markets[0], markets[1]);
                // Include the link to the third district even if it came after five freights.
                if regions.insert(other.district) && regions.len() <= REGION_TARGET {
                    receipts.insert(0, receipt);
                } else {
                    receipts.push(receipt);
                }
            }
        }
        let mut active = 0;
        let mut machine_tools = 0;
        for project in world.technology.research.keys().filter_map(|owner| world.research_progress(owner)) {
            active += 1;
            if project.technology == "machine_tools" { machine_tools += 1; }
        }
        let date = world.clock().current_date();
        println!("V164 D{day} {:04}-{:02}-{:02} arrivals={} direct_rail={direct} active={active} machine_tools={machine_tools}",
            date.year, date.month, date.day, rows.len());
        // Simultaneous qualifying stations are ordered by stable site ID.
        if first.is_none() {
            first = hubs.iter().find(|(_, (regions, receipts))|
                regions.len() >= REGION_TARGET && receipts.len() >= RAIL_RECEIPT_TARGET as usize)
                .map(|(origin, _)| (day as i32, origin.clone()));
        }
        let entries: Vec<_> = state.chronicle().entries().iter().filter(|e| e.milestone_id == MILESTONE).collect();
        let notices: Vec<_> = state.pending_comets().iter().filter(|e| e.milestone_id == MILESTONE).collect();
        assert_eq!(entries.len(), usize::from(first.is_some()));
        assert_eq!(notices.len(), entries.len());
        if let Some((when, origin)) = &first {
            let entry = entries[0];
            let notice = notices[0];
            assert_eq!((entry.day, &entry.origin, &entry.subject_id), (*when, origin, &origin.site_id));
            assert_eq!(entry.evidence, ObservedFact::InterregionalRailNetwork {
                regions_on_connected_rail_network: REGION_TARGET as u32,
                completed_scheduled_interregional_freights: RAIL_RECEIPT_TARGET,
            });
            assert_eq!((notice.day, &notice.origin, &notice.title, &notice.chronicle_summary, notice.color),
                (entry.day, &entry.origin, &entry.title, &entry.summary, entry.color));
            if i64::from(entry.day) == day {
                let (regions, receipts) = &hubs[origin];
                println!("V164 first_rail=D{} {:04}-{:02}-{:02} station={} regions={regions:?} receipts={}",
                    entry.day, date.year, date.month, date.day, entry.origin.site_id, receipts.len());
                for receipt in receipts.iter().take(RAIL_RECEIPT_TARGET as usize) { println!("{receipt}"); }
            }
        }
    }
    assert!(first.is_some(), "no natural interregional railway milestone by D2");
    let taken = world.technology_v2.state.take_comets();
    assert_eq!(taken.iter().filter(|e| e.milestone_id == MILESTONE).count(), 1);
    // The paid dispatch test covers full world restore. Round-trip the same
    // native technology component here without constructing another world.
    let mut restored: HostTechnology = serde_json::from_slice(&serde_json::to_vec(&world.technology_v2)?)?;
    restored.validate_clock(world.clock(), &world.sources)?;
    assert_eq!(restored.state.chronicle(), world.live_technology_v2().chronicle());
    assert_eq!(restored.state.diffusion(), world.live_technology_v2().diffusion());
    assert!(restored.state.take_comets().is_empty());
    Ok(())
}

#[test]
#[ignore = "read-only V164 native slot at a day boundary, WWO_DATA_DIR and WWO_TECH_RAIL_SLOT"]
fn tech_rail_v164_arrival_observation_from_slot() -> io::Result<()> {
    let slot = std::env::var_os("WWO_TECH_RAIL_SLOT").ok_or_else(|| invalid("missing WWO_TECH_RAIL_SLOT"))?;
    let data = crate::formal_population::default_data_directory()?;
    let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    let bootstrap = WorldBootstrap::load_joint_industry_v164_candidate(&data, &water)?;
    let world = crate::formal_save::read_native_slot(std::path::Path::new(&slot), &bootstrap)?;
    assert!(world.economic_opening == crate::formal_bootstrap::EconomicOpening::JointIndustryRetailLamps1900V164);
    let minute = world.clock().snapshot().total_minutes;
    assert_eq!(minute % MINUTES_PER_DAY, 0);
    let calls = arrivals(&world, world.macro_economy.last_arrivals(), minute);
    // Re-observe the archived arrivals in isolation. Never change or advance the loaded world.
    let mut sample = HostTechnology::opening(&world.sources)?;
    let origins = record(&mut sample, &calls);
    let facts = origins.into_iter().map(|(id, origin)| rail_observation(origin, &id, &sample.rail_evidence[&id]))
        .collect::<Vec<_>>();
    sample.state.close_milestone_day(world.clock().current_day() as i32, &facts, &catalogs()?.milestones)
        .map_err(core_error)?;
    let winner = sample.state.chronicle().entries().iter().find(|e| e.milestone_id == MILESTONE);
    let best = sample.rail_evidence.iter().max_by_key(|(_, r)| (r.regions.len(), r.accepted))
        .map(|(station, r)| (station, &r.regions, r.accepted));
    eprintln!("V164 observed day={} arrivals={} direct_rail={} stations={} best={best:?} observed_first={winner:?}",
        world.clock().current_day(), world.macro_economy.last_arrivals().len(), calls.len(), facts.len());
    assert!(!calls.is_empty(), "no accepted service; first operating rail receipt and rejection: {:?}", {
        let lookup = countries(&world.sources).map(|(i, id)| (id, i)).collect();
        world.macro_economy.last_arrivals().iter().find_map(|row| {
            let edge = world.transport.network().segment(&row.route_id)?;
            if edge.mode != TransportMode::Rail || edge.prototype_only { return None; }
            Some((row, paid_service(&world, row, minute, &lookup).err()?))
        })
    });
    assert_eq!(winner.is_some(), sample.rail_evidence.values()
        .any(|r| r.regions.len() == REGION_TARGET && r.accepted == RAIL_RECEIPT_TARGET));
    Ok(())
}

#[test]
fn tech_rail_chronicle_restore_across_days_and_invalid_archives() -> io::Result<()> {
    use serde_json::{json, Value};

    // Supply terminal observations directly. The dispatch test covers their invoices.
    fn close(world: &mut InitialWorld, destinations: &[u16]) -> io::Result<()> {
        world.clock.advance_minutes(MINUTES_PER_DAY)?;
        let day = world.clock.current_day() as u32;
        let stop = |id: u16| Stop {
            origin: Origin {
                site_id: format!("station:{id}"), longitude_e6: 0, latitude_e6: 0,
            },
            district: AdminId::from_pixel(id).unwrap(),
            site: Site { country: 1, locality: u32::from(id) },
        };
        let calls: Vec<_> = destinations.iter().map(|&id| [stop(531), stop(id)]).collect();
        let book = &mut world.technology_v2;
        book.state.advance_diffusion(day, &BTreeMap::new(), &DaySnapshot::default(), &[])
            .map_err(core_error)?;
        let facts = record(book, &calls).into_iter().map(|(id, origin)|
            rail_observation(origin, &id, &book.rail_evidence[&id])).collect();
        world.close_technology_v2_milestones(world.clock, facts)
    }

    fn restore(world: &InitialWorld, saved: Value) -> io::Result<HostTechnology> {
        let book: HostTechnology = serde_json::from_value(saved)?;
        book.validate_clock(world.clock, &world.sources)?;
        Ok(book)
    }

    let mut world = WorldBootstrap::load()?.create("british_isles_1900")?;
    world.clock.advance_minutes(35 * MINUTES_PER_DAY)?;
    // A migrated world may have no technology clock until its first live close.
    let mut opening = serde_json::to_value(&world.technology_v2)?;
    world.technology_v2 = restore(&world, opening.clone())?;
    close(&mut world, &[534; 5])?;
    let partial = serde_json::to_value(&world.technology_v2)?;
    assert_eq!(partial["rail_evidence"]["station:531"]["accepted"], 5);
    world.technology_v2 = restore(&world, partial.clone())?;
    assert!(world.live_technology_v2().chronicle().entries().is_empty());

    opening["rail_evidence"] = partial["rail_evidence"].clone();
    assert!(restore(&world, opening).is_err());
    let mut unsealed = partial.clone();
    unsealed["rail_evidence"]["station:531"]["regions"] = json!([531, 534, 540]);
    assert!(restore(&world, unsealed).is_err());
    for (field, value) in [("last_closed_day", json!(35)), ("live_started", json!(false))] {
        let mut bad = partial.clone();
        bad["state"]["milestones"][field] = value;
        assert!(restore(&world, bad).is_err());
    }

    close(&mut world, &[540])?;
    assert!(world.technology_v2.rail_evidence.is_empty());
    let history = world.live_technology_v2().chronicle().clone();
    assert_eq!(history.entries().len(), 1);
    assert_eq!(history.entries()[0].milestone_id, MILESTONE);
    assert_eq!(history.entries()[0].day, 37);
    // Consume the notice so metadata validation cannot rely on a pending comet.
    assert_eq!(world.technology_v2.state.take_comets().len(), 1);
    let saved = serde_json::to_value(&world.technology_v2)?;
    let mut stale = saved.clone();
    stale["rail_evidence"] = partial["rail_evidence"].clone();
    assert!(restore(&world, stale).is_err());
    for field in ["title", "summary", "regions_on_connected_rail_network",
        "completed_scheduled_interregional_freights"] {
        let mut bad = saved.clone();
        let entry = &mut bad["state"]["milestones"]["chronicle"]["entries"][0];
        match field {
            "title" | "summary" => entry[field] = json!("changed"),
            _ => entry["evidence"][field] = json!(1),
        }
        // The generic observer has no scenario catalog. The formal host does.
        let book: HostTechnology = serde_json::from_value(bad)?;
        assert!(book.validate_clock(world.clock, &world.sources).is_err());
    }
    world.technology_v2 = restore(&world, saved)?;
    close(&mut world, &[534, 540])?;
    let later = restore(&world, serde_json::to_value(&world.technology_v2)?)?;
    assert_eq!(later.state.chronicle(), &history);
    assert!(later.state.pending_comets().is_empty());
    assert!(later.rail_evidence.is_empty());
    Ok(())
}

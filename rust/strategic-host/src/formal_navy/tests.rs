use super::*;
use crate::{
    formal_bootstrap::{
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder},
        WorldBootstrap,
    },
    transport::operations::Traffic,
};
use serde_json::json;
const UK: &str = "organization:gov_british_isles_1900";
const FR: &str = "organization:gov_country_fra";
const JP: &str = "organization:gov_empire_of_japan";
const US: &str = "organization:gov_united_states_1900";
fn war(w: &mut InitialWorld, a: &str, b: &str) {
    w.apply_diplomatic_order(DiplomaticOrder {
        id: format!("naval_war_{}", w.diplomatic_events().len()),
        issuer: a.into(),
        counterparty: b.into(),
        decision: DiplomaticAction::DeclareWar,
    })
    .unwrap();
}
fn tick(w: &mut InitialWorld, days: i64) {
    for _ in 0..days {
        w.advance_migrated_domains(1440, &BTreeMap::new()).unwrap();
    }
}
pub(in crate::formal_bootstrap) fn fund(w: &mut InitialWorld, owner: &str, cash: i64) {
    let id = format!("navy_fixture_{}", owner.replace(':', "_"));
    let account = format!("account:{id}");
    w.ledger
        .open_firm(&format!("firm:{id}"), &account, cash)
        .unwrap();
    let treasury = w.ledger.treasury_account(owner).unwrap();
    w.ledger
        .transfer(&id, &account, &treasury, cash, 0, "opening_cash", owner)
        .unwrap();
}
pub(in crate::formal_bootstrap) fn stock(w: &mut InitialWorld, port: &str, units: f64) {
    let p = &catalogue().unwrap().ports[port];
    let u = w
        .market_unit_at(&p.transport_node_id)
        .unwrap_or(&p.market_unit)
        .to_owned();
    let center = w.stock_center(&u, &p.transport_node_id);
    for g in ["coal", "steel", "machinery", "wheat"] {
        w.macro_economy.set_test_local_inventory(&center, g, units);
    }
}
#[test]
fn opening_fleets_and_all_chokepoints_resolve_to_registered_transport() {
    let b = WorldBootstrap::load().unwrap();
    let w = b.create("empire_of_japan").unwrap();
    let c = catalogue().unwrap();
    let mut power = BTreeMap::<String, u64>::new();
    for f in w.naval_fleets().values() {
        assert!(w.political_organization(&f.government).is_some());
        let port = &c.ports[&f.home_port_id];
        assert!(
            w.transport
                .network()
                .node(&port.transport_node_id)
                .is_some(),
            "{} {}",
            f.id,
            port.transport_node_id
        );
        *power.entry(f.government.clone()).or_default() += f.ships.combat_power();
    }
    assert_eq!(power.len(), 10);
    assert_eq!(
        w.naval_fleets()
            .values()
            .filter(|f| f.government == UK)
            .count(),
        5
    );
    assert!(power[UK] > power[FR] * 2);
    for r in c.routes.values() {
        let edge = w.transport.network().segment(&r.id).unwrap();
        assert_eq!(edge.from, c.ports[&r.from_port_id].transport_node_id);
        assert_eq!(edge.to, c.ports[&r.to_port_id].transport_node_id);
    }
    assert!(!c
        .routes
        .values()
        .any(|r| r.sea_zones.contains(&"panama".into())));
    w.validate_navy().unwrap();
    let mut old = w.snapshot();
    old.as_object_mut().unwrap().remove("navy");
    let restored = b
        .restore_native(serde_json::from_value(old).unwrap())
        .unwrap();
    assert_eq!(restored.naval_fleets().len(), 18);
}
#[test]
fn declared_war_blockades_are_selective_and_cape_diversion_is_real() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("empire_of_japan").unwrap();
    let fleet = "fleet:french_mediterranean";
    assert!(w.set_naval_blockade(FR, fleet, Some(UK)).is_err());
    war(&mut w, FR, UK);
    w.deploy_naval_fleet(FR, fleet, "sea:018", "suez").unwrap();
    let arrival = w.navy.fleets[fleet].voyage.as_ref().unwrap().arrival_day;
    w.set_naval_blockade(FR, fleet, Some(UK)).unwrap();
    assert!(!w.transport.network().has_sea_blockade(UK));
    tick(&mut w, arrival);
    assert_eq!(w.sea_control(UK, "suez"), SeaControl::EnemyControl);
    let from = "place:port_london";
    let to = "water:cshapes_gw_750:bombay";
    let plan = w
        .transport
        .quote_service(
            from,
            to,
            ModeSet::only(TransportMode::Shipping),
            1,
            w.clock.snapshot().total_minutes,
            Traffic::Trade,
        )
        .unwrap();
    assert!(plan
        .route()
        .legs
        .iter()
        .any(|l| l.segment_id == "shipping_cape_bombay"));
    assert!(!w.naval_segment_open(UK, "sea:018"));
    assert!(w.naval_segment_open(JP, "sea:018"));
    let neutral = w
        .transport
        .quote_service(
            "water:empire_of_japan:kobe",
            "water:istanbul",
            ModeSet::only(TransportMode::Shipping),
            1,
            w.clock.snapshot().total_minutes,
            Traffic::Trade,
        )
        .unwrap();
    assert!(neutral
        .route()
        .legs
        .iter()
        .any(|l| l.segment_id == "sea:018" || l.segment_id == "sea:041"));
    w.apply_diplomatic_order(DiplomaticOrder {
        id: "naval_armistice".into(),
        issuer: FR.into(),
        counterparty: UK.into(),
        decision: DiplomaticAction::Armistice { until_day: None },
    })
    .unwrap();
    assert!(w.naval_segment_open(UK, "sea:018"));
    let resumed = b
        .restore_native(serde_json::from_value(w.snapshot()).unwrap())
        .unwrap();
    assert!(!resumed.transport.network().has_sea_blockade(UK));
}
#[test]
fn shipyards_and_repairs_spend_existing_cash_coal_and_steel() {
    let b = WorldBootstrap::load().unwrap();
    for (owner, id, port) in [
        (UK, "fleet:royal_home", "port_london"),
        (JP, "fleet:japanese_combined", "port_yokohama"),
        (US, "fleet:american_atlantic", "port_new_york"),
    ] {
        let mut w = b.create("empire_of_japan").unwrap();
        let ships = ShipComposition {
            escorts: 1,
            ..Default::default()
        };
        stock(&mut w, port, 0.);
        assert!(w
            .build_naval_ships(owner, "build", id, ships.clone())
            .is_err());
        fund(&mut w, owner, 10_000_000_000);
        stock(&mut w, port, 1_000_000.);
        let before = w.ledger.default_account(owner).unwrap().available;
        w.build_naval_ships(owner, "build", id, ships.clone())
            .unwrap();
        assert!(w.ledger.default_account(owner).unwrap().available < before);
        let paid = w.ledger.default_account(owner).unwrap().available;
        assert!(w.build_naval_ships(owner, "build", id, ships).is_err());
        assert_eq!(paid, w.ledger.default_account(owner).unwrap().available);
        w.navy.fleets.get_mut(id).unwrap().integrity_bp = 3000;
        w.repair_naval_fleet(owner, id).unwrap();
        let hull = w.navy.fleets[id].integrity_bp;
        tick(&mut w, 1);
        assert!(w.navy.fleets[id].integrity_bp > hull);
        let after = w.snapshot();
        w.advance_navy_day().unwrap();
        assert!(after == w.snapshot());
        b.restore_native(serde_json::from_value(after).unwrap())
            .unwrap();
    }
}

pub(in crate::formal_bootstrap) fn campaign_opening() -> WorldBootstrap {
    use crate::administrative::AdministrativeOpening;
    let mut b = WorldBootstrap::load().unwrap();
    // Real source-register IDs and real port/handling-station bindings, also in
    // source-only CI checkouts where the released political raster is absent.
    let rows = [
        (
            503,
            "administrative_region:gb_historic_middlesex",
            "british_isles_1900",
            "place:london",
            "port_london",
        ),
        (
            439,
            "administrative_region:france_seine_inferieure",
            "country_fra",
            "place:le_havre",
            "port_le_havre",
        ),
        (
            375,
            "administrative_region:france_bouches_du_rhone",
            "country_fra",
            "place:marseille",
            "port_marseille",
        ),
        (
            9671,
            "administrative_region:newberry_us_ny_state",
            "united_states_1900",
            "place:new_york",
            "port_new_york",
        ),
    ];
    let reference = b.create("british_isles_1900").unwrap();
    let net = reference.transport.network();
    let mut places = BTreeMap::new();
    for (id, _, _, place, port) in rows {
        places.insert(place.to_owned(), id);
        let node = &catalogue().unwrap().ports[port].transport_node_id;
        places.insert(node.clone(), id);
        for e in net
            .segments()
            .filter(|e| e.mode == TransportMode::PortTransfer && &e.to == node)
        {
            places.insert(e.from.clone(), id);
        }
    }
    b.administrative_opening=AdministrativeOpening::decode(&serde_json::to_vec(&json!({
        "admin":rows.map(|(id,key,polity,_,_)|json!({"id":key,"admin_id":id,"level":2,"registration":{"polity_id":format!("state:{polity}")}})),
        "admin_state":rows.map(|(id,key,polity,_,_)|json!({"region_id":key,"admin_id":id,"state":{"legal_polity_id":format!("state:{polity}"),"controlling_government_org_id":format!("organization:gov_{polity}"),"occupation":"unoccupied"}})),
        "administrative_places":places,
    })).unwrap()).unwrap().into();
    b
}
pub(in crate::formal_bootstrap) fn expedition(w: &mut InitialWorld, id: &str, members: u64) {
    w.recruit_army(id, UK, "place:london", members, 50).unwrap();
    let destination = crate::military_grid::MilitaryCell::at(
        catalogue().unwrap().ports["port_london"].lon_lat.unwrap(),
        50,
    )
    .unwrap();
    if w.armies()[id].cell != destination {
        w.order_army_march(UK, id, destination).unwrap();
        for _ in 0..8 {
            if w.armies()[id].cell == destination {
                break;
            }
            tick(w, 1);
        }
        assert_eq!(
            w.armies()[id].cell,
            destination,
            "embarkation march did not arrive"
        );
    }
}
fn conclude_landing(w: &mut InitialWorld, id: &str) {
    assert_eq!(w.amphibious_landings()[id].status, LandingStatus::Assault);
    w.advance_active_land_battle(6000, None, Default::default())
        .unwrap();
    assert_eq!(
        w.land_battle_record().unwrap().battle.outcome,
        Some(crate::land_battle::LandBattleOutcome::FriendlyVictory)
    );
    assert!(w.land_battle_record().unwrap().control_change().is_some());
    assert_eq!(w.amphibious_landings()[id].status, LandingStatus::Landed);
    w.finish_land_battle();
}

#[test]
fn forced_landing_loses_transports_and_survivors_must_return_by_sea() {
    let b = campaign_opening();
    let mut w = b.create("british_isles_1900").unwrap();
    fund(&mut w, UK, 10_000_000_000);
    stock(&mut w, "port_london", 1_000_000.);
    war(&mut w, UK, FR);
    expedition(&mut w, "army:forced", 1000);
    w.deploy_naval_fleet(FR, "fleet:french_atlantic", "shipping_channel", "channel")
        .unwrap();
    tick(&mut w, 1);
    let target = LandingTarget::Port("port_le_havre".into());
    assert!(w
        .order_amphibious_landing(
            UK,
            "forced",
            "army:forced",
            "fleet:royal_home",
            "port_london",
            target.clone(),
            false
        )
        .is_err());
    w.order_amphibious_landing(
        UK,
        "forced",
        "army:forced",
        "fleet:royal_home",
        "port_london",
        target,
        true,
    )
    .unwrap();
    let start = w.armies()["army:forced"].strength;
    tick(&mut w, 1);
    assert_eq!(
        w.amphibious_landings()["forced"].status,
        LandingStatus::Intercepted
    );
    assert!(w.army_embarked("army:forced"));
    assert!(w.armies()["army:forced"].strength < start / 2);
    assert!(w.demobilize_army(UK, "army:forced", 10_000).is_err());
    assert!(w.navy.fleets["fleet:royal_home"].voyage.is_some());
    let saved = w.snapshot();
    let mut w = b
        .restore_native(serde_json::from_value(saved.clone()).unwrap())
        .unwrap();
    assert!(saved == w.snapshot());
    tick(&mut w, 3);
    assert!(!w.army_embarked("army:forced"));
    assert_eq!(w.port_owner("port_le_havre").as_deref(), Some(FR));
}

#[test]
fn wave5_b_120_day_blockade_and_amphibious_campaign() {
    let b = campaign_opening();
    let mut w = b.create("british_isles_1900").unwrap();
    fund(&mut w, UK, 10_000_000_000);
    fund(&mut w, FR, 10_000_000_000);
    stock(&mut w, "port_london", 1_000_000.);
    stock(&mut w, "port_marseille", 1_000_000.);
    stock(&mut w, "port_liverpool", 1_000_000.);
    stock(&mut w, "port_alexandria", 1_000_000.);
    w.build_naval_ships(
        UK,
        "campaign_escort",
        "fleet:royal_home",
        ShipComposition {
            escorts: 1,
            ..Default::default()
        },
    )
    .unwrap();
    // Import-dependence fixture: New York holds opening wholesale raw cotton.
    // This is a registered global_bulk input. Britain's latitude prevents
    // growing it; its textile recipes must procure actual imported material.
    let us_unit = w.market_unit_at("place:new_york").unwrap().to_owned();
    let us_center = w.stock_center(&us_unit, "place:new_york");
    let centers: Vec<_> = w.macro_economy.local.keys().cloned().collect();
    for center in centers {
        w.macro_economy.set_test_local_inventory(
            &center,
            "raw_cotton",
            if center == us_center {
                100_000_000.
            } else {
                0.
            },
        );
    }
    let uk_unit = w.market_unit_at("place:london").unwrap().to_owned();
    let uk_center = w.stock_center(&uk_unit, "place:london");
    // Solvent civilian demand and real inventories; no forced prices or losses.
    for good in [
        "salt",
        "bread",
        "flour",
        "rice",
        "rye",
        "maize",
        "potatoes",
        "pulses",
        "vegetable_oil",
        "timber",
    ] {
        w.macro_economy
            .set_test_local_inventory(&uk_center, good, 1_000_000.);
    }
    expedition(&mut w, "army:overseas", 1000);
    expedition(&mut w, "army:second_wave", 1000);
    // Use the commodity catalogue's normal factory buffer at opening.
    // There are no inventory injections during the 120-day campaign.
    let input = w
        .local_market_quote(&uk_unit, &uk_center, "raw_cotton")
        .unwrap();
    assert!(
        input.demand_units_per_day > 0.,
        "textile factories must order cotton"
    );
    assert_eq!(
        input.production_units_per_day, 0.,
        "Britain must rely on cotton imports"
    );
    w.macro_economy.set_test_local_inventory(
        &uk_center,
        "raw_cotton",
        input.demand_units_per_day * w.macro_economy.bulk_terms("raw_cotton").unwrap().1,
    );
    eprintln!(
        "opening cotton demand {}, catalogue reserve {}",
        input.demand_units_per_day,
        input.demand_units_per_day * w.macro_economy.bulk_terms("raw_cotton").unwrap().1
    );
    war(&mut w, UK, FR);
    w.order_amphibious_landing(
        UK,
        "first_beachhead",
        "army:overseas",
        "fleet:royal_home",
        "port_london",
        LandingTarget::Port("port_le_havre".into()),
        false,
    )
    .unwrap();
    // Divide the existing Atlantic fleet between the Atlantic and North Sea.
    // This redistributes hulls and coal; it adds no combat stock to France.
    let mut atlantic = w.navy.fleets["fleet:french_atlantic"].clone();
    let before = atlantic.clone();
    let mut detachment = atlantic.clone();
    detachment.id = "fleet:french_north_sea".into();
    for (parent, child) in [
        (
            &mut atlantic.ships.battleships,
            &mut detachment.ships.battleships,
        ),
        (&mut atlantic.ships.cruisers, &mut detachment.ships.cruisers),
        (&mut atlantic.ships.escorts, &mut detachment.ships.escorts),
        (
            &mut atlantic.ships.transports,
            &mut detachment.ships.transports,
        ),
    ] {
        *child = *parent / 2;
        *parent -= *child;
    }
    detachment.fuel_milli = atlantic.fuel_milli / 2;
    atlantic.fuel_milli -= detachment.fuel_milli;
    let mut combined = atlantic.ships.clone();
    combined.add(&detachment.ships);
    assert_eq!(combined, before.ships);
    assert_eq!(
        atlantic.fuel_milli + detachment.fuel_milli,
        before.fuel_milli
    );
    w.navy.fleets.insert(atlantic.id.clone(), atlantic);
    w.navy.fleets.insert(detachment.id.clone(), detachment);
    let mut rows = Vec::new();
    let mut events = Vec::new();
    let mut rescued = false;
    let mut second_ordered = false;
    let start_day = w.clock.current_day();
    let mut sea_lots = BTreeSet::new();
    let mut observed_routes = BTreeMap::<String, serde_json::Value>::new();
    for day in 1..=120 {
        // Completed reservations leave the transport book. Remember their actual
        // sea legs before settlement; do not count domestic rail lots as ships.
        for lot in w.macro_economy.shipments() {
            if lot.destination == uk_unit {
                if let Some((carriage, plan)) = lot.carriage.as_ref()
                    .and_then(|c| w.transport.plan(c.reservation).map(|p| (c, p))) {
                    let legs: Vec<_> = plan.route().legs.iter().map(|leg| json!({
                        "segment":leg.segment_id, "from":leg.from, "to":leg.to,
                        "mode":format!("{:?}",leg.mode),
                        "naval_blocked":w.transport.naval_route_blocked(carriage.reservation,&leg.segment_id)
                    })).collect();
                    observed_routes.insert(lot.id.clone(), json!({
                        "before_day":day, "reservation":carriage.reservation, "legs":legs
                    }));
                }
            }
            if lot
                .carriage
                .as_ref()
                .and_then(|c| w.transport.plan(c.reservation))
                .is_some_and(|p| {
                    p.route()
                        .legs
                        .iter()
                        .any(|l| l.mode == TransportMode::Shipping)
                })
            {
                sea_lots.insert(lot.id.clone());
            }
        }
        let target = (start_day + day) * 1440;
        w.advance_migrated_domains(target - w.clock.snapshot().total_minutes, &BTreeMap::new())
            .unwrap();
        assert_eq!(w.clock.current_day(), start_day + day);
        if w.amphibious_landings()["first_beachhead"].status == LandingStatus::Assault {
            conclude_landing(&mut w, "first_beachhead");
            w.return_naval_fleet(UK, "fleet:royal_home").unwrap();
            events.push(json!({"day":day,"event":"First overseas beachhead captured"}));
        }
        if day == 20 {
            w.deploy_naval_fleet(
                FR,
                "fleet:french_mediterranean",
                "shipping_london_marseille",
                "channel",
            )
            .unwrap();
            w.set_naval_blockade(FR, "fleet:french_mediterranean", Some(UK))
                .unwrap();
            // The Channel alone permits a Liverpool diversion. A second
            // fleet closes the transatlantic approaches of British ports.
            w.deploy_naval_fleet(FR, "fleet:french_atlantic", "sea:001", "north_atlantic")
                .unwrap();
            w.set_naval_blockade(FR, "fleet:french_atlantic", Some(UK))
                .unwrap();
            w.deploy_naval_fleet(FR, "fleet:french_north_sea", "sea:004", "north_sea")
                .unwrap();
            w.set_naval_blockade(FR, "fleet:french_north_sea", Some(UK))
                .unwrap();
            events.push(
                json!({"day":day,"event":"Channel, Atlantic and North Sea blockade ordered"}),
            );
        }
        if day == 65 {
            w.deploy_naval_fleet(UK, "fleet:royal_home", "shipping_channel", "channel")
                .unwrap();
            w.deploy_naval_fleet(UK, "fleet:royal_atlantic", "sea:001", "north_atlantic")
                .unwrap();
            w.deploy_naval_fleet(UK, "fleet:royal_mediterranean", "sea:004", "north_sea")
                .unwrap();
            events.push(json!({"day":day,"event":"Royal Navy relief sorties"}));
        }
        if day > 65
            && !rescued
            && !w.naval_encounters().is_empty()
            && w.navy.fleets["fleet:french_mediterranean"].voyage.is_some()
        {
            rescued = true;
            w.return_naval_fleet(UK, "fleet:royal_home").unwrap();
            events
                .push(json!({"day":day,"event":"Channel fleet retreats"}));
        }
        if rescued && !second_ordered && w.navy.fleets["fleet:royal_home"].voyage.is_none() {
            w.order_amphibious_landing(
                UK,
                "second_beachhead",
                "army:second_wave",
                "fleet:royal_home",
                "port_london",
                LandingTarget::Port("port_marseille".into()),
                false,
            )
            .unwrap();
            second_ordered = true;
            events.push(json!({"day":day,"event":"Second amphibious convoy sails"}));
        }
        if w.amphibious_landings()
            .get("second_beachhead")
            .is_some_and(|l| l.status == LandingStatus::Assault)
        {
            conclude_landing(&mut w, "second_beachhead");
            events.push(json!({"day":day,"event":"Marseille beachhead captured"}));
        }
        let arrivals: Vec<_> = w
            .macro_economy
            .last_arrivals()
            .iter()
            .filter(|s| {
                s.destination == uk_unit
                    && (sea_lots.contains(&s.id)
                        || catalogue().unwrap().routes.contains_key(&s.route_id))
                    && s.carriage.as_ref().is_some_and(|c| {
                        c.centers
                            .as_ref()
                            .is_some_and(|[_, to]| to == "place:london")
                    })
            })
            .collect();
        // The old campaign counter names a contracting city. Record the actual
        // receiving stock as well: domestic relays and aggregate/port endpoints
        // need not have centers[1] == "place:london". Never infer created cotton
        // from that counter alone or add unlike commodity units as physical mass.
        let receiving_sea_lots = w.macro_economy.last_arrivals().iter().filter(|s|
            s.destination == uk_unit && w.macro_economy.receiving_market(s) == uk_center
                && (sea_lots.contains(&s.id) || catalogue().unwrap().routes.contains_key(&s.route_id)))
            .count();
        // Compare physical cargo delivered to the quoted receiving stock. A
        // paid overseas lot can be split or relayed after entering Britain;
        // neither more lots nor a domestic relay is more overseas cargo.
        let overseas_sea_arrivals: Vec<_> = w.macro_economy.last_arrivals().iter()
            .filter(|s| s.destination == uk_unit && s.origin != uk_unit
                && w.macro_economy.receiving_market(s) == uk_center
                && (sea_lots.contains(&s.id)
                    || catalogue().unwrap().routes.contains_key(&s.route_id)))
            .collect();
        let receiving_overseas_sea_tonnes: f64 = overseas_sea_arrivals.iter()
            .map(|s| w.macro_economy.freight_tonnes(&s.commodity, s.units)
                .expect("a shipped catalogue commodity must have a finite registered mass"))
            .sum();
        assert!(receiving_overseas_sea_tonnes.is_finite()
            && receiving_overseas_sea_tonnes >= 0.);
        let arrival_evidence: Vec<_> = w.macro_economy.last_arrivals().iter()
            .filter(|s| s.destination == uk_unit).map(|shipment| {
                let buyer = format!("account:market_receipts:{}", w.macro_economy.markets()[&shipment.destination].id);
                let seller = format!("account:market_receipts:{}", w.macro_economy.markets()[&shipment.origin].id);
                let goods_paid = (shipment.origin != shipment.destination).then(|| w.ledger.has_payment(
                    &format!("goods:{}",shipment.id), &buyer, &seller, shipment.value_centimes, "goods", &shipment.id));
                json!({"id":shipment.id,"origin":shipment.origin,"commodity":shipment.commodity,
                    "units":shipment.units,"tonnes":w.macro_economy.freight_tonnes(&shipment.commodity,shipment.units),
                    "receiving_stock":w.macro_economy.receiving_market(shipment),
                    "goods_value":shipment.value_centimes,"goods_receipt_verified":goods_paid,
                    "dispatch_hour":shipment.dispatch_hour,"arrival_hour":shipment.arrival_hour,
                    "route_id":shipment.route_id,"carriage":shipment.carriage,
                    "observed_route":observed_routes.get(&shipment.id),
                    "observed_shipping_plan":sea_lots.contains(&shipment.id),
                    "freight_receipt_verified":shipment.carriage.as_ref()
                        .map(|c| w.ledger.paid_trade_fare(c.reservation,c.fare_centimes))})
            }).collect();
        let cotton = &w.macro_economy.local[&uk_center].goods["raw_cotton"];
        let cotton_flow = json!({"stock_center":uk_center,
            "spot_price":cotton.price_centimes,"produced":cotton.produced,
            "consumed_by_households":cotton.consumed,"imports":cotton.imports,"exports":cotton.exports,
            "target_days":w.macro_economy.bulk_terms("raw_cotton").unwrap().1});
        let a = &w.armies()["army:overseas"];
        rows.push(json!({"day":day,"arriving_cargo_lots":arrivals.len(),"arriving_units":arrivals.iter().map(|s|s.units).sum::<f64>(),
            "receiving_stock_sea_lots":receiving_sea_lots,
            "receiving_stock_overseas_sea_lots":overseas_sea_arrivals.len(),
            "receiving_stock_overseas_sea_tonnes":receiving_overseas_sea_tonnes,
            "cotton_flow":cotton_flow,"uk_arrival_evidence":arrival_evidence,
            "raw_cotton_price":w.local_market_quote(&uk_unit,&uk_center,"raw_cotton").unwrap().unit_centimes,
            "raw_cotton_stock":w.local_market_quote(&uk_unit,&uk_center,"raw_cotton").unwrap().allocated_stock_units,
            "raw_cotton_demand":w.local_market_quote(&uk_unit,&uk_center,"raw_cotton").unwrap().demand_units_per_day,
            "morale":a.morale,"strength":a.strength,"supply":a.supply,"shortage_days":a.condition.shortage_days,
            "war_exhaustion":w.war_exhaustion(UK).map_or(0,|x|x.war_exhaustion),"blockade":w.transport.network().has_sea_blockade(UK),
            "sea_control":w.sea_control(UK,"channel"),"british_hull":w.navy.fleets["fleet:royal_home"].integrity_bp,
            "french_hull":w.navy.fleets["fleet:french_mediterranean"].integrity_bp,
            "landing":w.amphibious_landings().get("second_beachhead").map(|l|l.status)}));
        if [1, 40, 80].contains(&day) {
            let saved = w.snapshot();
            let restored = b
                .restore_native(serde_json::from_value(saved.clone()).unwrap())
                .unwrap();
            let actual = restored.snapshot();
            if saved != actual {
                fn differences(
                    path: &str,
                    a: &serde_json::Value,
                    b: &serde_json::Value,
                    n: &mut usize,
                ) {
                    if a == b || *n >= 20 {
                        return;
                    }
                    if let (Some(a), Some(b)) = (a.as_object(), b.as_object()) {
                        for key in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
                            differences(
                                &format!("{path}.{key}"),
                                &a.get(key).unwrap_or(&serde_json::Value::Null),
                                &b.get(key).unwrap_or(&serde_json::Value::Null),
                                n,
                            );
                        }
                    } else if let (Some(a), Some(b)) = (a.as_array(), b.as_array()) {
                        if a.len() == b.len() {
                            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                                differences(&format!("{path}[{i}]"), x, y, n);
                            }
                        } else {
                            eprintln!("{path}: lengths {} != {}", a.len(), b.len());
                            *n += 1;
                        }
                    } else {
                        eprintln!("{path}: {a} != {b}");
                        *n += 1;
                    }
                }
                differences("save", &saved, &actual, &mut 0);
                panic!("naval campaign save diverged on day {day}");
            }
            w = restored;
        }
        if day % 20 == 0 {
            let mut display = rows.last().unwrap().clone();
            display.as_object_mut().unwrap().remove("uk_arrival_evidence");
            eprintln!("naval day {day}: {display}");
        }
    }
    // Keep the original pre-order day-20 price baseline and the 10% threshold.
    // Fleet travel makes the active blockade begin later; measure its complete
    // first active interval, including the initial scarcity peak. This remains
    // a single-world before/after measurement, not an isolated causal estimate.
    let blockade_begin = rows.iter().position(|r| r["blockade"] == true)
        .expect("the ordered blockade must become active");
    let blockade_end = rows.iter().enumerate().skip(blockade_begin + 1)
        .find(|(_, r)| r["blockade"] == false).map_or(rows.len(), |(i, _)| i);
    let peak_row = rows[blockade_begin..blockade_end].iter()
        .max_by_key(|r| r["raw_cotton_price"].as_u64().unwrap()).unwrap();
    let peak = peak_row["raw_cotton_price"].as_u64().unwrap();
    let baseline = rows[19]["raw_cotton_price"].as_u64().unwrap();
    let last_inactive_price = blockade_begin.checked_sub(1)
        .map(|i| rows[i]["raw_cotton_price"].as_u64().unwrap());
    let before: f64 = rows[10..20].iter()
        .map(|r| r["receiving_stock_overseas_sea_tonnes"].as_f64().unwrap()).sum();
    let during: f64 = rows[30..60].iter()
        .map(|r| r["receiving_stock_overseas_sea_tonnes"].as_f64().unwrap()).sum();
    let before_lots: u64 = rows[10..20].iter()
        .map(|r| r["receiving_stock_overseas_sea_lots"].as_u64().unwrap()).sum();
    let during_lots: u64 = rows[30..60].iter()
        .map(|r| r["receiving_stock_overseas_sea_lots"].as_u64().unwrap()).sum();
    let blockade_effect = json!({
        "receiving_stock":uk_center,"warm_days":[11,20],"blockade_flow_days":[31,60],
        "warm_overseas_sea_tonnes":before,"warm_overseas_sea_lots":before_lots,
        "blockade_overseas_sea_tonnes":during,"blockade_overseas_sea_lots":during_lots,
        "warm_tonnes_per_day":before/10.,"blockade_tonnes_per_day":during/30.,
        "price_baseline_day":20,"price_baseline":baseline,
        "active_start_day":rows[blockade_begin]["day"],
        "active_end_day":rows[blockade_end-1]["day"],
        "first_clear_day":rows.get(blockade_end).map(|r| r["day"].clone()),
        "last_inactive_price":last_inactive_price,
        "active_peak_day":peak_row["day"],"active_peak_price":peak
    });
    // Preserve the actual daily evidence even when a later campaign assertion fails.
    let summary = json!({"schema":"wwo-wave5-b-native-120-days-v1","rows":rows,"events":events,
        "blockade_effect":blockade_effect,
        "naval_encounters":w.naval_encounters(),"landings":w.amphibious_landings(),
        "opening_fleets":catalogue().unwrap().fleets,
        "flow_notes":"The 50% arrival reduction measures registered physical tonnes per day for overseas sea cargo delivered to the quoted stock center; contracting-city and stock-center lot counts remain diagnostics. Domestic relays are excluded from overseas tonnage. The original day-20 price baseline and 10% threshold are unchanged; the peak uses the complete first actual blockade interval, and the last inactive price is reported separately. This single-world before/after comparison does not isolate every other market change. uk_arrival_evidence includes every real UK arrival; null goods receipt means an internal producer transfer. observed_route is the last active plan seen before a daily advance, not proof of its future completion; its reservation ID exposes rebooking. Tonnes use each commodity's registered mass."});
    if let Some(dir) = std::env::var_os("WWO_NAVY_AUDIT_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("wave5_b_naval_campaign.json"),
            serde_json::to_vec_pretty(&summary).unwrap(),
        )
        .unwrap();
    }
    assert!(rescued && second_ordered);
    assert!(w.naval_shipyard_orders()["campaign_escort"].completed);
    assert_eq!(w.naval_fleets()["fleet:royal_home"].ships.escorts, 36);
    assert!(!w.naval_encounters().is_empty());
    assert_eq!(
        w.amphibious_landings()["second_beachhead"].status,
        LandingStatus::Landed
    );
    assert_eq!(w.port_owner("port_marseille").as_deref(), Some(UK));
    assert_eq!(
        rows[19]["supply"], "Connected",
        "overseas supply must work before blockade"
    );
    assert!(rows[25..60]
        .iter()
        .any(|r| r["supply"] == "CutOff" || r["supply"] == "cut_off"));
    assert!(rows[55]["morale"].as_u64() < rows[15]["morale"].as_u64());
    assert!(
        before > 0. && during / 30. < before / 10. * 0.5,
        "blockade must halve daily overseas sea tonnage to {uk_center}: days 11-20 = {before} tonnes ({before_lots} lots) / 10 days; days 31-60 = {during} tonnes ({during_lots} lots) / 30 days"
    );
    assert!(
        peak > baseline * 11 / 10,
        "scarcity quote must rise after blockade: actual active peak {peak} vs original day-20 baseline {baseline}; last inactive quote {last_inactive_price:?}; {blockade_effect}"
    );
    assert_eq!(
        rows[110]["supply"], "Connected",
        "sea relief must restore army supply"
    );
}

#[test]
fn peace_aborts_a_convoy_without_teleporting_survivors_or_capturing_the_coast() {
    let b = campaign_opening();
    let mut w = b.create("british_isles_1900").unwrap();
    fund(&mut w, UK, 10_000_000_000);
    stock(&mut w, "port_london", 1_000_000.);
    expedition(&mut w, "army:peace_convoy", 600);
    war(&mut w, UK, FR);
    w.order_amphibious_landing(
        UK,
        "peace_convoy",
        "army:peace_convoy",
        "fleet:royal_home",
        "port_london",
        LandingTarget::Port("port_marseille".into()),
        false,
    )
    .unwrap();
    tick(&mut w, 2);
    w.apply_diplomatic_order(DiplomaticOrder {
        id: "peace_at_sea".into(),
        issuer: UK.into(),
        counterparty: FR.into(),
        decision: DiplomaticAction::MakePeace {
            cede: BTreeSet::new(),
        },
    })
    .unwrap();
    tick(&mut w, 1);
    assert!(w.army_embarked("army:peace_convoy"));
    assert_eq!(
        w.amphibious_landings()["peace_convoy"].status,
        LandingStatus::Repelled
    );
    let saved = w.snapshot();
    let mut w = b
        .restore_native(serde_json::from_value(saved).unwrap())
        .unwrap();
    tick(&mut w, 15);
    assert!(!w.army_embarked("army:peace_convoy"));
    assert_eq!(w.port_owner("port_marseille").as_deref(), Some(FR));
    assert!(!w.transport.network().has_sea_blockade(FR));
}
#[test]
fn corrupt_naval_references_and_overcapacity_landings_are_rejected() {
    let b = campaign_opening();
    let mut w = b.create("british_isles_1900").unwrap();
    for (field, value) in [
        ("home_port_id", json!("invented_port")),
        (
            "station",
            json!({"sea":{"route_id":"invented_route","zone":"channel"}}),
        ),
        ("integrity_bp", json!(10001)),
    ] {
        let mut bad = w.snapshot();
        bad["navy"]["fleets"]["fleet:royal_home"][field] = value;
        assert!(b
            .restore_native(serde_json::from_value(bad).unwrap())
            .is_err());
    }
    expedition(&mut w, "army:overcapacity", 25_000);
    war(&mut w, UK, FR);
    let before = w.snapshot();
    assert!(w
        .order_amphibious_landing(
            UK,
            "overload",
            "army:overcapacity",
            "fleet:royal_home",
            "port_london",
            LandingTarget::Port("port_le_havre".into()),
            false
        )
        .is_err());
    assert!(before == w.snapshot());
}
fn guarded_landing_at_marseille() -> (WorldBootstrap, InitialWorld) {
    let mut b = campaign_opening();
    let point = catalogue().unwrap().ports["port_marseille"].lon_lat.unwrap();
    // Locate the real beachhead in its registered district, including after a
    // change of controller; the recruiting district remains London.
    std::sync::Arc::get_mut(&mut b.administrative_opening).unwrap()
        .set_district_sample([point[0] - 0.25, point[1] - 0.25, point[0] + 0.25, point[1] + 0.25], 1, &[375]);
    let mut w = b.create("british_isles_1900").unwrap();
    fund(&mut w, UK, 10_000_000_000);
    stock(&mut w, "port_london", 1_000_000.);
    expedition(&mut w, "army:guarded_landing", 1000);
    w.recruit_army("army:coast_guard", FR, "place:marseille", 300, 50)
        .unwrap();
    let coast = crate::military_grid::MilitaryCell::at(
        catalogue().unwrap().ports["port_marseille"]
            .lon_lat
            .unwrap(),
        50,
    )
    .unwrap();
    w.order_army_march(FR, "army:coast_guard", coast).unwrap();
    tick(&mut w, 1);
    war(&mut w, UK, FR);
    w.order_amphibious_landing(
        UK,
        "guarded_landing",
        "army:guarded_landing",
        "fleet:royal_home",
        "port_london",
        LandingTarget::CoastalCell {
            port_id: "port_marseille".into(),
            cell: coast,
        },
        false,
    )
    .unwrap();
    for _ in 0..15 {
        if w.land_battle_in_progress() {
            break;
        }
        tick(&mut w, 1);
    }
    assert!(w.land_battle_in_progress());
    (b, w)
}

fn assert_failed_landing_cannot_garrison_retaken_coast(b: &WorldBootstrap, world: &InitialWorld, army: &str) {
    use crate::formal_bootstrap::organization_registration::{TerritorialChange, TerritorialOrder};
    let mut w = b.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    let district = w.administrative_opening.places["place:marseille"];
    w.apply_territorial_order(TerritorialOrder {
        id: "retake_failed_beachhead".into(),
        change: TerritorialChange::Transfer { regions: [district].into(), from: FR.into(), to: UK.into() },
        occupation: crate::administrative::Occupation::Occupied,
    }).unwrap();
    assert_eq!(w.port_owner("port_marseille").as_deref(), Some(UK));
    let a = &w.armies()[army];
    assert_eq!(a.organization, UK);
    assert!(a.strength >= 50);
    assert_eq!(a.supply, crate::formal_bootstrap::army::ArmySupply::Connected);
    assert_eq!(w.deployed_district(a), Some(district));
    assert!(a.destination.is_none());
    assert!(w.political_successor(UK).is_none());
    assert!(!w.armies.engaged(army));
    assert!(!w.armies.pending.iter().any(|id| id == army));
    assert!(!w.army_embarked(army), "withdrawal and detention are not sea passage");
    assert!(!w.can_garrison(UK, district, army), "control and supply do not release a withdrawing or detained formation");
}

#[test]
fn coastal_garrison_enters_formal_battle_before_any_occupation_change() {
    let (b, w) = guarded_landing_at_marseille();
    assert!(w
        .battle_army(crate::land_battle::LandTeam::Opposing)
        .is_some());
    assert_eq!(
        w.amphibious_landings()["guarded_landing"].status,
        LandingStatus::Assault
    );
    assert_eq!(w.port_owner("port_marseille").as_deref(), Some(FR));
    assert!(w.navy_army_supplied("army:guarded_landing"));
    b.restore_native(serde_json::from_value(w.snapshot()).unwrap())
        .unwrap();
}

#[test]
fn repelled_assault_reserves_its_escort_and_returns_survivors_to_the_actual_origin() {
    let (b, mut w) = guarded_landing_at_marseille();
    let army = "army:guarded_landing";
    let fleet = "fleet:royal_home";
    let landing = "guarded_landing";
    assert_eq!(w.naval_fleets()[fleet].embarked_army.as_deref(), Some(army));
    assert!(!w.army_embarked(army), "the assaulting soldiers are ashore");
    assert!(!w.can_order_army_march(UK, army), "active combat also excludes AI march selection");
    let assault = w.snapshot();
    assert!(w.return_naval_fleet(UK, fleet).is_err());
    assert_eq!(assault, w.snapshot());
    // An old save may lack only the escort reservation. It must still name the
    // exact offshore fleet; restoration must never recall one from another port.
    let mut legacy = assault.clone();
    legacy["navy"]["fleets"][fleet]["embarked_army"] = json!(null);
    let restored = b.restore_native(serde_json::from_value(legacy.clone()).unwrap()).unwrap();
    assert_eq!(assault, restored.snapshot());
    legacy["navy"]["fleets"][fleet]["station"] = json!({"port":"port_london"});
    assert!(b.restore_native(serde_json::from_value(legacy).unwrap()).is_err());

    let beach = w.armies()[army].cell;
    let battle_id = w.land_battle_record().unwrap().id;
    w.finish_land_battle();
    assert_eq!(w.amphibious_landings()[landing].status, LandingStatus::Withdrawing);
    assert!(w.army_unavailable_for_land(army));
    assert!(!w.can_order_army_march(UK, army), "AI and orders share the withdrawal restriction");
    assert_failed_landing_cannot_garrison_retaken_coast(&b, &w, army);
    assert!(w.order_army_march(UK, army, beach).is_err());
    assert!(w.demobilize_army(UK, army, 10_000).is_err());
    let withdrawal = w.snapshot();
    let mut w = b.restore_native(serde_json::from_value(withdrawal.clone()).unwrap()).unwrap();
    assert_eq!(withdrawal, w.snapshot());
    assert!(!w.can_order_army_march(UK, army));
    let fuel = w.naval_fleets()[fleet].fuel_milli;
    tick(&mut w, 1);
    assert_eq!(w.amphibious_landings()[landing].status, LandingStatus::Repelled);
    assert!(w.amphibious_landings()[landing].returning);
    assert!(w.army_embarked(army));
    assert_eq!(w.armies()[army].cell, beach, "no instant inland return");
    let voyage = w.naval_fleets()[fleet].voyage.as_ref().unwrap();
    assert!(voyage.arrival_day > w.clock.current_day());
    let arrival = voyage.arrival_day;
    let at_sea = w.snapshot();
    let mut w = b.restore_native(serde_json::from_value(at_sea.clone()).unwrap()).unwrap();
    assert_eq!(at_sea, w.snapshot());
    while w.clock.current_day() < arrival {
        assert!(!w.land_battle_in_progress());
        assert_eq!(w.land_battle_record().unwrap().id, battle_id);
        tick(&mut w, 1);
    }
    assert!(!w.army_unavailable_for_land(army));
    assert!(w.can_order_army_march(UK, army), "actual return restores march eligibility");
    assert!(!w.amphibious_landings()[landing].returning);
    assert!(w.naval_fleets()[fleet].embarked_army.is_none());
    assert_eq!(w.naval_fleets()[fleet].station, NavalStation::Port("port_london".into()));
    assert!(w.naval_fleets()[fleet].fuel_milli < fuel);
    let origin = catalogue().unwrap().ports["port_london"].lon_lat.unwrap();
    assert_eq!(w.armies()[army].cell,
        crate::military_grid::MilitaryCell::at(origin, w.armies()[army].cell.size_km).unwrap());
    assert_eq!(w.port_owner("port_marseille").as_deref(), Some(FR));
    b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
}

#[test]
fn repelled_assault_without_return_fuel_detains_living_personnel_at_the_beachhead() {
    for make_peace in [false, true] {
        let (b, mut w) = guarded_landing_at_marseille();
        let army = "army:guarded_landing";
        let fleet = "fleet:royal_home";
        let landing = "guarded_landing";
        let beach = w.armies()[army].cell;
        let members = w.armies()[army].strength + w.armies()[army].condition.wounded;
        let pool = w.armies()[army].pool.clone();
        // Exhaust the existing bunker; no replacement coal or rescue route exists.
        w.navy.fleets.get_mut(fleet).unwrap().fuel_milli = 0;
        if make_peace {
            w.apply_diplomatic_order(DiplomaticOrder {
                id: "peace_at_failed_beachhead".into(), issuer: UK.into(), counterparty: FR.into(),
                decision: DiplomaticAction::MakePeace { cede: BTreeSet::new() },
            }).unwrap();
        } else {
            w.finish_land_battle();
        }
        assert_eq!(w.amphibious_landings()[landing].status, LandingStatus::Withdrawing);
        let population = w.population.resident_pool(&pool).unwrap();
        // Settle the existing return decision at the same clock instant so the
        // comparison isolates detention from unrelated daily population changes.
        w.advance_landings().unwrap();
        assert_eq!(w.amphibious_landings()[landing].status,
            if make_peace { LandingStatus::Interned } else { LandingStatus::Captured });
        assert_eq!(w.amphibious_landings()[landing].detained_by.as_deref(), Some(FR));
        assert_eq!(w.armies()[army].cell, beach);
        assert_eq!(w.armies()[army].strength + w.armies()[army].condition.wounded, members);
        assert_eq!(w.population.resident_pool(&pool).unwrap(), population);
        let target = crate::formal_service::ServiceTarget::Strategic(army.into());
        let assigned: u64 = w.service.assigned_cohorts(&pool, &target).map(|(_, n)| n).sum();
        assert_eq!(assigned, members);
        assert!(w.naval_fleets()[fleet].embarked_army.is_none());
        assert!(w.naval_fleets()[fleet].voyage.is_none());
        assert!(w.army_detained(army));
        assert!(!w.can_order_army_march(UK, army), "captured and interned units are unavailable to AI");
        assert_failed_landing_cannot_garrison_retaken_coast(&b, &w, army);
        assert!(w.order_army_march(UK, army, beach).is_err());
        assert!(w.demobilize_army(UK, army, 10_000).is_err());
        assert!(w.mobilize_army(UK, army).is_err());
        assert!(w.set_army_composition(UK, army,
            crate::formal_bootstrap::army::ArmyComposition::infantry(members)).is_err());
        assert!(w.recruit_army(army, UK, "place:london", 1, 50).is_err());
        let detained = w.snapshot();
        let mut w = b.restore_native(serde_json::from_value(detained.clone()).unwrap()).unwrap();
        assert_eq!(detained, w.snapshot());
        assert!(!w.can_order_army_march(UK, army));
        for (field, value) in [("detained_by", json!("organization:invented_captor")),
            ("detained_minute", json!(-1)), ("returning", json!(true))] {
            let mut corrupt = detained.clone();
            corrupt["navy"]["landings"][landing][field] = value;
            assert!(b.restore_native(serde_json::from_value(corrupt).unwrap()).is_err());
        }
        tick(&mut w, 1);
        assert!(!w.land_battle_in_progress());
        assert_eq!(w.armies()[army].strength + w.armies()[army].condition.wounded, members);
        assert_eq!(w.armies()[army].cell, beach);
        b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    }
}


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
        id: w.next_diplomatic_order_id(),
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
        id: w.next_diplomatic_order_id(),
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
    campaign_opening_with_cotton(false)
}

fn campaign_opening_with_cotton(import_cotton: bool) -> WorldBootstrap {
    use crate::administrative::AdministrativeOpening;
    use crate::formal_bootstrap::organization_registration::historical_offices;
    let mut b = WorldBootstrap::load().unwrap();
    // The campaign's reduced administration must retain the registered
    // seat of government, including its district and its port transfers.
    let london = historical_offices().unwrap().iter()
        .find(|o| o.seat == "place:london" && o.polity == "british_isles_1900").unwrap();
    let district = b.organization_directory.office_seats[london.seat].0;
    // Real source-register IDs and real port/handling-station bindings, also in
    // source-only CI checkouts where the released political raster is absent.
    let mut rows = vec![
        (
            district.index() as u16,
            london.district,
            london.polity,
            london.seat,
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
    if import_cotton {
        let (mill, _) = reference.industrial_plants().find(|(plant, _)| plant.firm() == "firm:horrockses").unwrap();
        rows.push((mill.district_id.index() as u16, "administrative_region:gb_historic_lancashire",
            "british_isles_1900", "place:liverpool", "port_liverpool"));
    }
    let net = reference.transport.network();
    let mut places = BTreeMap::new();
    for &(id, _, _, place, port) in &rows {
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
    b.set_test_administration(AdministrativeOpening::decode(&serde_json::to_vec(&json!({
        "admin":rows.iter().map(|(id,key,polity,_,_)|json!({"id":key,"admin_id":id,"level":2,"registration":{"polity_id":format!("state:{polity}")}})).collect::<Vec<_>>(),
        "admin_state":rows.iter().map(|(id,key,polity,_,_)|json!({"region_id":key,"admin_id":id,"state":{"legal_polity_id":format!("state:{polity}"),"controlling_government_org_id":format!("organization:gov_{polity}"),"occupation":"unoccupied"}})).collect::<Vec<_>>(),
        "administrative_places":places,
    })).unwrap()).unwrap());
    if import_cotton {
        // This scenario opens with the Lancashire mill's prepaid cotton
        // exhausted. The same registered plant now places spot input orders.
        drop(reference);
        let industry = &mut std::sync::Arc::get_mut(&mut b.enterprise_opening).unwrap().industry;
        let mut mill = serde_json::to_value(&industry["firm:horrockses"]).unwrap();
        mill["opening_stock_milli"].as_object_mut().unwrap().remove("raw_cotton");
        industry.insert("firm:horrockses".into(), serde_json::from_value(mill).unwrap());
    }
    b
}
pub(in crate::formal_bootstrap) fn expedition(w: &mut InitialWorld, id: &str, members: u64) {
    expedition_at_scale(w, id, members, 50);
}

pub(in crate::formal_bootstrap) fn expedition_at_scale(w: &mut InitialWorld, id: &str, members: u64, scale: u8) {
    w.recruit_army(id, UK, "place:london", members, scale).unwrap();
    let destination = crate::military_grid::MilitaryCell::at(
        catalogue().unwrap().ports["port_london"].lon_lat.unwrap(),
        scale,
    )
    .unwrap();
    // Naval scenarios start with the expedition assembled on the land side
    // of the registered embarkation cell. The voyage remains a native order.
    w.stage_army_on_land(id, destination);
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
    let b = campaign_opening_with_cotton(true);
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
    let cotton_market = "place:liverpool";
    let uk_unit = w.market_unit_at(cotton_market).unwrap().to_owned();
    let uk_center = w.stock_center(&uk_unit, cotton_market);
    assert_eq!(w.credit_center(&w.enterprise_opening.industry["firm:horrockses"]).unwrap(), uk_center);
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
    // Opening quotes contain household demand. The first native settlement
    // publishes factory input orders, which drive freight during the campaign.
    tick(&mut w, 1);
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
    eprintln!(
        "first settled cotton demand {}, catalogue reserve target {}",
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
    // The freight record names the stock centers' stations. Its port
    // transfers link those stations to the piers on the Atlantic service.
    let cotton_route = [&us_center, &uk_center].map(|center| {
        center.strip_prefix("market:center:").expect("cotton market needs a local station").to_owned()
    });
    let cotton_modes = ModeSet::only(TransportMode::Shipping).with(TransportMode::PortTransfer);
    let atlantic_service = w.transport.network().segment("sea:001").unwrap().id.clone();
    let cotton_stocks = [us_center.clone(), uk_center.clone()];
    for day in 1..=120 {
        if matches!(day, 5 | 15 | 35) {
            // Scheduled merchant contracts give the blockade a controlled
            // cargo baseline even when the spot market books no imports.
            let cotton = "raw_cotton";
            let tonnes = 24;
            let load = w.macro_economy.freight_mass(cotton).unwrap().slots_milli(i64::from(tonnes) * 1000).unwrap();
            let [from, to] = &cotton_route;
            let now = w.clock.snapshot().total_minutes;
            let plan = w.transport.quote_service(from, to, cotton_modes, load, now, Traffic::Trade)
                .ok().filter(|plan| plan.route().legs.iter().any(|leg| leg.segment_id == atlantic_service));
            if day < 20 {
                let plan = plan.expect("the scheduled pre-blockade cotton cargo needs its Atlantic service");
                let value = w.local_market_quote(&us_unit, &us_center, cotton).unwrap().unit_centimes * i64::from(tonnes);
                w.macro_economy.book_trade(&us_unit, &uk_unit, cotton, f64::from(tonnes), value, plan,
                    Some(cotton_route.clone()), Some(cotton_stocks.clone()), &mut w.transport, &mut w.ledger,
                    w.clock.current_hour()).unwrap();
            } else {
                assert!(plan.is_none(), "the same cotton contract must lose its Atlantic service under blockade");
            }
        }
        // Completed reservations leave the transport book. Remember their actual
        // sea legs before settlement; do not count domestic rail lots as ships.
        for lot in w.macro_economy.shipments() {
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
                    && w.macro_economy.receiving_market(s) == uk_center
            })
            .collect();
        let a = &w.armies()["army:overseas"];
        rows.push(json!({"day":day,"arriving_cargo_lots":arrivals.len(),"arriving_units":arrivals.iter().map(|s|s.units).sum::<f64>(),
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
            eprintln!("naval day {day}: {}", rows.last().unwrap());
        }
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
    let before: u64 = rows[10..20]
        .iter()
        .map(|r| r["arriving_cargo_lots"].as_u64().unwrap())
        .sum();
    let during: u64 = rows[30..60]
        .iter()
        .map(|r| r["arriving_cargo_lots"].as_u64().unwrap())
        .sum();
    assert!(
        before > 0 && during < before * 3 / 2,
        "blockade must halve daily sea arrivals (before {before} lots / 10 days, during {during} lots / 30 days)"
    );
    let peak = rows[25..60]
        .iter()
        .map(|r| r["raw_cotton_price"].as_u64().unwrap())
        .max()
        .unwrap();
    let baseline = rows[19]["raw_cotton_price"].as_u64().unwrap();
    assert!(
        peak > baseline,
        "scarcity quote must rise after blockade: {peak} vs {baseline}"
    );
    assert_eq!(
        rows[110]["supply"], "Connected",
        "sea relief must restore army supply"
    );
    let summary = json!({"schema":"wwo-wave5-b-native-120-days-v1","rows":rows,"events":events,
        "naval_encounters":w.naval_encounters(),"landings":w.amphibious_landings(),
        "opening_fleets":catalogue().unwrap().fleets});
    if let Some(dir) = std::env::var_os("WWO_NAVY_AUDIT_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("wave5_b_naval_campaign.json"),
            serde_json::to_vec_pretty(&summary).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn peace_aborts_a_convoy_without_teleporting_survivors_or_capturing_the_coast() {
    let b = campaign_opening();
    let mut w = b.create("british_isles_1900").unwrap();
    crate::formal_bootstrap::army::settle_opening_fronts(&mut w, UK);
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
        id: w.next_diplomatic_order_id(),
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
fn dependent_port_keeps_civil_jurisdiction_after_supply_mandate_ends() -> io::Result<()> {
    use crate::org_core::{AffiliationAction, Percent};
    let b = WorldBootstrap::load()?;
    let mut w = b.create("british_isles_1900")?;
    // Use a registered dependency whose opening naval base would otherwise
    // provide a second way to draw supplies after command has lapsed.
    let (port, district, subject, parent, action) = catalogue()?.ports.values().find_map(|p| {
        let d = w.naval_port_district(p)?;
        let (s, g) = w.imperial_district(d)?;
        let a = w.fiscal_affiliation(s, g)?;
        if p.naval_government != g.organization || !a.obligations.supplies
            || w.diplomatic_actor(&s.organization) || !w.naval_harbour_access(&g.organization, &p.id) {
            return None;
        }
        let action = if a.terms.voluntary_exit { AffiliationAction::Withdraw } else { AffiliationAction::Release };
        Some((p.id.clone(), d, s.organization.clone(), g.organization.clone(), action))
    }).expect("registered dependent port with an opening naval base");
    let controller = w.jurisdiction_controller(district).unwrap().to_owned();
    let subject_id = w.org_registry.reporting_row(&subject).unwrap().id().clone();
    assert_eq!(w.supply_controller(district), Some(parent.as_str()));
    assert!(w.troop_transport_access(&parent, &port));
    w.org_registry.set_parent_control(&subject_id, Percent::new(0)?)?;
    assert!(!w.naval_harbour_access(&parent, &port));
    assert!(!w.troop_transport_access(&parent, &port));
    assert_eq!(w.jurisdiction_controller(district), Some(controller.as_str()));
    if action == AffiliationAction::Withdraw {
        w.apply_affiliation_decision(&subject, &parent, action)?;
    } else {
        w.apply_affiliation_decision(&parent, &subject, action)?;
    }
    assert!(w.org_registry.live(&subject_id)?.parent().is_none());
    assert_eq!(w.port_owner(&port).as_deref(), Some(controller.as_str()));
    assert_eq!(w.fiscal_district_owner(district), Some(subject.as_str()));
    assert!(!w.diplomatic_actor(&subject));
    assert_eq!(w.supply_controller(district), None);
    assert!(!w.naval_harbour_access(&parent, &port));
    assert!(!w.troop_transport_access(&parent, &port));
    assert!(!w.naval_purchase(&parent, &port, "detached_harbour", &[("coal", 1)])?);
    Ok(())
}

#[test]
fn convoy_returns_when_field_command_lapses_during_war() {
    use crate::org_core::Percent;

    let b = campaign_opening();
    let mut w = b.create("british_isles_1900").unwrap();
    let army = "army:recalled_convoy";
    crate::formal_bootstrap::army::settle_opening_fronts(&mut w, UK);
    let fleet = "fleet:royal_home";
    let order = "recalled_convoy";
    let receipt = "navy:embark:recalled_convoy:wheat";
    fund(&mut w, UK, 10_000_000_000);
    stock(&mut w, "port_london", 1_000_000.);
    expedition(&mut w, army, 600);
    war(&mut w, UK, FR);
    w.order_amphibious_landing(UK, order, army, fleet, "port_london",
        LandingTarget::Port("port_marseille".into()), false).unwrap();
    let paid = w.ledger.payment(receipt).unwrap().amount;
    tick(&mut w, 2);
    let unit = w.armies()[army].organization.clone();
    let provisions = w.amphibious_landings()[order].provisions;
    assert_eq!(w.amphibious_landings()[order].status, LandingStatus::Sailing);
    w.org_registry.set_parent_control(&unit, Percent::new(49).unwrap()).unwrap();
    assert!(!w.home_commands_army(&w.armies()[army]));
    assert!(w.army_supplied_by_home(&w.armies()[army]));
    tick(&mut w, 1);
    let convoy = &w.amphibious_landings()[order];
    assert!(w.naval_war(UK, FR));
    assert_eq!(convoy.status, LandingStatus::Repelled);
    assert!(convoy.returning && convoy.battle_id.is_none() && w.army_embarked(army));
    assert!(convoy.provisions < provisions);
    let remaining = convoy.provisions;
    let voyage = w.naval_fleets()[fleet].voyage.as_ref().unwrap();
    assert_eq!(voyage.destination, NavalStation::Port("port_london".into()));
    let days = voyage.arrival_day - w.clock.current_day();
    assert!(days > 0);

    let mut w = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    w.advance_navy_day().unwrap();
    assert!(w.army_embarked(army));
    assert_eq!(w.amphibious_landings()[order].provisions, remaining);
    assert_eq!(w.ledger.payment(receipt).unwrap().amount, paid);
    tick(&mut w, days - 1);
    assert!(w.army_embarked(army));
    let approach = w.snapshot();
    tick(&mut w, 1);
    assert!(!w.army_embarked(army));
    assert!(w.naval_fleets()[fleet].embarked_army.is_none());
    assert!(w.amphibious_landings()[order].battle_id.is_none());
    assert_eq!(w.port_owner("port_marseille").as_deref(), Some(FR));
    drop(w);

    // The same ship cannot unload at London if it changes hands before arrival.
    use crate::formal_bootstrap::organization_registration::{TerritorialChange, TerritorialOrder};
    let mut w = b.restore_native(serde_json::from_value(approach).unwrap()).unwrap();
    let district = w.administrative_opening.places["place:london"];
    w.apply_territorial_order(TerritorialOrder {
        id: "occupied_while_returning".into(),
        change: TerritorialChange::Transfer { regions: [district].into(), from: UK.into(), to: FR.into() },
        occupation: crate::administrative::Occupation::Occupied,
    }).unwrap();
    assert!(!w.troop_transport_access(UK, "port_london"));
    tick(&mut w, 1);
    assert!(w.army_embarked(army));
    assert!(matches!(w.naval_fleets()[fleet].station, NavalStation::Sea { .. }));
    assert_eq!(w.amphibious_landings()[order].origin_port_id, "port_london");
    if let Some(v) = &w.naval_fleets()[fleet].voyage {
        let NavalStation::Port(port) = &v.destination else { panic!("return destination must be a port") };
        assert_ne!(port, "port_london");
        assert!(w.troop_transport_access(UK, port));
        assert!(v.arrival_day > w.clock.current_day());
    }
    w.validate_navy().unwrap();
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
    w.stage_army_on_land("army:coast_guard", coast);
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
    assert_eq!(a.government, UK);
    assert_eq!(a.organization.as_str(), army);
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
                id: w.next_diplomatic_order_id(), issuer: UK.into(), counterparty: FR.into(),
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

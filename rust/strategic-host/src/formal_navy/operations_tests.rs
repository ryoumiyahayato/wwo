use super::*;
use crate::formal_bootstrap::WorldBootstrap;

const UK: &str = "organization:gov_british_isles_1900";
const JP: &str = "organization:gov_empire_of_japan";

#[test]
fn canada_blockade_calls_one_funded_patrol_only_while_protected() -> io::Result<()> {
    use crate::formal_bootstrap::organization_diplomacy::{DiplomaticAction, DiplomaticOrder};
    use crate::org_core::AffiliationAction;
    const US: &str = "organization:gov_united_states_1900";
    const CANADA: &str = "organization:gov_dominion_of_canada";
    let boot = WorldBootstrap::load()?;
    let mut w = boot.create("empire_of_japan")?;
    let attacker = "fleet:american_atlantic";
    let home = "fleet:royal_home";
    let fleet_ids = vec![home.to_owned()];
    let port = &catalogue()?.ports["port_montreal"];
    let district = w.naval_port_district(port).expect("Montreal district");
    assert_eq!(w.dominion_protector(district), Some(UK));
    w.deploy_naval_fleet(US, attacker, "sea:001", "north_atlantic")?;
    let arrival = w.navy.fleets[attacker].voyage.as_ref().unwrap().arrival_day;
    w.advance_migrated_domains((arrival - w.clock.current_day()) * 1440, &BTreeMap::new())?;
    assert!(w.navy.fleets[home].voyage.is_none());
    assert!(w.naval_segment_open(UK, "sea:012"));
    w.apply_diplomatic_order(DiplomaticOrder {
        id: w.next_diplomatic_order_id(), issuer: US.into(), counterparty: UK.into(),
        decision: DiplomaticAction::DeclareWar,
    })?;
    w.set_naval_blockade(US, attacker, Some(UK))?;
    assert!(!w.naval_segment_open(UK, "sea:012"));
    let before = w.snapshot();
    let day = w.clock.current_day();
    w.review_ai_naval_departures(day, &fleet_ids)?;
    let f = &w.navy.fleets[home];
    let voyage = f.voyage.as_ref().expect("funded Canadian relief");
    assert!(matches!(&voyage.destination, NavalStation::Sea { route_id, zone }
        if matches!(route_id.as_str(), "sea:012" | "sea:037") && zone == "north_atlantic"));
    assert_eq!(f.station, NavalStation::Port("port_london".into()));
    assert!(voyage.arrival_day > day && f.blockade_target.is_none());
    assert_eq!(w.navy.ai_patrols[home].opponent, US);
    let sent = w.snapshot();
    let all = w.navy.fleets.keys().filter(|id| w.navy.fleets[*id].government == UK)
        .cloned().collect::<Vec<_>>();
    w.review_ai_naval_departures(day, &all)?;
    assert_eq!(w.snapshot(), sent);

    let mut exited = boot.restore_native(serde_json::from_value(before).unwrap())?;
    exited.apply_affiliation_decision(CANADA, UK, AffiliationAction::Withdraw)?;
    assert_eq!(exited.dominion_protector(district), None);
    exited.review_ai_naval_departures(day, &fleet_ids)?;
    // Routine patrols may still sail on their weekly review day. They cannot
    // select the closed Canadian routes once the protection duty has ended.
    assert!(!exited.navy.fleets[home].voyage.as_ref().is_some_and(|v|
        matches!(&v.destination, NavalStation::Sea { zone, .. } if zone == "north_atlantic")));
    Ok(())
}

#[test]
fn docking_and_return_require_passage_coal_before_mutating_orders() {
    let boot = WorldBootstrap::load().unwrap();
    let fleet = "fleet:royal_home";
    for returning in [false, true] {
        let mut world = boot.create("empire_of_japan").unwrap();
        let (origin, destination) = if returning {
            ("port_liverpool", "port_london")
        } else {
            ("port_london", "port_liverpool")
        };
        let f = world.navy.fleets.get_mut(fleet).unwrap();
        f.station = NavalStation::Port(origin.into());
        f.blockade_target = Some("organization:gov_country_fra".into());
        let voyage = world
            .fleet_voyage(fleet, NavalStation::Port(destination.into()))
            .unwrap();
        let needed = (voyage.arrival_day - voyage.departure_day + 1) as u64
            * world.navy.fleets[fleet].daily_coal_milli();
        for fuel in [0, needed - 1] {
            world.navy.fleets.get_mut(fleet).unwrap().fuel_milli = fuel;
            let before = world.snapshot();
            let result = if returning {
                world.return_naval_fleet(UK, fleet)
            } else {
                world.dock_naval_fleet(UK, fleet, destination)
            };
            assert_eq!(
                result.unwrap_err().to_string(),
                "insufficient coal for ordered passage"
            );
            assert_eq!(world.snapshot(), before);
        }
        // The same reachable destination succeeds with exactly the passage's
        // existing coal. Submitting it must not also burn the daily fuel.
        world.navy.fleets.get_mut(fleet).unwrap().fuel_milli = needed;
        if returning {
            world.return_naval_fleet(UK, fleet).unwrap();
        } else {
            world.dock_naval_fleet(UK, fleet, destination).unwrap();
        }
        let f = &world.navy.fleets[fleet];
        assert_eq!(f.station, NavalStation::Port(origin.into()));
        assert_eq!(
            f.voyage.as_ref().unwrap().destination,
            NavalStation::Port(destination.into())
        );
        assert_eq!(f.fuel_milli, needed);
        assert!(f.blockade_target.is_none());
    }
}

#[test]
fn intact_fleet_recovers_readiness_from_paid_coal_without_hull_repairs() {
    let boot = WorldBootstrap::load().unwrap();
    let mut world = boot.create("empire_of_japan").unwrap();
    let fleet = "fleet:japanese_combined";
    let port = "port_yokohama";
    let f = world.navy.fleets.get_mut(fleet).unwrap();
    f.integrity_bp = 10000;
    f.readiness_bp = 0;
    f.fuel_milli = 0;
    let daily_coal = f.daily_coal_milli();
    let coal_load = daily_coal * 12;
    // Fund the fixture through the same explicit source account used by the
    // existing naval purchase tests; the coaling order must still pay for stock.
    let source = "account:naval_readiness_fixture";
    world
        .ledger
        .open_firm("firm:naval_readiness_fixture", source, 1_000_000_000)
        .unwrap();
    let treasury = world.ledger.treasury_account(JP).unwrap();
    world
        .ledger
        .transfer("readiness_funding", source, &treasury, 1_000_000_000, 0, "opening_cash", JP)
        .unwrap();
    world.advance_migrated_domains(1440, &BTreeMap::new()).unwrap();
    assert_eq!(world.navy.fleets[fleet].readiness_bp, 0);

    let p = &catalogue().unwrap().ports[port];
    let unit = world.market_unit_at(&p.transport_node_id).unwrap_or(&p.market_unit).to_owned();
    let center = world.stock_center(&unit, &p.transport_node_id);
    let coal_stock = coal_load as f64 / 1000. + 1.;
    world.macro_economy.set_test_local_inventory(&center, "coal", coal_stock);
    world.macro_economy.set_test_local_inventory(&center, "steel", 0.);
    let cash = world.ledger.default_account(JP).unwrap().available;
    world.refuel_naval_fleet(JP, fleet, coal_load).unwrap();
    assert!(world.ledger.default_account(JP).unwrap().available < cash);
    assert!((world.macro_economy.local_good(&center, "coal").unwrap().inventory - 1.).abs() < 1e-6);
    assert_eq!(world.navy.fleets[fleet].fuel_milli, coal_load);

    world.advance_migrated_domains(1440, &BTreeMap::new()).unwrap();
    let f = &world.navy.fleets[fleet];
    assert_eq!(f.integrity_bp, 10000);
    assert_eq!(f.readiness_bp, 250);
    assert_eq!(f.fuel_milli, coal_load - daily_coal);
    assert!(!f.repairing);
    let after = world.snapshot();
    world.advance_navy_day().unwrap();
    assert_eq!(world.snapshot(), after);
    for _ in 0..7 {
        world.advance_migrated_domains(1440, &BTreeMap::new()).unwrap();
    }
    let f = &world.navy.fleets[fleet];
    assert_eq!(f.integrity_bp, 10000);
    assert_eq!(f.readiness_bp, 2000);
    assert_eq!(f.fuel_milli, coal_load - 8 * daily_coal);
    assert!(f.effective_power() > 0);
    let (cash, budget) = world.ledger.cash_conservation();
    assert_eq!(cash, budget);
}

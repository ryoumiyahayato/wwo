use super::*;
use crate::{
    administrative::{AdministrativeOpening, Occupation},
    formal_bootstrap::{
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder},
        organization_registration::{
            PoliticalOrganizationKind, PoliticalOrganizationSeed, TerritorialChange,
            TerritorialOrder,
        },
        WorldBootstrap,
    },
    formal_clock::MINUTES_PER_DAY,
    formal_save::{read_native_slot, write_native_slot},
};
use serde_json::json;

const CASES: [(&str, &str, u16, u8); 3] = [
    (
        "place:london",
        "organization:gov_british_isles_1900",
        531,
        50,
    ),
    ("place:tokyo", "organization:gov_empire_of_japan", 9544, 25),
    (
        "place:new_york",
        "organization:gov_united_states_1900",
        9671,
        5,
    ),
];
const LAND_MARCH_CASES: [(&str, &str, u16, u8); 3] = [
    CASES[0],
    ("place:kyoto", "organization:gov_empire_of_japan", 9557, 25),
    ("place:washington", "organization:gov_united_states_1900", 9643, 5),
];
const WARLORD: &str = "organization:gov_army_test";

pub(super) fn opening() -> WorldBootstrap {
    opening_for(CASES)
}

fn opening_for(cases: [(&str, &str, u16, u8); 3]) -> WorldBootstrap {
    let mut b = WorldBootstrap::load().unwrap();
    let mut regions = Vec::new();
    let mut rows = Vec::new();
    let mut places = BTreeMap::new();
    // The officer registry validates seats against the real opening districts.
    // Keep a second domestic district for secession without inventing admin IDs.
    let registry: BTreeMap<String, u16> = serde_json::from_slice(include_bytes!(
        "../../../../data/world_map/historical/admin_id_registry.json"
    )).unwrap();
    let names: BTreeMap<_, _> = registry.iter().map(|(name, &id)| (id, name)).collect();
    for (place, owner, id, _) in cases {
        let other = match place {
            "place:london" => registry["administrative_region:gb_historic_middlesex"],
            "place:tokyo" => LAND_MARCH_CASES[1].2,
            "place:kyoto" => CASES[1].2,
            "place:new_york" => LAND_MARCH_CASES[2].2,
            "place:washington" => CASES[2].2,
            _ => unreachable!(),
        };
        for number in [id, other] {
            let name = names[&number];
            regions.push(json!({"id": name, "admin_id": number, "level": 2}));
            rows.push(json!({"region_id": name, "admin_id": number, "state": {
                "controlling_government_org_id": owner, "occupation": "unoccupied"
            }}));
        }
        places.insert(place, id);
    }
    b.set_test_administration(AdministrativeOpening::decode(
        &serde_json::to_vec(&json!({
            "admin": regions, "admin_state": rows, "administrative_places": places,
        }))
        .unwrap(),
    )
    .unwrap());
    b
}

fn territory(w: &mut InitialWorld, id: &str, change: TerritorialChange) {
    let occupation = match &change {
        TerritorialChange::Secede { .. } => Occupation::Unoccupied,
        _ => Occupation::Occupied,
    };
    w.apply_territorial_order(TerritorialOrder {
        id: id.into(),
        change,
        occupation,
    })
    .unwrap();
}

fn diplomacy(
    w: &mut InitialWorld,
    _id: &str,
    issuer: &str,
    counterparty: &str,
    decision: DiplomaticAction,
) {
    w.apply_diplomatic_order(DiplomaticOrder {
        id: w.next_diplomatic_order_id(),
        issuer: issuer.into(),
        counterparty: counterparty.into(),
        decision,
    })
    .unwrap();
}

fn resume(b: &WorldBootstrap, w: &InitialWorld, case: u16) -> InitialWorld {
    let path = std::env::temp_dir().join(format!(
        "wwo-strategic-army-{}-{case}.json",
        std::process::id()
    ));
    write_native_slot(&path, w).unwrap();
    let world = read_native_slot(&path, b);
    std::fs::remove_file(path).unwrap();
    world.unwrap()
}

#[test]
fn shared_county_muster_draws_once_and_stops_after_a_partial_transfer() -> io::Result<()> {
    let b = WorldBootstrap::load()?;
    let (place, owner, _, scale) = CASES[0];
    let mut w = b.create("british_isles_1900")?;
    wave5::settle_opening_fronts(&mut w, owner);
    let (district, pool) = w.army_recruitment_site(place).expect("London service register");
    let pool = pool.to_owned();
    let (port, port_district) = w.administrative_opening.places.iter()
        .find(|(other, id)| **id != district && w.army_recruitment_site(other)
            .is_some_and(|(_, key)| key == pool.as_str()))
        .map(|(name, id)| (name.clone(), *id)).expect("a second station in the same register");
    let free = w.army_volunteers(owner, district, &pool, u64::MAX)?.0;
    assert!(free > 80);
    assert_eq!(w.army_volunteers(owner, port_district, &pool, u64::MAX)?.0, free);
    w.recruit_army("army:joint_register", owner, place, 40, scale)?;
    assert_eq!(w.army_volunteers(owner, port_district, &pool, u64::MAX)?.0, free - 40);
    assert_eq!(w.army_recruitment_site(&port).unwrap().1, pool);
    territory(&mut w, "separate_port", TerritorialChange::Transfer {
        regions: [port_district].into(), from: owner.into(), to: CASES[1].1.into(),
    });
    assert_eq!(w.army_volunteers(owner, district, &pool, 40)?.0, 0);
    assert!(w.recruit_army("army:joint_repeat", owner, place, 40, scale).is_err());
    assert!(w.reinforce_army(owner, "army:joint_register", 40).is_err());
    let restored = b.restore_native(serde_json::from_value(w.snapshot())?)?;
    assert_eq!(restored.armies()["army:joint_register"].strength, 40);
    assert_eq!(restored.army_volunteers(owner, district, &pool, 40)?.0, 0);
    Ok(())
}

#[test]
fn garrison_retries_before_booking_and_recalled_passengers_never_join() -> io::Result<()> {
    use crate::org_core::Percent;
    let b = WorldBootstrap::load()?;
    let mut w = b.create("british_isles_1900")?;
    let (place, owner, _, scale) = CASES[0];
    wave5::settle_opening_fronts(&mut w, owner);
    let candidates = [String::from("army:post_first"), String::from("army:post_second")];
    let [first, second] = &candidates;
    for id in &candidates { w.recruit_army(id, owner, place, 20, scale)?; }
    let district = w.armies()[second].district;
    let pool = w.armies()[second].pool.clone();
    let serving = |w: &InitialWorld| w.population.cohorts_in(&pool)
        .map(|(cohort, _, _)| w.service.cohort_serving(&pool, cohort)).sum::<u64>();
    let enrolled = serving(&w);
    // Keep the first unit on defence. The second is already at a domestic
    // rail station outside the London register. Only the new intake travels.
    w.armies.directives.entry(first.clone()).or_default().posture = ArmyPosture::Defend;
    let cell = ["place:manchester", "place:liverpool"].into_iter().find_map(|place| {
        let cell = w.world_military_cell_at(w.place_coordinates(place)?, 5)?;
        let point = w.land_march_point(cell).ok()??;
        let d = w.administrative_opening.district_at(point)?;
        (d != district && w.reinforcement_station(owner, d, point).is_some()).then_some(cell)
    }).expect("second British passenger station");
    w.stage_army_on_land(second, cell);
    w.refresh_administrative_markets();
    let cash = |w: &InitialWorld| w.ledger.default_account(owner).unwrap().available;
    let from = w.transport.network().routing_node(place).unwrap().to_owned();
    let receiver = &w.armies()[second];
    let to = w.reinforcement_station(owner, w.deployed_district(receiver).unwrap(), receiver.point)
        .unwrap().to_owned();
    let quote = w.transport.quote(&from, &to, crate::transport::ModeSet::ALL, 5, w.clock.snapshot().total_minutes)?;
    let gap = 2 * quote.fare_centimes() - cash(&w);
    if gap > 0 {
        let treasury = w.ledger.treasury_account(owner)?;
        let market = w.market_unit_at(place).unwrap().to_owned();
        w.macro_economy.fund_scenario_treasury(&market, &mut w.ledger, &treasury, 0, gap)?;
    }
    let before = cash(&w);
    assert!(!w.reinforce_garrison(owner, &candidates, 5, 0)?);
    assert_eq!(cash(&w), before);
    assert!(w.armies.troop_transits.is_empty());
    assert_eq!(serving(&w), enrolled);
    assert!(w.reinforce_garrison(owner, &candidates, 5, before)?);
    assert!(!w.reinforce_garrison(owner, &candidates, 5, before)?);
    let ticket = w.troop_reservation_ids().next().expect("one paid intake");
    let plan = w.transport.plan(ticket).unwrap();
    let (start, finish, fare) = (plan.first_departure_minute(), plan.arrival_minute(), plan.fare_centimes());
    assert_eq!(fare, quote.fare_centimes());
    assert_eq!(cash(&w), before - fare);
    assert_eq!(serving(&w), enrolled + 5);
    let mut w = b.restore_native(serde_json::from_value(w.snapshot())?)?;
    assert_eq!(w.armies.troop_transits.len(), 1);
    assert_eq!(w.armies.troop_transits[&ticket].assignment(),
        Some((second.as_str(), owner, w.deployed_district(&w.armies()[second]).unwrap(), 5)));
    if start > w.clock.snapshot().total_minutes {
        w.advance_migrated_domains(start - w.clock.snapshot().total_minutes, &BTreeMap::new())?;
    }
    assert!(w.transport.moving(ticket));
    let unit = w.armies()[second].organization.clone();
    w.org_registry.set_parent_control(&unit, Percent::new(0)?)?;
    w.settle_troop_transits()?;
    assert!(w.armies.troop_transits[&ticket].assignment().is_none());
    w.org_registry.set_parent_control(&unit, Percent::new(100)?)?;
    let mut w = b.restore_native(serde_json::from_value(w.snapshot())?)?;
    assert!(w.armies.troop_transits[&ticket].assignment().is_none());
    let paid = cash(&w);
    w.clock.advance_minutes(finish - w.clock.snapshot().total_minutes)?;
    w.transport.advance(finish);
    let refund = w.transport.unused_fare(ticket).unwrap_or(0);
    assert!(refund < fare);
    w.settle_troop_transits()?;
    w.settle_troop_transits()?;
    assert!(w.armies.troop_transits.is_empty() && w.transport.plan(ticket).is_none());
    assert_eq!(cash(&w), paid + refund);
    assert_eq!(w.armies()[first].strength, 20);
    assert_eq!(w.armies()[second].strength, 20);
    assert_eq!(serving(&w), enrolled);
    assert!(w.reinforce_garrison(owner, &candidates, u64::MAX, before).is_err());
    w.reinforce_army(owner, second, 5)?;
    let ticket = w.troop_reservation_ids().next().unwrap();
    let finish = w.transport.plan(ticket).unwrap().arrival_minute();
    w.clock.advance_minutes(finish - w.clock.snapshot().total_minutes)?;
    w.transport.advance(finish);
    w.settle_troop_transits()?;
    assert_eq!(w.armies()[second].strength, 25);
    assert_eq!(serving(&w), enrolled + 5);
    Ok(())
}

#[test]
fn recruited_army_rebuilds_markets_before_the_next_day() {
    let b = opening();
    for (place, owner, _, scale) in CASES {
        let mut w = b.create("empire_of_japan").unwrap();
        w.recruit_army("army:cache_regression", owner, place, 40, scale).unwrap();
        assert!(w.administrative_market_book.is_none());
        let mut refreshed = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        assert!(refreshed.administrative_market_book.is_some());
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        refreshed.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert!(w.administrative_market_book.is_some());
        assert!(w.snapshot() == refreshed.snapshot(), "{place}: lazy and restored market rebuilds diverged");
    }
}

#[test]
fn generated_reserve_board_restores_and_invalidates_on_release() {
    use super::super::{enterprise_construction, CityParcel};
    use crate::battlefield_terrain::BuildingState;
    let mut b = opening();
    let _plan = enterprise_construction::tests::london_plan(&mut b, "army-board");
    let mut w = b.create("british_isles_1900").unwrap();
    // The reserve-board case starts in peacetime. Wartime muster cannot
    // issue weapons from a distant warehouse, even to a valid signatory.
    wave5::settle_opening_fronts(&mut w, CASES[0].1);
    let actor = "person:historical_salisbury";
    let parcel = CityParcel {
        city_id: "reba:chandler:817".into(),
        parcel_id: [-108, -10],
    };
    let point = enterprise_construction::allocated_reserve_points(
        &w.enterprise_opening.city_models,
        &[parcel.city_id.as_str()].into(),
    )
    .unwrap()
    .into_iter()
    .find(|(p, _)| p == &parcel)
    .unwrap()
    .1;
    let region = w.world_military_cell_at(point, 50).unwrap();
    let local = region.local_at(point).unwrap().map(f64::from);
    w.occupy_military_reserve(
        "army_reserve",
        "organization:historical_uk_government",
        actor,
        parcel.clone(),
    )
    .unwrap();
    let mut loaded = resume(&b, &w, 2101);
    for game in [&mut w, &mut loaded] {
        let board = game.army_board(region, None).unwrap();
        let site = board.world_site_at(point).unwrap();
        assert_eq!(site.admin_id, AdminId::from_pixel(CASES[0].2));
        assert_eq!(site.building_parcel, Some(parcel.clone()));
        assert_eq!(
            board.parcel_at(local[0], local[1]).unwrap().building,
            BuildingState::Standing
        );
        game.release_military_reserve("army_reserve", actor)
            .unwrap();
        let board = game.army_board(region, None).unwrap();
        assert_eq!(board.world_site_at(point).unwrap().building_parcel, None);
    }
    let point = w.place_coordinates("place:london").unwrap();
    let cell = w.world_military_cell_at(point, 5).unwrap();
    assert!(w.recruit_player_army(point, cell, 100).is_err());
    w.player = actor.into();
    let first = w.recruit_player_army(point, cell, 100).unwrap();
    let second = w.recruit_player_army(point, cell, 100).unwrap();
    assert_eq!(
        w.next_player_army(cell, Some(&first)),
        Some(second.as_str())
    );
    assert_eq!(
        w.next_player_army(cell, Some(&second)),
        Some(first.as_str())
    );
    let away = cell
        .same_band_neighbors()
        .into_iter()
        .flatten()
        .next()
        .unwrap();
    w.march_player_army(&first, away).unwrap();
    assert_eq!(w.armies()[&first].destination, Some(away));
}

#[test]
fn military_reserve_requires_the_issuing_governments_current_signature() {
    use super::super::{enterprise_construction, CityParcel};
    use crate::{administrative::AdminStateTable, org_core::{OfficeCommand, Percent, Principal}};
    let mut b = opening();
    let _plan = enterprise_construction::tests::london_plan(&mut b, "army-reserve-signatures");
    let mut w = b.create_sovereign("british_isles_1900").unwrap();
    let alias = "organization:historical_uk_government";
    let actor = "person:historical_salisbury";
    assert_eq!(w.player, actor);
    let id = OrgId::new(CASES[0].1).unwrap();
    let deputy = w.office_options(&id).into_iter().find_map(|option| match option {
        OfficeCommand::Delegate(Principal::Person(p)) if w.serves_government(id.as_str(), &p) => Some(p),
        _ => None,
    }).unwrap();
    let parcel = CityParcel { city_id: "reba:chandler:817".into(), parcel_id: [-108, -10] };
    let district = w.military_reserve_district(&parcel.city_id).unwrap();
    let reserve = "reserve_signature";
    assert!(w.occupy_military_reserve(reserve, alias, &deputy, parcel.clone()).is_err());
    w.occupy_military_reserve(reserve, alias, actor, parcel.clone()).unwrap();
    w.recruit_army("army:foreign_parcel", CASES[1].1, CASES[1].0, 40, CASES[1].3).unwrap();
    let branch = w.armies()["army:foreign_parcel"].organization.clone();

    AdminStateTable::set_contested(&mut w.administrative_state, district, true);
    assert!(w.release_military_reserve(reserve, actor).is_err());
    AdminStateTable::set_contested(&mut w.administrative_state, district, false);
    let point = enterprise_construction::allocated_reserve_points(
        &w.enterprise_opening.city_models, &BTreeSet::from([parcel.city_id.as_str()]),
    ).unwrap().into_iter().find(|(key, _)| key == &parcel).unwrap().1;
    let cell = MilitaryCell::at_with_topology(point, 5, w.military_grid_topology()).unwrap();
    let change = crate::administrative::BattleControlChange {
        admin_id: district, objective: cell, at: w.clock().snapshot(),
        previous_government_org_id: CASES[0].1.into(),
        controlling_government_org_id: CASES[2].1.into(),
    };
    let neighbor = cell.same_band_neighbors().into_iter().flatten().next().unwrap();
    assert_eq!(AdminStateTable::capture_site(&mut w.administrative_state, &change,
        &BTreeSet::from([cell, neighbor])), Some(false));
    assert!(w.grant_military_concession(reserve, &branch).is_err());
    assert!(w.release_military_reserve(reserve, actor).is_err());
    let outsider = w.government_cabinet(CASES[2].1).unwrap().leader.clone().unwrap();
    w.player = outsider.clone();
    assert!(w.player_commands_government(CASES[2].1));
    for occupation in [Occupation::Occupied, Occupation::Unoccupied] {
        std::sync::Arc::make_mut(&mut w.administrative_state).set_control(district, CASES[2].1, occupation);
        assert!(w.release_military_reserve(reserve, actor).is_err());
        assert!(w.release_military_reserve(reserve, &outsider).is_err());
        assert!(w.grant_military_concession(reserve, &branch).is_err());
    }
    std::sync::Arc::make_mut(&mut w.administrative_state).set_control(district, CASES[0].1, Occupation::Unoccupied);
    w.player = actor.into();
    w.grant_military_concession(reserve, &branch).unwrap();
    w.issue_office_command(&id, OfficeCommand::Delegate(Principal::Person(deputy.clone()))).unwrap();
    assert!(w.serves_government(id.as_str(), actor));
    assert!(w.release_military_reserve(reserve, actor).is_err());

    let mut restored = resume(&b, &w, 2102);
    assert!(restored.administration().concessions().any(|(_, lease)|
        lease.reserve == reserve && lease.host == id.as_str() && lease.branch == branch));
    assert!(restored.council_holding_details(&id).iter().any(|line| line.contains("军用租界")));
    assert!(restored.readable_district_parcels(district).iter()
        .any(|(kind, p, place)| *kind == "军事" && *p == &parcel && *place == Some("place:london")));
    for slot in 0..w.org_registry.live(&id).unwrap().factions().len() {
        w.org_registry.set_discontent(&id, slot, Percent::new(100).unwrap()).unwrap();
    }
    assert_eq!(w.org_registry.office_control(&id), 0);
    assert!(w.release_military_reserve(reserve, &deputy).is_err());

    restored.release_military_reserve(reserve, &deputy).unwrap();
    assert!(!restored.readable_district_parcels(district).iter().any(|(_, p, _)| *p == &parcel));
    assert!(!restored.administration().concessions().any(|(_, lease)| lease.reserve == reserve));
    let released = restored.council_holding_details(&id);
    assert!(released.iter().any(|line| line.contains("军用预留地") && line.contains("已释放")));
    assert!(!released.iter().any(|line| line.contains("军用租界")));
    restored.occupy_military_reserve("second_reserve", alias, &deputy, parcel.clone()).unwrap();
    restored.issue_office_command(&id, OfficeCommand::Resume).unwrap();
    assert!(restored.release_military_reserve("second_reserve", &deputy).is_err());
    restored.release_military_reserve("second_reserve", actor).unwrap();
    restored.validate_military_reserves().unwrap();

    // Non-voluntary detachment ends the foreign lease only.
    let mut split = restored;
    let reserve = "garrison_reserve";
    split.occupy_military_reserve(reserve, alias, actor, parcel).unwrap();
    split.grant_military_concession(reserve, &branch).unwrap();
    let foreign = CASES[1].1;
    let parent = split.military_parent_id(foreign).unwrap();
    let slot = (0..split.org_registry.live(&parent).unwrap().factions().len())
        .find(|&i| i != split.org_registry.live(&parent).unwrap().ruling_faction()).unwrap();
    let children: Vec<_> = split.armies().values()
        .filter(|army| split.military_organization(&army.organization).unwrap().parent() == Some(&parent))
        .map(|army| army.organization.clone()).collect();
    let votes: Vec<_> = children.iter().map(|child| crate::org_core::Alignment {
        child, legitimacy: if child == &branch { 0 } else { -1 }, ideology: 0, economic_leverage: 0,
    }).collect();
    split.org_registry.advance(&parent, slot, crate::org_core::DemandKind::Power, Percent::new(100).unwrap()).unwrap();
    assert!(split.resolve_military_showdown(foreign, slot, &[], None).is_err());
    assert!(split.administration().concessions().any(|(_, lease)| lease.branch == branch));
    let before = split.ledger.cash_conservation();
    split.resolve_military_showdown(foreign, slot, &votes, None).unwrap();
    assert_eq!(split.ledger.cash_conservation(), before);
    let split = resume(&b, &split, 2104);
    assert!(split.military_organization(&branch).unwrap().parent().is_none());
    assert_eq!(split.military_organization(&branch).unwrap().former_military_parent(), Some(&parent));
    assert!(!split.administration().concessions().any(|(_, lease)| lease.branch == branch));
    assert!(split.military_reserve_uses().any(|(key, row)| key == reserve && row.released.is_none()));
}

#[test]
fn former_enemy_garrison_is_not_a_subversion_target_after_release() {
    use crate::{formal_bootstrap::character_actions::{ActionOutcome, CharacterAction},
        org_core::{AffiliationAction, Percent}};
    let b = opening();
    let mut w = b.create_sovereign("british_isles_1900").unwrap();
    let (place, owner, id, _) = CASES[0];
    let foreign = CASES[2].1;
    let actor = w.player.clone();
    let army = "army:foreign_watch";
    let district = AdminId::from_pixel(id).unwrap();
    // Recruit the foreign watch before war, without requisitioning a
    // wartime arsenal that the foreign government does not have in London.
    wave5::settle_opening_fronts(&mut w, foreign);
    w.apply_territorial_order(TerritorialOrder {
        id: "london_station".into(),
        change: TerritorialChange::Transfer {
            regions: [district].into(), from: owner.into(), to: foreign.into(),
        },
        occupation: Occupation::Unoccupied,
    }).unwrap();
    w.recruit_army(army, foreign, place, 40, 25).unwrap();
    diplomacy(&mut w, "war", owner, foreign, DiplomaticAction::DeclareWar);
    // Isolate the loss of the formal link from an existing supply crisis.
    let unit = w.armies.units.get_mut(army).unwrap();
    unit.morale = 40;
    unit.supply = ArmySupply::CutOff;
    w.org_registry.set_parent_control(&unit.organization, Percent::new(0).unwrap()).unwrap();
    let proposal = w.subversion_targets(&actor).into_iter().find(|t| t.army == army).unwrap();
    // Cover the seven-day operation with an actual payment from the local
    // market. Being the signatory confers no personal right to treasury cash.
    let purse = w.ledger.default_account(&actor).unwrap();
    let gap = proposal.funds + 30 - purse.available;
    if gap > 0 {
        let recipient = purse.account_id.to_owned();
        let residents = format!("cohort:producers:{}:0", w.market_center_at(place).unwrap());
        let payer = w.ledger.default_account(&residents).unwrap().account_id.to_owned();
        let balance = w.ledger.cash_conservation();
        w.ledger.transfer("case:private_sale", &payer, &recipient, gap, 0, "goods", place).unwrap();
        assert_eq!(w.ledger.cash_conservation(), balance);
    }
    let available = w.ledger.default_account(&actor).unwrap().available;
    let action = w.start_character_action(&actor, CharacterAction::SubvertTroops {
        army: army.into(), government: proposal.government, funds: proposal.funds,
    }).unwrap();
    let quote = w.character_action(action).unwrap().quote;
    assert_eq!(w.ledger.default_account(&actor).unwrap().available, available - quote.fee - quote.capital);
    w.apply_affiliation_decision(foreign, army, AffiliationAction::Release).unwrap();
    assert!(!w.subversion_targets(&actor).iter().any(|t| t.army == army));
    w.clock.advance_minutes(quote.duration_minutes).unwrap();
    w.settle_character_actions().unwrap();
    assert_eq!(w.character_action(action).unwrap().outcome, ActionOutcome::Failed);
    assert!(w.character_action(action).unwrap().reason.contains("脱离原政府建制"));
    assert!(w.ledger.payment(&format!("character-subversion:{action}")).is_none());
    assert_eq!(w.ledger.default_account(&actor).unwrap().available, available - quote.fee);
    assert!(w.military_organization(&w.armies()[army].organization).unwrap().parent().is_none());
}

#[test]
fn march_crosses_clipped_bands_and_date_line_one_cell_per_day() {
    for (start, end) in [([179.93, 2.], [-179.93, 2.]), ([5.93, 2.], [6.07, 2.])] {
        let goal = MilitaryCell::at(end, 5).unwrap();
        let mut army = StrategicArmy {
            organization: OrgId::legacy_army(),
            government: String::new(),
            recruiting_place: String::new(),
            district: AdminId::from_pixel(1).unwrap(),
            pool: String::new(),
            strength: 1,
            composition: None,
            ordnance: ArmyOrdnance::default(),
            morale: 100,
            supply: ArmySupply::CutOff,
            condition: ArmyCondition::default(),
            cell: MilitaryCell::at(start, 25).unwrap(),
            point: start,
            destination: Some(goal),
        };
        let mut cells = BTreeSet::new();
        for _ in 0..8 {
            if army.destination.is_none() {
                break;
            }
            march(&mut army);
            assert_eq!(MilitaryCell::at(army.point, 5), Some(army.cell));
            assert!(cells.insert(army.cell));
        }
        assert!(cells.len() > 1);
        assert_eq!(army.destination, None);
        assert_eq!(army.cell, goal);
    }
}

#[test]
fn canada_relief_requires_public_invasion_war_and_supplied_command() -> io::Result<()> {
    use crate::formal_bootstrap::council::{Directory, Measure};
    use crate::org_core::{AffiliationAction, Amendment, Percent};
    let mut w = WorldBootstrap::load()?.create("empire_of_japan")?;
    let uk = CASES[0].1;
    let us = CASES[2].1;
    let guard = "army:canadian_relief";
    let enemy = "army:canadian_incursion";
    for owner in [uk, us] { wave5::settle_opening_fronts(&mut w, owner); }
    // The full register may share a port's population pool across districts.
    // Use only a home district with its own eligible civilian intake.
    for (army, owner) in [(guard, uk), (enemy, us)] {
        let place = w.administrative_opening.places.iter().find_map(|(place, &district)| {
            if w.administration().get(district)?.controlling_government_org_id.as_deref() != Some(owner)
                || w.imperial_district(district).is_some() || !w.registration_allows_recruitment(district)
                || !strategic(w.world_military_cell_at(w.place_coordinates(place)?, 5)?) { return None; }
            let (_, pool) = w.army_recruitment_site(place)?;
            (w.army_volunteers(owner, district, pool, 100).ok()?.0 == 100).then(|| place.clone())
        }).unwrap_or_else(|| panic!("no eligible home muster for {owner}, {} registered places",
            w.administrative_opening.places.len()));
        w.recruit_army(army, owner, &place, 100, 5)?;
    }
    w.refresh_administrative_markets();
    let sites = w.army_sites()?;
    // This local order test starts with both recruited formations already
    // ashore. Use a real Canadian supply station and an adjacent dry cell.
    let (origin, target) = w.administrative_opening.places.iter().find_map(|(place, &district)| {
        if w.district_government_scaffold(district)?.organization != "organization:gov_dominion_of_canada"
            || w.dominion_protector(district) != Some(uk) { return None; }
        let cell = w.world_military_cell_at(w.place_coordinates(place)?, 5)?;
        let start = w.land_march_point(cell).ok()??;
        if w.administrative_opening.district_at(start)? != district { return None; }
        let mut staged = w.armies()[guard].clone();
        staged.cell = cell;
        staged.point = start;
        if !sites.army_supplied(&w, &staged) || sites.procurement_sources(&w, &staged).is_empty() {
            return None;
        }
        let neighbor = cell.same_band_neighbors().into_iter().flatten().find(|&other| {
            w.land_march_point(other).ok().flatten().is_some_and(|p|
                w.administrative_opening.district_at(p) == Some(district)
                    && w.land_march_connected(start, p).unwrap())
        })?;
        Some((cell, neighbor))
    }).expect("accessible Canadian station and adjacent land");
    w.stage_army_on_land(guard, origin);
    w.stage_army_on_land(enemy, target);
    assert!(!w.colonial_post_authorized(uk, w.deployed_district(&w.armies()[guard]).unwrap()));
    let day = w.clock.current_day();
    w.defend_dominions(day);
    assert_eq!(w.armies()[guard].destination, None);
    diplomacy(&mut w, "invasion", us, uk, DiplomaticAction::DeclareWar);
    w.defend_dominions(day);
    assert_eq!(w.armies()[guard].destination, None, "unissued rations");
    wave5::fund(&mut w, uk, 10_000_000, "relief");
    for (_, center, _) in sites.procurement_sources(&w, &w.armies()[guard]) {
        for good in MILITARY_GOODS { w.macro_economy.set_test_local_inventory(&center, good, 1000.); }
    }
    w.procure_army_day(guard, &sites)?;
    let cost = w.armies()[guard].ordnance.last_spending;
    let attacking_org = w.armies()[enemy].organization.clone();
    let parent = w.org_registry.live(&attacking_org)?.parent().unwrap().clone();
    let order = Measure::Affiliation { other: enemy.into(), action: AffiliationAction::PrioritizeSupply };
    for value in [0, 5, 49] {
        w.org_registry.amend(&attacking_org, Amendment::Openness(Percent::new(value)?))?;
        w.defend_dominions(day);
        assert_eq!(w.armies()[guard].destination, None, "no hidden counter");
        assert_eq!(w.council_access(&attacking_org), 0);
        assert_eq!(w.council_name(&attacking_org), "未公开组织");
        assert!(!w.find_organizations(Directory::Military, enemy).contains(&attacking_org));
        assert!(!w.affiliation_options(us).iter().any(|(other, _)| other == enemy));
        assert_eq!(w.measure_name(&parent, &order), "上级干预 · 未公开组织");
    }
    w.org_registry.amend(&attacking_org, Amendment::Openness(Percent::new(50)?))?;
    assert!(w.find_organizations(Directory::Military, enemy).contains(&attacking_org));
    assert!(w.affiliation_summary(enemy).is_empty());
    w.org_registry.amend(&attacking_org, Amendment::Openness(Percent::new(100)?))?;
    let guarding_org = w.armies()[guard].organization.clone();
    w.org_registry.set_parent_control(&guarding_org, Percent::new(0)?)?;
    w.defend_dominions(day);
    assert_eq!(w.armies()[guard].destination, None, "no effective command");
    w.org_registry.set_parent_control(&guarding_org, Percent::new(100)?)?;
    w.settle_occupation_duties()?;
    assert_eq!(w.armies()[guard].destination, Some(target));
    assert_eq!(w.armies()[guard].cell, origin);
    assert_eq!(w.armies()[guard].ordnance.last_spending, cost);
    Ok(())
}

#[test]
fn three_continents_recruit_march_and_resume_occupation_on_the_host_clock() {
    let b = opening_for(LAND_MARCH_CASES);
    for (i, (place, owner, id, scale)) in LAND_MARCH_CASES.into_iter().enumerate() {
        let mut w = b.create("empire_of_japan").unwrap();
        let enemy = CASES[(i + 1) % CASES.len()].1;
        let district = AdminId::from_pixel(id).unwrap();
        let home = w.world_military_cell_at(w.place_coordinates(place).unwrap(), scale).unwrap();
        let army = "army:first";
        assert!(w.recruit_army(army, enemy, place, 13, scale).is_err());
        assert!(w.recruit_army(army, owner, place, u64::MAX, scale).is_err());
        let rifles = |world: &InitialWorld| world.treasury_arms(owner, "small_arms")
            .filter(|(_, site, _)| *site == district).map(|(_, _, n)| n).sum::<i64>();
        if place == "place:london" {
            assert!(w.active_opponent(owner).is_some(), "opening wartime muster");
        }
        let purchased = if w.active_opponent(owner).is_some() {
            // Wartime muster draws from the recruiting district before reserving volunteers.
            let pool = w.army_recruitment_site(place).unwrap().1.to_owned();
            let civilians = wave5::civilian_adults(&w, &pool);
            assert_eq!(rifles(&w), 0);
            let err = w.recruit_army(army, owner, place, 13, scale).unwrap_err();
            assert!(err.to_string().contains("当地军械库库存不足"), "{place}: {err}");
            assert!(!w.armies().contains_key(army));
            assert_eq!(wave5::civilian_adults(&w, &pool), civilians);

            w.refresh_administrative_markets();
            let unit = w.market_unit_at(place).unwrap().to_owned();
            let center = w.stock_center(&unit, place);
            assert_eq!(w.treasury_armory_site(owner, &center), Some(district), "{place}: {center}");
            let room = w.public_store_target(owner, &unit, "small_arms")
                - w.public_stores(owner, "small_arms") - w.arms_inbound(owner, "small_arms");
            assert!(room >= 13, "{place}: room={room}");
            if w.macro_economy.local[&center].goods["small_arms"].inventory < 0.013 {
                w.macro_economy.set_test_local_inventory(&center, "small_arms", 0.25);
            }
            let day = w.clock.current_day();
            let treasury = w.ledger.treasury_account(owner).unwrap();
            let cash = w.ledger.default_account(owner).unwrap().available;
            if cash < 10_000 {
                w.macro_economy.fund_scenario_treasury(&unit, &mut w.ledger, &treasury, day, 10_000 - cash).unwrap();
            }
            w.procure_government_stores(owner, &unit, &[district], 10_000).unwrap();
            let bought = rifles(&w);
            assert!(bought >= 13, "{place}: {center} supplied {bought} on day {day}");
            let payment = w.ledger.payment(&format!("public_stock:{owner}:{day}:small_arms")).unwrap();
            assert!(payment.amount > 0);
            assert_eq!(payment.minute, w.clock.snapshot().total_minutes);
            Some(bought)
        } else { None };
        w.recruit_army(army, owner, place, 13, scale)
            .unwrap_or_else(|e| panic!("{place}: {e}"));
        if let Some(bought) = purchased {
            assert_eq!(w.armies()[army].ordnance.equipment_milli["small_arms"], 13);
            assert_eq!(rifles(&w), bought - 13);
        }
        let return_point = w.land_march_point(home).unwrap().unwrap();
        let start = w.armies()[army].point;
        let neighbor = |start| home.same_band_neighbors().into_iter().flatten().find(|&cell| {
            w.land_march_point(cell).unwrap().is_some_and(|target| {
                w.land_march_connected(start, target).unwrap()
                    && w.land_march_connected(target, return_point).unwrap()
            })
        });
        let away = if let Some(away) = neighbor(start) {
            away
        } else {
            let away = neighbor(return_point)
                .unwrap_or_else(|| panic!("{place}: no adjacent dry route in both directions"));
            w.stage_army_on_land(army, home);
            away
        };
        let pool = w.armies()[army].pool.clone();
        // The host clock settles civilian births, deaths and migration on the
        // march. Reconcile the exact pool against journal flows, not today's
        // observed balance. A parent scope includes its separate leaf pools.
        let opening = w.population().resident_pool(&pool).unwrap();
        let journal_net = |world: &InitialWorld| {
            let net = |scope: &str| {
                let rows = world.population().recorded_population_days(Some(scope), world.clock(), 31);
                assert_eq!(rows.len() as i64, world.clock().current_day() + 1);
                assert!(rows.iter().all(|row| row.journal_covers_day));
                rows.iter().map(|row| row.net()).sum::<i64>()
            };
            net(&pool) - world.population().partitions(&pool).map(|(leaf, _, _)| net(leaf)).sum::<i64>()
        };
        let initial_net = journal_net(&w);
        let serving = |w: &InitialWorld| {
            w.service
                .assigned_cohorts(&pool, &ServiceTarget::Strategic(army.into()))
                .map(|(_, n)| n)
                .sum::<u64>()
        };
        assert_eq!(serving(&w), 13);
        assert!(w.recruit_army(army, owner, place, 1, scale).is_err());
        assert!(w.order_army_march(enemy, army, away).is_err());
        w.order_army_march(owner, army, away).unwrap();
        let mut w = resume(&b, &w, id);
        assert_eq!(w.armies()[army].destination, Some(away));
        if let Some(bought) = purchased {
            assert_eq!(rifles(&w), bought - 13);
        }
        for _ in 0..3 {
            w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            if w.armies()[army].destination.is_none() { break; }
        }
        assert_eq!(w.armies()[army].cell, away);
        assert_eq!(w.armies()[army].supply, ArmySupply::CutOff);
        assert!(!w.land_battle_in_progress());
        territory(
            &mut w,
            "transfer",
            TerritorialChange::Transfer {
                regions: [district].into(),
                from: owner.into(),
                to: enemy.into(),
            },
        );
        diplomacy(&mut w, "war", owner, enemy, DiplomaticAction::DeclareWar);
        w.order_army_march(owner, army, home).unwrap();
        let mut contact_minute = (w.clock.current_day() + 1) * MINUTES_PER_DAY;
        for _ in 0..3 {
            let minutes = contact_minute + 42 - w.clock.snapshot().total_minutes;
            w.advance_migrated_domains(minutes, &BTreeMap::new()).unwrap();
            if w.land_battle_in_progress() { break; }
            contact_minute += MINUTES_PER_DAY;
        }
        assert!(w.land_battle_in_progress());
        assert_eq!(w.clock().snapshot().total_minutes, contact_minute);
        let delta = journal_net(&w) - initial_net;
        let population = Some(opening.checked_add_signed(delta).unwrap());
        assert_eq!(w.population().resident_pool(&pool), population);
        assert_eq!(serving(&w), 13);
        println!("{place}: residents={opening} journal_net={delta} at_contact={population:?}");
        // One engagement takes one registered site. Make this the decisive
        // victory and carry the earlier minority through the native save.
        let (_, _, _, objective, target) = w.land_battle_record().unwrap().active_parties().unwrap();
        assert_eq!(target, district);
        super::super::battle::stage_previous_site_victories(&mut w, district, objective, owner);
        let total = w.military_district_keys(district).unwrap().len();
        let previous = w.administration().get(district).unwrap().occupied_sites.clone();
        assert_eq!(previous.len(), total / 2);
        assert!(previous.iter().all(|(site, who)| *site != objective && who == owner));
        let mut loaded = resume(&b, &w, id);
        assert_eq!(loaded.administration().get(district).unwrap().occupied_sites, previous);
        for game in [&mut w, &mut loaded] {
            game.advance_active_land_battle(1, None, Default::default())
                .unwrap();
            let record = game.land_battle_record().unwrap();
            assert_eq!(
                record.battle.outcome,
                Some(LandBattleOutcome::FriendlyVictory)
            );
            let change = record.control_change().unwrap();
            assert_eq!(change.admin_id, district);
            assert_eq!(change.previous_government_org_id, enemy);
            assert_eq!(change.controlling_government_org_id, owner);
            assert_eq!(
                game.administration().get(district).unwrap().occupation,
                Occupation::Occupied
            );
            assert_eq!(game.population().resident_pool(&pool), population);
            assert_eq!(serving(game), 13);
        }
        let loaded = resume(&b, &loaded, id);
        assert_eq!(
            w.snapshot()["land_battle"],
            loaded.snapshot()["land_battle"]
        );
        assert_eq!(w.snapshot()["armies"], loaded.snapshot()["armies"]);
    }
}

#[test]
fn tactical_2d_uses_paid_consumables_without_reissuing_equipment_or_history() {
    let b = opening();
    let mut w = b.create("empire_of_japan").unwrap();
    let (place, owner, _, size) = CASES[2];
    let id = "army:stores";
    w.recruit_army(id, owner, place, 1000, size).unwrap();
    w.set_army_composition(
        owner,
        id,
        ArmyComposition { infantry: 800, artillery: 200, ..Default::default() },
    )
    .unwrap();
    w.refresh_administrative_markets();
    let market = w.market_unit_at(place).unwrap().to_owned();
    let center = w.stock_center(&market, place);
    for good in MILITARY_GOODS {
        w.macro_economy.set_test_local_inventory(&center, good, 100.);
    }
    w.ledger.open_firm("firm:stores", "account:stores", 1_000_000).unwrap();
    let treasury = w.ledger.treasury_account(owner).unwrap();
    w.ledger
        .transfer("stores:fund", "account:stores", &treasury, 1_000_000, 0, "opening_cash", owner)
        .unwrap();
    let sites = w.army_sites().unwrap();
    w.procure_army_day(id, &sites).unwrap();
    let issue = &w.armies()[id].ordnance;
    let paid = issue.last_bought_milli.clone();
    assert_eq!(issue.field_stores_milli["ammunition"], paid["ammunition"]);
    assert_eq!(issue.field_stores_milli["coal"], paid["coal"]);
    assert_eq!(issue.field_stores_milli["steel"] + issue.equipment_milli["steel"], paid["steel"]);
    assert!(!issue.field_stores_milli.contains_key("small_arms"));
    w.armies.units.get_mut(id).unwrap().ordnance.field_stores_milli.clear();
    w.procure_army_day(id, &sites).unwrap();
    assert!(w.armies()[id].ordnance.field_stores_milli.is_empty());
    assert_eq!(w.armies()[id].ordnance.last_bought_milli, paid);
}

#[test]
fn battle_orders_follow_the_deployed_unit_and_live_command() {
    let b = opening();
    let mut w = b.create("british_isles_1900").unwrap();
    let (place, owner, id, _) = CASES[0];
    let enemy = CASES[2].1;
    let district = AdminId::from_pixel(id).unwrap();
    let first = "army:command_enlist";
    let second = "army:london_reserve";
    wave5::settle_opening_fronts(&mut w, owner);
    w.recruit_army(first, owner, place, 40, 25).unwrap();
    w.recruit_army(second, owner, place, 40, 25).unwrap();
    w.enlist_player_army(first).unwrap();
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let offer = ArmyBargain {
        deal: 251, mandate: ArmyMandate::Appoint, cash: 50, endorse: false, use_arrears: false,
    };
    assert_eq!(w.negotiate_army_command(first, offer).unwrap().decision,
        crate::formal_negotiation::Decision::Accepted);
    assert!(w.player_commands_army(first));
    assert!(!w.player_commands_army(second));
    territory(&mut w, "transfer", TerritorialChange::Transfer {
        regions: [district].into(), from: owner.into(), to: enemy.into(),
    });
    diplomacy(&mut w, "war", owner, enemy, DiplomaticAction::DeclareWar);
    let cell = w.armies()[first].cell;
    let goal = w.world_military_cell_at(w.place_coordinates(place).unwrap(), 1).unwrap();
    w.deploy_armies(first, None, cell, Some((goal, district))).unwrap();
    assert!(w.player_commands_land_battle());
    assert!(!w.player_directs_land_team(LandTeam::Opposing));
    let goals = |world: &InitialWorld| {
        serde_json::to_value(world.land_battle().unwrap()).unwrap()["destinations"].clone()
    };
    let initial = goals(&w);
    w.review_active_engagement(false);
    assert_eq!(goals(&w), initial);

    let commander = w.player.clone();
    w.player = w.government_cabinet(owner).unwrap().leader.clone().unwrap();
    assert!(w.player_commands_land_battle());
    let unit = w.armies()[first].organization.clone();
    w.org_registry.set_parent_control(&unit, crate::org_core::Percent::new(49).unwrap()).unwrap();
    assert!(w.player_commands_government(owner));
    assert!(!w.player_commands_land_battle());
    w.review_active_engagement(false);
    assert_ne!(goals(&w), initial);
    w.player = commander;
    assert!(w.player_commands_land_battle());
    w.finish_land_battle();
    w.deploy_armies(second, None, cell, Some((goal, district))).unwrap();
    assert!(!w.player_commands_land_battle());
}

#[test]
fn tactical_2d_conserves_personnel_and_stores_and_writes_back_once() {
    use crate::formal_bootstrap::tactical_2d::GridScale;

    let b = opening();
    for (place, owner, id, size) in CASES {
        let size = size.min(25);
        let mut w = b.create("empire_of_japan").unwrap();
        let district = AdminId::from_pixel(id).unwrap();
        let attacker = "army:attacker";
        let defender = "army:defender";
        w.recruit_army(attacker, owner, place, 113, size).unwrap();
        territory(
            &mut w,
            "secede",
            TerritorialChange::Secede {
                regions: [district].into(),
                from: owner.into(),
                founded: PoliticalOrganizationSeed {
                    id: WARLORD.into(),
                    name: "Test council".into(),
                    kind: PoliticalOrganizationKind::Warlord,
                },
            },
        );
        w.recruit_army(defender, WARLORD, place, 79, size).unwrap();
        diplomacy(&mut w, "war", owner, WARLORD, DiplomaticAction::DeclareWar);
        // Unequal, odd headcounts cannot be reconstructed from the marker ratio.
        for (army, n, morale) in [(attacker, 17, 100), (defender, 1, 18)] {
            let a = w.armies.units.get_mut(army).unwrap();
            a.morale = morale;
            let o = &mut a.ordnance;
            o.last_day = Some(w.clock.current_day());
            o.last_bought_milli = [("ammunition".into(), n), ("coal".into(), 80)].into();
            o.field_stores_milli = o.last_bought_milli.clone();
            o.ammunition_bp = 10_000;
            o.equipment_bp = 10_000;
            o.maintenance_bp = 10_000;
        }
        let cell = w.armies()[attacker].cell;
        let goal = w.world_military_cell_at(w.place_coordinates(place).unwrap(), 1).unwrap();
        super::super::battle::stage_previous_site_victories(&mut w, district, goal, owner);
        w.deploy_armies(attacker, Some(defender), cell, Some((goal, district))).unwrap();
        let pool = w.armies()[attacker].pool.clone();
        let before = w.population.resident_pool(&pool).unwrap();
        let entry = w.tactical_entry().unwrap();
        assert_eq!(entry.grid_scale(), if size == 5 { GridScale::Grid5x5 } else { GridScale::Grid25x25 });
        assert_eq!(entry.objective(), goal);
        assert_eq!(entry.force(LandTeam::Friendly).strength, 113);
        assert_eq!(entry.force(LandTeam::Opposing).strength, 79);

        let delta = entry.clone().start().resolve();
        let mut replay = entry.clone().start();
        let start = replay.position(LandTeam::Friendly);
        assert_eq!(replay.step_turn(), None);
        assert_ne!(start, replay.position(LandTeam::Friendly));
        assert_eq!(replay.resolve(), delta);
        assert_eq!(delta.controller(), Some(owner));
        let losses = delta.side(LandTeam::Opposing);
        assert!(losses.killed > 0 && losses.wounded > 0 && losses.captured > 0);
        assert_eq!(losses.ammunition_used_milli, 1);

        // A stale second side must leave the first one untouched.
        w.armies.units.get_mut(defender).unwrap().morale -= 1;
        assert!(delta.apply(&mut w).is_err());
        assert_eq!(w.armies()[attacker].strength, 113);
        w.armies.units.get_mut(defender).unwrap().morale += 1;
        assert!(delta.apply(&mut w).unwrap());
        assert!(!delta.apply(&mut w).unwrap());
        let mut dead = 0;
        for team in [LandTeam::Friendly, LandTeam::Opposing] {
            let initial = entry.force(team);
            let side = delta.side(team);
            let army = &w.armies()[initial.army_id.as_ref().unwrap()];
            assert_eq!(side.surviving + side.killed + side.wounded + side.captured, initial.strength);
            assert!((0..=initial.ammunition_milli).contains(&side.ammunition_used_milli));
            assert_eq!(army.strength, side.surviving);
            assert_eq!(army.effective_composition().total(), Some(side.surviving));
            assert_eq!(army.condition.wounded, side.wounded);
            assert_eq!(army.condition.captured, side.captured);
            let stores = &army.ordnance.field_stores_milli;
            assert_eq!(
                stores.get("ammunition").copied().unwrap_or(0) + side.ammunition_used_milli,
                initial.ammunition_milli
            );
            assert_eq!(stores["coal"] + side.supplies_used_milli["coal"], 80);
            assert!(side.supplies_used_milli["coal"] > 0);
            dead += side.killed;
        }
        assert_eq!(w.population.resident_pool(&pool), Some(before - dead));
        assert_eq!(
            w.administration().get(district).unwrap().controlling_government_org_id.as_deref(),
            Some(owner)
        );
        assert_eq!(w.land_battle_record().unwrap().control_change(), delta.control_change());
        w.validate_armies().unwrap();
        if size == 5 {
            let mut loaded = resume(&b, &w, 6300);
            assert!(!delta.apply(&mut loaded).unwrap());
            assert_eq!(loaded.snapshot()["armies"], w.snapshot()["armies"]);
            assert_eq!(loaded.population.resident_pool(&pool), Some(before - dead));
        }
    }
}

#[test]
fn warlord_army_contact_respects_peace_and_writes_cohort_losses_once() {
    let b = opening();
    let mut w = b.create("empire_of_japan").unwrap();
    let (place, owner, id, scale) = CASES[2];
    let district = AdminId::from_pixel(id).unwrap();
    w.recruit_army("army:old", owner, place, 4, scale).unwrap();
    territory(
        &mut w,
        "secede",
        TerritorialChange::Secede {
            regions: [district].into(),
            from: owner.into(),
            founded: PoliticalOrganizationSeed {
                id: WARLORD.into(),
                name: "Test council".into(),
                kind: PoliticalOrganizationKind::Warlord,
            },
        },
    );
    w.recruit_army("army:new", WARLORD, place, 40, 25).unwrap();
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    assert!(!w.land_battle_in_progress());
    diplomacy(&mut w, "war", owner, WARLORD, DiplomaticAction::DeclareWar);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    assert!(w.land_battle_in_progress());
    let mut ceasefire = resume(&b, &w, 2100);
    diplomacy(
        &mut ceasefire,
        "stop",
        owner,
        WARLORD,
        DiplomaticAction::Armistice { until_day: None },
    );
    assert!(!ceasefire.land_battle_in_progress());
    // The tactical state supplies the loss, through the normal #316 fixed step.
    let pool = w.armies()["army:old"].pool.clone();
    let before = w.population().resident_pool(&pool).unwrap();
    let contact = w.armies.active_contact().unwrap();
    assert_eq!(contact.attacker.id, "army:old");
    assert_eq!(contact.defender.as_ref().unwrap().id, "army:new");
    for unit in &mut w.land_battle_mut().unwrap().units {
        if unit.team == LandTeam::Friendly {
            unit.health = 0;
        }
    }
    w.advance_active_land_battle(1, None, Default::default())
        .unwrap();
    assert_eq!(w.armies()["army:old"].strength, 0);
    assert_eq!(w.armies()["army:old"].morale, 0);
    assert_eq!(w.armies()["army:new"].strength, 40);
    assert_eq!(w.armies()["army:old"].condition.wounded, 2);
    assert_eq!(w.population().resident_pool(&pool), Some(before - 2));
    let loaded = resume(&b, &w, 2100);
    assert_eq!(loaded.population().resident_pool(&pool), Some(before - 2));
    assert_eq!(loaded.armies()["army:old"].condition.wounded, 2);
    assert_eq!(
        loaded
            .administration()
            .get(district)
            .unwrap()
            .controlling_government_org_id
            .as_deref(),
        Some(WARLORD)
    );
    let mut old = b.create("empire_of_japan").unwrap().snapshot();
    old.as_object_mut().unwrap().remove("armies");
    assert!(b
        .restore_native(serde_json::from_value(old).unwrap())
        .unwrap()
        .armies()
        .is_empty());
}

#[test]
fn old_location_flags_are_resolved_from_the_restored_world_without_settling_another_day() {
    let b = opening();
    let mut w = b.create("empire_of_japan").unwrap();
    for (i, (place, owner, _, size)) in CASES.into_iter().enumerate() {
        w.recruit_army(&format!("army:old_{i}"), owner, place, 100, size)
            .unwrap();
    }
    // Territory can change after the last daily location flag was written.
    territory(
        &mut w,
        "home_transfer",
        TerritorialChange::Transfer {
            regions: [AdminId::from_pixel(CASES[0].2).unwrap()].into(),
            from: CASES[0].1.into(),
            to: CASES[1].1.into(),
        },
    );
    let mut old = w.snapshot();
    for (i, row) in old["armies"]["units"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .enumerate()
    {
        row.as_object_mut().unwrap().remove("condition");
        row["supply"] = json!(if i == 0 { "HomeDistrict" } else { "InField" });
    }
    let loaded = b
        .restore_native(serde_json::from_value(old).unwrap())
        .unwrap();
    assert_eq!(loaded.clock().snapshot().total_minutes, 0);
    for (id, a) in loaded.armies() {
        assert_eq!(
            a.supply,
            if id == "army:old_0" {
                ArmySupply::CutOff
            } else {
                ArmySupply::Connected
            }
        );
        assert_eq!(
            (a.strength, a.condition.wounded, a.condition.organization_bp),
            (100, 0, 10_000)
        );
    }
}

#[test]
fn researched_field_medicine_and_communications_change_service_losses_recovery_and_march() {
    let mut b = opening_for(LAND_MARCH_CASES);
    // Use the formal projects and their catalog bonuses, shortening the two
    // research periods for the three governments in this test scenario.
    let mut catalog: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../data/world_map/historical/tech_tree_1900.json"
    ))
    .unwrap();
    for tech in ["field_telegraph", "field_hospital"] {
        catalog["technologies"][tech]["research_days"] = 1.into();
    }
    for (_, owner, _, _) in CASES {
        catalog["opening"][owner]["unlocked"] = json!(["civil_telegraph"]);
        catalog["opening"][owner]["agenda"] = json!([]);
    }
    b.technology_catalog = std::sync::Arc::new(serde_json::from_value(catalog).unwrap());
    let mut basic = b.create("empire_of_japan").unwrap();
    let mut trained = b.create("empire_of_japan").unwrap();
    for (_, owner, _, _) in CASES { trained.fund_research_fixture(owner, 1000); }
    for tech in ["field_telegraph", "field_hospital"] {
        for (_, owner, _, _) in CASES {
            trained.start_research(owner, tech).unwrap();
        }
        for w in [&mut basic, &mut trained] {
            w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
                .unwrap();
        }
        for (_, owner, _, _) in CASES {
            assert_eq!(trained.technology_unlocked(owner, tech), Some(true));
        }
    }
    for (place, owner, case, size) in LAND_MARCH_CASES {
        let name = format!("army:medicine_{case}");
        let army_id = name.as_str();
        for w in [&mut basic, &mut trained] {
            w.recruit_army(army_id, owner, place, 2_000, size).unwrap();
            w.record_battle_casualties(army_id, 1_000).unwrap();
        }
        let basic_wounded = basic.armies()[army_id].condition.wounded;
        let trained_wounded = trained.armies()[army_id].condition.wounded;
        assert_eq!((basic_wounded, trained_wounded), (500, 516));
        let pool = &basic.armies()[army_id].pool;
        assert_eq!(
            trained.population().resident_pool(pool).unwrap()
                - basic.population().resident_pool(pool).unwrap(),
            16
        );

        for w in [&mut basic, &mut trained] {
            w.armies
                .units
                .get_mut(army_id)
                .unwrap()
                .condition
                .shortage_days = 19;
            w.settle_army_condition(army_id, false).unwrap();
        }
        assert!(basic.armies()[army_id].strength < trained.armies()[army_id].strength);
        let shortage_readiness = trained.armies()[army_id].combat_readiness_bp();
        let mut resumed = resume(&b, &trained, case + 3000);
        for w in [&mut basic, &mut trained, &mut resumed] {
            w.settle_army_condition(army_id, true).unwrap();
        }
        assert!(
            trained_wounded - trained.armies()[army_id].condition.wounded
                > basic_wounded - basic.armies()[army_id].condition.wounded
        );
        assert!(trained.armies()[army_id].combat_readiness_bp() > shortage_readiness);
        assert!(
            trained.armies()[army_id].condition.organization_bp
                > basic.armies()[army_id].condition.organization_bp
        );
        assert_eq!(trained.snapshot()["armies"], resumed.snapshot()["armies"]);

        // Compare actual distance on the same dry route. Grid crossings
        // depend on where the cell boundary falls along that route.
        let army = &trained.armies()[army_id];
        let home = army.cell;
        let staged = trained.land_march_point(home).unwrap().unwrap();
        let goal_from = |point: [f64; 2]| {
            (0..32).map(|step| {
                let bearing = f64::from(step) * std::f64::consts::TAU / 32.;
                [point[0] + 0.45 * bearing.sin() / point[1].to_radians().cos(),
                 point[1] + 0.45 * bearing.cos()]
            }).filter_map(|point| trained.world_military_cell_at(point, 5))
                .find(|&cell| trained.land_march_point(cell).unwrap()
                    .is_some_and(|end| ground_distance_metres(point, end) > 35_000.
                        && trained.land_march_connected(point, end).unwrap()))
        };
        let (point, goal) = if let Some(goal) = goal_from(army.point) {
            (army.point, goal)
        } else {
            let goal = goal_from(staged)
                .unwrap_or_else(|| panic!("{place}: no comparable dry march route"));
            trained.stage_army_on_land(army_id, home);
            basic.stage_army_on_land(army_id, home);
            (staged, goal)
        };
        for w in [&mut basic, &mut trained] {
            w.armies
                .units
                .get_mut(army_id)
                .unwrap()
                .condition
                .march_steps(9_900);
            w.order_army_march(owner, army_id, goal).unwrap();
            w.advance_army_day().unwrap();
        }
        assert!(ground_distance_metres(point, trained.armies()[army_id].point)
            > ground_distance_metres(point, basic.armies()[army_id].point));
    }
}

#[path = "ration_tests.rs"]
mod ration_tests;

#[path = "wave5_tests.rs"]
pub(super) mod wave5;

#[test]
fn allocation_engaged_army_uses_one_four_week_ammunition_reserve() {
    let mut w = opening().create("empire_of_japan").unwrap();
    let (place, owner, _, scale) = CASES[0];
    let (other_place, enemy, _, other_scale) = CASES[1];
    let id = "army:reserve";
    wave5::settle_opening_fronts(&mut w, owner);
    w.recruit_army(id, owner, place, 1000, scale).unwrap();
    w.set_army_composition(owner, id,
        ArmyComposition { infantry: 800, artillery: 200, ..Default::default() }).unwrap();
    w.recruit_army("army:opponent", enemy, other_place, 100, other_scale).unwrap();
    wave5::fund(&mut w, owner, 1_000_000, "reserve");
    w.refresh_administrative_markets();
    let center = w.stock_center(w.market_unit_at(place).unwrap(), place);
    for good in MILITARY_GOODS { w.macro_economy.set_test_local_inventory(&center, good, 100.); }
    let sites = w.army_sites().unwrap();
    w.procure_army_day(id, &sites).unwrap();
    diplomacy(&mut w, "reserve_war", owner, enemy, DiplomaticAction::DeclareWar);
    w.mobilize_army(owner, id).unwrap();
    let reserve = |w: &InitialWorld| w.public_store_target(owner, "", "ammunition");
    let before = reserve(&w);
    let cell = w.armies()[id].cell;
    w.deploy_armies(id, Some("army:opponent"), cell, None).unwrap();
    assert!(w.armies.engaged(id));
    let four_weeks = w.armies()[id].daily_military_demand(true)["ammunition"] * 28;
    assert!(before < four_weeks);
    assert_eq!(reserve(&w), four_weeks);
}

#[test]
fn allocation_wartime_field_sets_require_two_unsuccessful_review_cycles() {
    use crate::formal_bootstrap::{ai::REVIEW_DAYS, allocation::{AllocationChange, AllocationPhase}};
    let mut w = opening().create("empire_of_japan").unwrap();
    let (place, owner, _, scale) = CASES[0];
    let (other_place, enemy, _, other_scale) = CASES[1];
    wave5::settle_opening_fronts(&mut w, owner);
    w.recruit_army("army:field_sets", owner, place, 1000, scale).unwrap();
    w.set_army_composition(owner, "army:field_sets",
        ArmyComposition { infantry: 800, artillery: 200, ..Default::default() }).unwrap();
    w.recruit_army("army:opponent", enemy, other_place, 100, other_scale).unwrap();
    wave5::fund(&mut w, owner, 1_000_000, "field_sets");
    w.refresh_administrative_markets();
    let request = || AllocationChange::Start("machinery".into());
    assert!(w.check_allocation_request(owner, &request()).is_err());
    diplomacy(&mut w, "field_sets_war", owner, enemy, DiplomaticAction::DeclareWar);
    let stock = w.public_stores(owner, "machinery");
    assert!(w.public_store_target(owner, "", "machinery") > stock);
    let cash = w.ledger.default_account(owner).unwrap().cash;
    let slots = w.allocation_view(owner).unwrap().active;
    w.apply_player_allocation(owner, request()).unwrap();
    let serial = w.allocation_serial(owner, "machinery").unwrap();
    let first = w.clock.current_day() + 1;
    for offset in [0, 2 * REVIEW_DAYS - 1, 2 * REVIEW_DAYS] {
        let day = first + offset;
        w.clock.advance_minutes((day - w.clock.current_day()) * MINUTES_PER_DAY).unwrap();
        let offers = w.arsenal_shift_offers();
        assert!(offers.is_empty());
        w.receive_arsenal_batches(w.closing_arsenal_offers(offers)).unwrap();
        w.advance_allocations().unwrap();
        let waiting = offset < 2 * REVIEW_DAYS;
        assert_eq!(w.allocation_phase(owner, "machinery", serial),
            Some(if waiting {AllocationPhase::Waiting} else {AllocationPhase::Failed}));
        assert_eq!(w.allocation_view(owner).unwrap().active, slots + usize::from(waiting));
        assert_eq!(w.public_stores(owner, "machinery"), stock);
        assert_eq!(w.ledger.default_account(owner).unwrap().cash, cash);
    }
}

#[test]
fn allocation_steel_daily_issue_does_not_consume_replacement_equipment() {
    use crate::formal_bootstrap::allocation::{AllocationChange, Satisfaction::*};
    let mut w = opening().create("empire_of_japan").unwrap();
    let (place, owner, _, scale) = CASES[2];
    let id = "army:steel_issue";
    wave5::settle_opening_fronts(&mut w, owner);
    wave5::fund(&mut w, owner, 1_000_000, "steel_issue");
    w.recruit_army(id, owner, place, 1000, scale).unwrap();
    w.set_army_composition(owner, id,
        ArmyComposition { infantry: 800, artillery: 200, ..Default::default() }).unwrap();
    w.refresh_administrative_markets();
    let center = w.stock_center(w.market_unit_at(place).unwrap(), place);
    for good in MILITARY_GOODS { w.macro_economy.set_test_local_inventory(&center, good, 100.); }
    let sites = w.army_sites().unwrap();
    assert_eq!(w.armies()[id].daily_military_demand(false)["steel"], 10);
    assert_eq!(w.armies()[id].equipment_targets()["steel"], 6000);
    let mut prior = 0;
    // Lowering the target does not confiscate equipment already issued.
    for (target, daily, held) in [(Low,2,1500),(Medium,5,3000),(High,7,4500),(Full,10,6000),(Low,2,6000)] {
        w.apply_player_allocation(id, AllocationChange::Target("steel".into(),Some(target))).unwrap();
        for _ in 0..2 {
            w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
            let stock = w.macro_economy.local[&center].goods["steel"].inventory;
            let cash = w.ledger.default_account(owner).unwrap().cash;
            w.procure_army_day(id,&sites).unwrap();
            w.procure_army_day(id,&sites).unwrap();
            let issue = &w.armies()[id].ordnance;
            let bill = daily + held - prior;
            assert_eq!(issue.last_demand_milli["steel"], bill);
            assert_eq!(issue.last_bought_milli["steel"], bill);
            assert_eq!(issue.field_stores_milli["steel"], daily);
            assert_eq!(issue.equipment_milli["steel"], held);
            assert_eq!(i64::from(issue.maintenance_bp), daily*1000);
            let left = w.macro_economy.local[&center].goods["steel"].inventory;
            assert_eq!(((stock-left)*1000.).round() as i64, bill);
            assert_eq!(cash - w.ledger.default_account(owner).unwrap().cash, issue.last_spending);
            prior = held;
        }
    }
}

#[test]
fn military_market_procurement_and_demobilization_over_60_days() {
    let b = opening();
    let mut w = b.create("empire_of_japan").unwrap();
    let (place, owner, _, scale) = CASES[2];
    let (other_place, enemy, _, other_scale) = CASES[1];
    let id = "army:market";
    wave5::settle_opening_fronts(&mut w, owner);
    wave5::fund(&mut w, owner, 100_000_000, "market");
    let treasury = w.ledger.treasury_account(owner).unwrap();
    let population = |w: &InitialWorld| w.population.resident_pools().map(|(_, n)| n).sum::<u64>();
    let residents = population(&w);
    let cash = w.ledger.base_money() as i128;
    let pool = w.army_recruitment_site(place).unwrap().1.to_owned();
    let civilians = wave5::civilian_adults(&w, &pool);
    w.recruit_army(id, owner, place, 1000, scale).unwrap();
    w.set_army_composition(
        owner, id, ArmyComposition { infantry: 800, artillery: 200, ..Default::default() },
    ).unwrap();
    assert_eq!(wave5::civilian_adults(&w, &pool), civilians - 1000);
    diplomacy(&mut w, "market_war", owner, enemy, DiplomaticAction::DeclareWar);
    w.mobilize_army(owner, id).unwrap();
    w.refresh_administrative_markets();
    let unit = w.market_unit_at(place).unwrap().to_owned();
    let center = w.stock_center(&unit, place);
    let seller = w.macro_economy.markets()[&unit].id.clone();
    let receipts = format!("account:market_receipts:{seller}");
    // A single opening stock, shared with civilian and industrial demand.
    for good in MILITARY_GOODS {
        let stock = if matches!(good, "ammunition" | "small_arms") { 100. } else { 100_000. };
        w.macro_economy.set_test_local_inventory(&center, good, stock);
    }
    let mut spending = [0i64; 2];
    let mut volume = [0i64; 2];
    let mut stores = [0i64; 2];
    let mut ammo_rate = 0.0;
    let mut ammo_sold = 0;
    let mut equipment = BTreeMap::new();
    let hold = w.ledger.default_account(owner).unwrap().available - 20;
    w.ledger.reserve("market:hold", &treasury, hold).unwrap();
    for day in 1..=60 {
        // Run the formal market and army boundaries in isolation: no demographic
        // events, autonomous orders or currency issuance in this closed cohort.
        let phase = usize::from(day > 30);
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        assert_eq!(w.clock.current_day(), day);
        w.transport.advance(w.clock.snapshot().total_minutes);
        if !w.administrative_markets_cached() {
            w.refresh_administrative_markets();
        }
        let mut managed = w.population.named_counts().clone();
        managed.retain(|unit, _| w.population.totals().contains_key(unit));
        w.macro_economy.begin_settlement(
            w.clock, w.population.totals(), &managed, &mut w.transport, &mut w.ledger,
        ).unwrap();
        let local = w.local_economic_inputs(&managed);
        // This is a live bootstrap, not a standalone price fixture. Settle
        // resident wallets through the same ledger used by the world step.
        w.macro_economy.finish_resident_settlement(w.clock, &local, &mut w.ledger).unwrap();
        w.macro_economy.close_trade_day(w.clock.current_day());
        // A trailing market rate decays after peace. Only a new paid lot can raise it.
        ammo_rate = (ammo_rate * 6. + ammo_sold as f64 / 1000.) / 7.;
        if ammo_rate < 0.001 { ammo_rate = 0.; }
        let node = &w.macro_economy.local[&center];
        assert!((node.paid_order_rate("ammunition") - ammo_rate).abs() < 1e-10);
        assert_eq!(node.receipts_due, 0);
        if day == 1 {
            // A displayed 100 costs 100.49. Buying 200 milli would overdraw by 1.
            w.macro_economy.local.get_mut(&center).unwrap().goods
                .get_mut("ammunition").unwrap().set_price(100.49);
        }
        let inventory = |w: &InitialWorld| MILITARY_GOODS.map(|good| {
            w.macro_economy.local_good(&center, good).unwrap().inventory
        });
        let before = inventory(&w);
        let buyer = w.ledger.default_account(owner).unwrap().cash;
        let seller_cash = w.ledger.market_cash(&seller);
        w.advance_army_day().unwrap();
        let sites = w.army_sites().unwrap();
        w.procure_army_day(id, &sites).unwrap();
        let issue = &w.armies()[id].ordnance;
        assert_eq!(issue.last_day, Some(day));
        assert_eq!(issue.mobilized, day <= 30);
        let paid = buyer - w.ledger.default_account(owner).unwrap().cash;
        assert_eq!(paid, w.ledger.market_cash(&seller) - seller_cash);
        assert_eq!(paid, w.macro_economy.local[&center].receipts_due);
        assert_eq!(paid, issue.last_spending);
        assert_eq!(paid, w.war_exhaustion(owner).unwrap().daily_spending);
        let mut invoices = 0;
        for ((good, start), end) in MILITARY_GOODS.into_iter().zip(before).zip(inventory(&w)) {
            let sold = ((start - end) * 1000.).round() as i64;
            let delivered = issue.field_stores_milli.get(good).copied().unwrap_or(0);
            let durable = issue.equipment_milli.get(good).copied().unwrap_or(0);
            assert_eq!(sold, issue.last_bought_milli.get(good).copied().unwrap_or(0));
            assert_eq!(sold, delivered + durable - equipment.get(good).copied().unwrap_or(0));
            let reference = format!("ordnance:{id}:{day}:{center}:{good}");
            let receipt = w.ledger.posted_amount(&reference, &treasury, &receipts, "purchase", id);
            assert_eq!(receipt.is_some(), sold > 0);
            invoices += receipt.unwrap_or(0);
            volume[phase] += sold;
        }
        // Still reconcile every industrial invoice above. The only other
        // debit now allowed is a separately posted and itemised staple issue.
        if let Some(rations) = &issue.rations {
            for lot in &rations.lots {
                assert_eq!(lot.center, center);
                let receipt = w.ledger.posted_amount(&lot.key(id, day), &treasury, &receipts,
                    "purchase", &rations.reference(id, lot)).unwrap();
                assert_eq!(receipt, lot.paid);
                invoices += receipt;
            }
        }
        assert_eq!(paid, invoices);
        equipment = issue.equipment_milli.clone();
        ammo_sold = issue.last_bought_milli.get("ammunition").copied().unwrap_or(0);
        spending[phase] += paid;
        stores[phase] = issue.field_stores_milli.values().sum();
        if day <= 30 {
            assert!(paid > 0 && ammo_sold > 0);
            assert_eq!(issue.field_stores_milli["ammunition"], ammo_sold);
            assert!(issue.last_demand_milli.values().all(|&n| n > 0));
        } else {
            assert!(issue.last_demand_milli.is_empty() && issue.last_bought_milli.is_empty());
            assert!(issue.field_stores_milli.is_empty());
            assert_eq!(paid, 0);
            assert_eq!(wave5::civilian_adults(&w, &pool), civilians);
        }
        if day == 1 {
            assert_eq!((paid, ammo_sold), (20, 199));
            w.ledger.release("market:hold", hold).unwrap();
        } else if day == 30 {
            assert_eq!(equipment, w.armies()[id].equipment_targets());
            let coal = issue.field_stores_milli["coal"];
            let cell = w.armies()[id].cell;
            w.recruit_army("army:contact", enemy, other_place, 100, other_scale).unwrap();
            w.deploy_armies(id, Some("army:contact"), cell, None).unwrap();
            let entry = w.tactical_entry().unwrap();
            assert_eq!(entry.force(LandTeam::Friendly).ammunition_milli, ammo_sold);
            assert_eq!(entry.force(LandTeam::Friendly).supplies_milli["coal"], coal);
            // Resolve the paid issue, then cease fire before committing casualties.
            let delta = entry.start().resolve();
            let used = delta.side(LandTeam::Friendly);
            assert!((1..=ammo_sold).contains(&used.ammunition_used_milli));
            assert!((1..=coal).contains(&used.supplies_used_milli["coal"]));
            diplomacy(&mut w, "market_stop", owner, enemy, DiplomaticAction::Armistice { until_day: None });
            diplomacy(&mut w, "market_peace", owner, enemy, DiplomaticAction::MakePeace { cede: BTreeSet::new() });
            w.procure_army_day(id, &sites).unwrap();
            let army = &w.armies()[id];
            assert_eq!((army.strength, army.ordnance.demobilized), (0, 1000));
            assert_eq!(wave5::civilian_adults(&w, &pool), civilians);
            assert_eq!(w.service.assigned_cohorts(&pool, &ServiceTarget::Strategic(id.into())).count(), 0);
            assert!(army.ordnance.last_demand_milli.is_empty());
            assert!(army.ordnance.field_stores_milli.is_empty());
            assert_eq!(army.ordnance.last_spending, paid);
            assert_eq!(buyer - w.ledger.default_account(owner).unwrap().cash, paid);
            assert_eq!(w.military_depot(owner).unwrap(), &equipment);
            equipment.clear();
        }
        assert_eq!(w.ledger.cash_conservation(), (cash, cash));
        assert_eq!(population(&w), residents);
    }
    assert!(spending[0] > 0 && volume[0] > 0 && stores[0] > 0);
    assert_eq!((spending[1], volume[1], stores[1]), (0, 0, 0));
    println!("spending={spending:?} volume={volume:?} stores={stores:?} cash={cash} population={residents}");
}

#[test]
fn staff_real_stocks_change_one_day_cover_but_never_credit_a_field_issue() {
    use crate::formal_livelihood::STAPLES;
    let mut w = opening().create("empire_of_japan").unwrap();
    let (place, owner, _, size) = CASES[2];
    let id = "army:food_cover";
    w.recruit_army(id, owner, place, 1000, size).unwrap();
    w.refresh_administrative_markets();
    let cold = w.staff_readings(id, std::iter::empty()).unwrap();
    let sites = w.army_sites().unwrap();
    assert_eq!(w.staff_readings(id, std::iter::empty()).unwrap(), cold);
    let sources = sites.procurement_sources(&w, &w.armies()[id]);
    assert!(!sources.is_empty());
    for (_, center, _) in &sources {
        for good in STAPLES {
            if w.macro_economy.local_good(center, good).is_some() {
                w.macro_economy.set_test_local_inventory(center, good, 0.);
            }
        }
    }
    let center = &sources[0].1;
    let target = w.staple_weight_target() as f64;
    for (stock, expected) in [(target * 2., 10_000), (target / 4., 2500), (0., 0)] {
        w.macro_economy.set_test_local_inventory(center, "potatoes", stock);
        let revision = w.macro_economy.stock_revision();
        let before = w.ledger.default_account(owner).map(|a| a.available);
        let facts = w.staff_readings(id, std::iter::empty()).unwrap();
        assert_eq!(facts.reachable_food_bp, Some(expected));
        assert_eq!(facts.field_rations_bp, None);
        assert_eq!(w.ledger.default_account(owner).map(|a| a.available), before);
        assert_eq!(w.macro_economy.stock_revision(), revision);
        assert!(w.armies()[id].ordnance.field_stores_milli.is_empty());
    }
    w.macro_economy.set_test_local_inventory(center, "potatoes", target * 2.);
    w.armies.units.get_mut(id).unwrap().supply = ArmySupply::CutOff;
    assert_eq!(w.staff_readings(id, std::iter::empty()).unwrap().reachable_food_bp, Some(0));
}

#[test]
fn staff_fort_is_local_to_the_defender_and_does_not_grant_phantom_cover() {
    let mut w = opening().create("empire_of_japan").unwrap();
    let (place, owner, id, scale) = CASES[2];
    let point = w.place_coordinates(place).unwrap();
    let district = AdminId::from_pixel(id).unwrap();
    let objective = w.world_military_cell_at(point, 1).unwrap();
    let attacker = "army:earlier";
    let defender = "army:later";
    w.recruit_army(attacker, owner, place, 113, scale).unwrap();
    territory(&mut w, "secede", TerritorialChange::Secede {
        regions: [district].into(),
        from: owner.into(),
        founded: PoliticalOrganizationSeed {
            id: WARLORD.into(),
            name: "Test council".into(),
            kind: PoliticalOrganizationKind::Warlord,
        },
    });
    w.recruit_army(defender, WARLORD, place, 79, scale).unwrap();
    diplomacy(&mut w, "war", owner, WARLORD, DiplomaticAction::DeclareWar);
    let cell = w.armies()[attacker].cell;
    w.deploy_armies(attacker, Some(defender), cell, Some((objective, district))).unwrap();
    // On the source-only opening, the place register supplies the district.
    let at = |id| w.staff_readings(id, [(place, point)].into_iter()).unwrap();
    assert_eq!(at(attacker).friendly_fort, Some(false));
    assert!(!at(attacker).defending_objective);
    let held = at(defender);
    assert!(held.defending_objective);
    assert!(held.fort_on_tile);
    assert_eq!(held.friendly_fort, Some(true));
    assert_eq!(held.cover_reduction_bp, Some(0));
    let other = objective.same_band_neighbors().into_iter().flatten().next().unwrap();
    let away = [(place, other.interior_point().unwrap())];
    assert_eq!(w.staff_readings(defender, away.into_iter()).unwrap().friendly_fort, Some(false));
    let none = w.staff_readings(defender, std::iter::empty()).unwrap();
    assert!(!none.fort_on_tile);
    assert_eq!(none.friendly_fort, Some(false));
    assert_eq!(w.armies()[w.staff_force(LandTeam::Friendly).unwrap()].strength, 113);
    assert_eq!(w.armies()[w.staff_force(LandTeam::Opposing).unwrap()].strength, 79);
    assert_ne!(w.land_battle().unwrap().report(LandTeam::Friendly).operational, 113);
}

#[test]
fn p75_registered_roster_is_the_only_strategic_source_for_parcel_damage() {
    use crate::battlefield_terrain::{BattlefieldTerrain, BattleWorldSite, BuildingState, CityParcelId};
    use crate::land_battle::LandBattleControls;

    let b = opening();
    let members = 5;
    let attacker = "army:source";
    let defender = "army:witness";
    let mut base = b.create("empire_of_japan").unwrap();
    // Use the actual recruitment/specialist cap, not a manually planted
    // composition on a tactical marker. The opening census varies by scope.
    let (place, owner, district_id, _) = CASES.into_iter().find(|(place, _, _, _)| {
        base.army_recruitment_site(place)
            .and_then(|(_, pool)| base.population.service_skills(pool, base.clock))
            .is_some_and(|skills| skills.maximum(members, 0) == members)
    }).expect("fixture must include a pool permitting a homogeneous specialist formation");
    let district = AdminId::from_pixel(district_id).unwrap();
    base.recruit_army(attacker, owner, place, members, 5).unwrap();
    base.refresh_administrative_markets();
    let center = base.stock_center(base.market_unit_at(place).unwrap(), place);
    for good in MILITARY_GOODS {
        base.macro_economy.set_test_local_inventory(&center, good, 100.);
    }
    wave5::fund(&mut base, owner, 1_000_000, "source");
    let cell = base.armies()[attacker].cell;
    let region = cell.region();
    let [x, z] = region.local_at(cell.interior_point().unwrap()).unwrap();
    let parcel = CityParcelId { city_id: place.into(), parcel_id: [34, -6] };
    let key = parcel.clone();
    let terrain = BattlefieldTerrain::from_game_parcels(50_000, vec![Default::default(); 4]).unwrap()
        .with_world_sites(move |point| BattleWorldSite {
            admin_id: (MilitaryCell::at_with_topology(point, 5, cell.topology()) == Some(cell)).then_some(district),
            building_parcel: region.local_at(point).filter(|[px, pz]| {
                (px - x).abs() < 10. && (1. ..10.).contains(&(pz - z))
            }).map(|_| key.clone()),
        });

    for (count, supplied, expected) in [(1, true, false), (members, false, false), (members, true, true)] {
        let mut w = b.restore_native(serde_json::from_value(base.snapshot()).unwrap()).unwrap();
        w.set_army_composition(owner, attacker, ArmyComposition {
            infantry: members - count, artillery: count, ..Default::default()
        }).unwrap();
        if supplied {
            let sites = w.army_sites().unwrap();
            w.procure_army_day(attacker, &sites).unwrap();
            let a = &w.armies()[attacker];
            assert!(a.ordnance.last_spending > 0);
            assert_eq!(a.equipment_coverage(), 10_000);
            assert!(a.ordnance.field_stores_milli["ammunition"] > 0);
            assert!(!a.deploys_artillery(w.clock.current_day() + 1));
        }
        territory(&mut w, "secede", TerritorialChange::Secede {
            regions: [district].into(), from: owner.into(),
            founded: PoliticalOrganizationSeed {
                id: WARLORD.into(), name: "Test council".into(), kind: PoliticalOrganizationKind::Warlord,
            },
        });
        w.recruit_army(defender, WARLORD, place, 50, 5).unwrap();
        diplomacy(&mut w, "war", owner, WARLORD, DiplomaticAction::DeclareWar);
        w.deploy_armies(attacker, Some(defender), cell, Some((cell, district))).unwrap();
        let roster = &w.land_battle().unwrap().units;
        assert!(roster.iter().any(|u| u.team == LandTeam::Friendly && u.health > 0));
        assert!(roster.iter().any(|u| u.team == LandTeam::Friendly && u.health == 0));
        for unit in roster {
            assert_eq!(unit.artillery, expected && unit.team == LandTeam::Friendly && unit.health > 0);
        }
        let mut loaded = resume(&b, &w, 7510);
        assert_eq!(loaded.snapshot()["land_battle"], w.snapshot()["land_battle"]);
        if count != members {
            let mut bad = w.snapshot();
            bad["land_battle"]["battle"]["units"][0]["artillery"] = true.into();
            assert!(b.restore_native(serde_json::from_value(bad).unwrap()).is_err());
        }
        let simulate = |world: &mut InitialWorld| {
            let battle = world.land_battle_mut().unwrap();
            battle.units[0].position = [x, z];
            let other = battle.units.iter_mut().find(|u| u.team == LandTeam::Opposing).unwrap();
            other.position = [x, z + 8.];
            other.ammo = 0;
            world.advance_active_land_battle(1, Some((region, &terrain)), LandBattleControls {
                manual: true, fire_once: true, ..Default::default()
            }).unwrap();
            assert!(world.land_battle().unwrap().report(LandTeam::Friendly).hits > 0);
            world.city_parcel_battle_event(&parcel).map(|event| event.building)
        };
        assert_eq!(simulate(&mut loaded), expected.then_some(BuildingState::Damaged));
        if expected {
            let mut legacy = w.snapshot();
            for unit in legacy["land_battle"]["battle"]["units"].as_array_mut().unwrap() {
                unit.as_object_mut().unwrap().remove("artillery");
            }
            let mut prior = b.restore_native(serde_json::from_value(legacy).unwrap()).unwrap();
            assert_eq!(simulate(&mut prior), None, "do not backfill unknown attribution on load");
        }
    }
}

#[test]
fn military_wiring_uses_stable_org_and_reports_only_posted_tactical_loss() {
    let b = opening();
    let mut w = b.create("british_isles_1900").unwrap();
    let (place, government, _, size) = CASES[0];
    let id = "army:p75_notice";
    w.recruit_army(id, government, place, 200, size).unwrap();
    let unit = w.armies()[id].organization.clone();
    assert_eq!(unit.as_str(), id);
    assert_eq!(w.armies()[id].government, government);
    assert_eq!(w.military_organization(&unit).unwrap().kind(), crate::org_core::Kind::MilitaryUnit);
    assert_eq!(w.recent_tactical_losses().count(), 0);
    assert!(w.record_tactical_losses(id, 201, 0).is_err());
    assert_eq!(w.recent_tactical_losses().count(), 0);
    w.record_tactical_losses(id, 20, 5).unwrap();
    let event = w.recent_tactical_losses().next().unwrap();
    assert_eq!(event.unit, unit);
    assert_eq!(event.initial_strength, 200);
    assert_eq!(event.killed + event.wounded, 20);
    assert_eq!(event.captured, 5);
    assert_eq!(w.armies()[id].strength, 175);
    let restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.armies()[id].organization, unit);
    assert!(restored.military_organization(&unit).is_some());
    assert_eq!(restored.recent_tactical_losses().count(), 0);
}

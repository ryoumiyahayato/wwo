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
        257,
        50,
    ),
    ("place:tokyo", "organization:gov_empire_of_japan", 516, 25),
    (
        "place:new_york",
        "organization:gov_united_states_1900",
        810,
        5,
    ),
];
const WARLORD: &str = "organization:gov_army_test";

fn opening() -> WorldBootstrap {
    let mut b = WorldBootstrap::load().unwrap();
    let mut regions = Vec::new();
    let mut rows = Vec::new();
    let mut places = BTreeMap::new();
    // Source-only checkouts have no released world.json. Bind the real opening
    // settlements and their real census pools through the formal region decoder.
    for (place, owner, id, _) in CASES {
        for number in [id, id + 1] {
            let name = format!("district_{number}");
            regions.push(json!({"id": name, "admin_id": number, "level": 2}));
            rows.push(json!({"region_id": name, "admin_id": number, "state": {
                "controlling_government_org_id": owner, "occupation": "unoccupied"
            }}));
        }
        places.insert(place, id);
    }
    b.administrative_opening = AdministrativeOpening::decode(
        &serde_json::to_vec(&json!({
            "admin": regions, "admin_state": rows, "administrative_places": places,
        }))
        .unwrap(),
    )
    .unwrap()
    .into();
    b
}

fn territory(w: &mut InitialWorld, id: &str, change: TerritorialChange) {
    w.apply_territorial_order(TerritorialOrder {
        id: id.into(),
        change,
        occupation: Occupation::Occupied,
    })
    .unwrap();
}

fn diplomacy(
    w: &mut InitialWorld,
    id: &str,
    issuer: &str,
    counterparty: &str,
    decision: DiplomaticAction,
) {
    w.apply_diplomatic_order(DiplomaticOrder {
        id: id.into(),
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
fn actual_army_procurement_records_paid_replenishment_once_across_native_resume() {
    let b = opening();
    let mut w = b.create("british_isles_1900").unwrap();
    let owner = "organization:gov_british_isles_1900";
    let army = "army:paid_supply_feedback";
    // Move existing private opening cash to this test command's treasury. No
    // currency, goods, recipe demand or sealed government stores are created.
    let donor = w.ledger.default_account(&w.player).unwrap();
    let cash = (donor.available / 2).min(10_000);
    let from = donor.account_id.to_owned();
    assert!(cash > 0);
    let treasury = w.ledger.treasury_account(owner).unwrap();
    w.ledger.transfer("paid-supply:opening-budget", &from, &treasury, cash, 0,
        "opening_cash", owner).unwrap();
    w.recruit_army(army, owner, "place:london", 40, 50).unwrap();
    w.refresh_administrative_markets();
    let before = w.ledger.default_account(owner).unwrap().cash;
    w.advance_army_day().unwrap();
    let ordnance = &w.armies()[army].ordnance;
    assert!(ordnance.last_spending > 0);
    assert!(ordnance.last_bought_milli.get("small_arms").copied().unwrap_or(0) > 0);
    assert_eq!(before - w.ledger.default_account(owner).unwrap().cash, ordnance.last_spending);
    for (good, &milli) in &ordnance.last_bought_milli {
        let recorded: f64 = w.macro_economy.local.keys()
            .map(|center| w.macro_economy.paid_replenishment_order_at(center, good)).sum();
        assert!((recorded - milli as f64 / 1000.).abs() < 1e-9, "{good}");
    }
    let saved = w.snapshot();
    let mut resumed = b.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    for active in [&mut w, &mut resumed] {
        active.advance_army_day().unwrap();
        assert_eq!(active.ledger.snapshot(), saved["ledger"], "the same daily issue cannot pay twice");
        assert_eq!(serde_json::to_value(&active.macro_economy.local).unwrap(), saved["local_markets"],
            "a resumed issue does not duplicate stock withdrawals or the paid quantity");
        let (cash, budget) = active.ledger.cash_conservation();
        assert_eq!(cash, budget);
    }
}

#[test]
fn generated_reserve_board_restores_and_invalidates_on_release() {
    use super::super::{enterprise_construction, CityParcel};
    use crate::battlefield_terrain::BuildingState;
    let mut b = opening();
    let _plan = enterprise_construction::tests::london_plan(&mut b, "army-board");
    let mut w = b.create("british_isles_1900").unwrap();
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
    let region = MilitaryCell::at(point, 50).unwrap();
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
    let cell = MilitaryCell::at(point, 5).unwrap();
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
fn march_crosses_clipped_bands_and_date_line_one_cell_per_day() {
    for (start, end) in [([179.93, 2.], [-179.93, 2.]), ([5.93, 2.], [6.07, 2.])] {
        let goal = MilitaryCell::at(end, 5).unwrap();
        let mut army = StrategicArmy {
            organization: String::new(),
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
fn three_continents_recruit_march_and_resume_occupation_on_the_host_clock() {
    let b = opening();
    for (i, (place, owner, id, scale)) in CASES.into_iter().enumerate() {
        let mut w = b.create("empire_of_japan").unwrap();
        let enemy = CASES[(i + 1) % CASES.len()].1;
        let district = AdminId::from_pixel(id).unwrap();
        let home = MilitaryCell::at(w.place_coordinates(place).unwrap(), scale).unwrap();
        let away = home
            .same_band_neighbors()
            .into_iter()
            .flatten()
            .next()
            .unwrap();
        let army = "army:first";
        assert!(w.recruit_army(army, enemy, place, 13, scale).is_err());
        assert!(w.recruit_army(army, owner, place, u64::MAX, scale).is_err());
        w.recruit_army(army, owner, place, 13, scale)
            .unwrap_or_else(|e| panic!("{place}: {e}"));
        let pool = w.armies()[army].pool.clone();
        let population = w.population().resident_pool(&pool);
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
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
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
        w.advance_migrated_domains(MINUTES_PER_DAY + 42, &BTreeMap::new())
            .unwrap();
        assert_eq!(w.clock().snapshot().total_minutes, 2 * MINUTES_PER_DAY);
        assert!(w.land_battle_in_progress());
        let mut loaded = resume(&b, &w, id);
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
    let contact = w.armies.contact.as_ref().unwrap();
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
    let mut b = opening();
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
    for tech in ["field_telegraph", "field_hospital"] {
        for (_, owner, _, _) in CASES {
            trained.switch_research(owner, tech).unwrap();
        }
        for w in [&mut basic, &mut trained] {
            w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
                .unwrap();
        }
        for (_, owner, _, _) in CASES {
            assert_eq!(trained.technology_unlocked(owner, tech), Some(true));
        }
    }
    for (place, owner, case, size) in CASES {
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

        // An already accumulated fraction of a cell crosses its boundary
        // only with the researched communications increment on today's order.
        let point = trained.armies()[army_id].point;
        let goal = MilitaryCell::at([point[0], point[1] + 1.5], 5).unwrap();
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
        assert_ne!(basic.armies()[army_id].cell, trained.armies()[army_id].cell);
    }
}

#[path = "wave5_tests.rs"]
mod wave5;

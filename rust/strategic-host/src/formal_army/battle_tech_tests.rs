use super::*;
use crate::{
    administrative::AdministrativeOpening,
    formal_bootstrap::WorldBootstrap,
    formal_clock::MINUTES_PER_DAY,
    formal_save::{read_native_slot, write_native_slot},
};
use serde_json::json;

// Lisbon, Seoul and Mexico City use registered opening governments with no
// opening military bonuses. Alternate the attacking team to check both sides.
const CASES: [(&str, [f64; 2], LandTeam); 3] = [
    (
        "organization:gov_kingdom_of_portugal",
        [-9.14, 38.72],
        LandTeam::Friendly,
    ),
    (
        "organization:gov_korean_empire",
        [126.98, 37.56],
        LandTeam::Opposing,
    ),
    (
        "organization:gov_mexican_republic",
        [-99.13, 19.43],
        LandTeam::Friendly,
    ),
];
const DEFENDER: &str = "organization:gov_kingdom_of_denmark";
const PROJECTS: [&str; 5] = [
    "ironworks",
    "field_telegraph",
    "observation_balloon",
    "field_hospital",
    "steel_helmet",
];

fn bootstrap() -> WorldBootstrap {
    let mut bootstrap = WorldBootstrap::load().unwrap();
    let mut regions = Vec::new();
    let mut rows = Vec::new();
    for (i, (owner, _, _)) in CASES.into_iter().enumerate() {
        for (district, controller) in [(2 * i + 1, owner), (2 * i + 2, DEFENDER)] {
            let name = format!("district_{district}");
            regions.push(json!({ "id": name, "admin_id": district }));
            rows.push(json!({ "region_id": name, "admin_id": district, "state": {
                "controlling_government_org_id": controller, "occupation": "unoccupied"
            }}));
        }
    }
    bootstrap.set_test_administration(AdministrativeOpening::decode(
        &serde_json::to_vec(&json!({ "admin": regions, "admin_state": rows })).unwrap(),
    )
    .unwrap());
    // Run five daily research settlements instead of simulating up to 1915.
    // The catalog's requirements and modifier magnitudes remain in effect.
    let mut catalog: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../data/world_map/historical/tech_tree_1900.json"
    ))
    .unwrap();
    for project in PROJECTS {
        catalog["technologies"][project]["research_days"] = 1.into();
    }
    catalog["technologies"]["steel_helmet"]["available_from"] = 1900.into();
    // The expanded historical openings already know some projects. Give both
    // comparison worlds the same civil prerequisites, before military research.
    for (owner, _, _) in CASES {
        catalog["opening"][owner]["unlocked"] = json!(["civil_telegraph"]);
        catalog["opening"][owner]["agenda"] = json!([]);
    }
    catalog["opening"][DEFENDER]["unlocked"] = json!(["civil_telegraph", "ironworks"]);
    catalog["opening"][DEFENDER]["agenda"] = json!([]);
    bootstrap.technology_catalog = std::sync::Arc::new(serde_json::from_value(catalog).unwrap());
    bootstrap
}

fn equal_duel(
    world: &mut InitialWorld,
    case: usize,
    resume: Option<&WorldBootstrap>,
) -> (LandBattleOutcome, usize, usize) {
    let (government, location, team) = CASES[case];
    let objective = MilitaryCell::at(location, 1).unwrap();
    let region = objective.region();
    let center = objective.center_lon_lat();
    let [x, z] = region.local_at(center).unwrap();
    let district = AdminId::from_pixel((case as u16 + 1) * 2).unwrap();
    let terrain = BattlefieldTerrain::from_game_parcels(50_000, vec![Default::default(); 4])
        .unwrap()
        .with_world_sites(move |point| BattleWorldSite {
            admin_id: (MilitaryCell::at(point, 1) == Some(objective)).then_some(district),
            building_parcel: None,
        });
    let mut battle = LandBattle::new([x, z]);
    for unit in &mut battle.units {
        unit.health = 0;
    }
    for side in [LandTeam::Friendly, LandTeam::Opposing] {
        let unit = battle.units.iter_mut().find(|u| u.team == side).unwrap();
        unit.health = 100;
        unit.position = [
            x,
            if side == LandTeam::Friendly {
                z - 4.
            } else {
                z + 4.
            },
        ];
    }
    world
        .start_land_engagement(region, center, team, government, &terrain, battle)
        .unwrap();
    let board = Some((region, &terrain));
    world
        .advance_active_land_battle(32, board, Default::default())
        .unwrap();
    let mut reloaded = resume.map(|bootstrap| {
        let path = std::env::temp_dir().join(format!(
            "wwo-battle-tech-{}-{case}.json",
            std::process::id()
        ));
        write_native_slot(&path, world).unwrap();
        let loaded = read_native_slot(&path, bootstrap);
        std::fs::remove_file(path).unwrap();
        loaded.unwrap()
    });
    world
        .advance_active_land_battle(160, board, Default::default())
        .unwrap();
    if let Some(loaded) = &mut reloaded {
        loaded
            .advance_active_land_battle(160, board, Default::default())
            .unwrap();
        assert_eq!(
            serde_json::to_value(world.land_battle_record()).unwrap(),
            serde_json::to_value(loaded.land_battle_record()).unwrap()
        );
    }
    let battle = world.land_battle().unwrap();
    (
        battle.outcome.unwrap(),
        battle.report(LandTeam::Friendly).operational,
        battle.report(LandTeam::Opposing).operational,
    )
}

#[test]
fn three_continents_completed_military_research_changes_equal_battle_and_resumes() {
    let bootstrap = bootstrap();
    let mut trained = bootstrap.create("empire_of_japan").unwrap();
    for (owner, _, _) in CASES { trained.fund_research_fixture(owner, 1000); }
    for project in PROJECTS {
        for (owner, _, _) in CASES {
            assert_eq!(trained.technology_unlocked(owner, project), Some(false));
            trained.start_research(owner, project).unwrap();
        }
        trained
            .advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
        for (owner, _, _) in CASES {
            assert_eq!(trained.technology_unlocked(owner, project), Some(true));
        }
    }
    // Compare on the same world date. Keep the civil prerequisite in both saves.
    let mut control = trained.snapshot();
    for (owner, _, _) in CASES {
        let research = &mut control["technology"][owner];
        research["active"] = serde_json::Value::Null;
        for project in &PROJECTS[1..] {
            assert!(research["completed"]
                .as_object_mut()
                .unwrap()
                .remove(*project)
                .is_some());
        }
    }
    // This deliberately edits research history. Its breakthrough journal must
    // also be re-seeded as a pre-crisis save; keeping deleted discoveries would
    // correctly fail native consistency checks.
    control.as_object_mut().unwrap().remove("dynamic_crises");
    let mut control = bootstrap
        .restore_native(serde_json::from_value(control).unwrap())
        .unwrap();
    for (i, (owner, _, team)) in CASES.into_iter().enumerate() {
        for (target, bonus) in [
            (Modifier::MilitaryCommunications, 150),
            (Modifier::MilitaryObservation, 90),
            (Modifier::MilitaryMedicalSupport, 160),
            (Modifier::MilitaryProtection, 115),
        ] {
            assert_eq!(
                control.technology_modifier_basis_points(owner, target),
                Some(0)
            );
            assert_eq!(
                trained.technology_modifier_basis_points(owner, target),
                Some(bonus)
            );
        }
        assert_eq!(
            equal_duel(&mut control, i, None),
            (LandBattleOutcome::Draw, 0, 0)
        );
        let result = equal_duel(&mut trained, i, Some(&bootstrap));
        match team {
            LandTeam::Friendly => assert_eq!(result, (LandBattleOutcome::FriendlyVictory, 1, 0)),
            LandTeam::Opposing => assert_eq!(result, (LandBattleOutcome::OpposingVictory, 0, 1)),
        }
    }
}

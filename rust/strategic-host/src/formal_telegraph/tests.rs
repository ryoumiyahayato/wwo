use super::*;
use crate::{
    administrative::AdminStateTable,
    battlefield_terrain::{BattleWorldSite, BattlefieldTerrain},
    formal_bootstrap::{
        bulk_trade::tests::three_continent_bootstrap,
        finance::credit_stress,
        organization_diplomacy::{Conflict, DiplomaticAction, DiplomaticOrder, TreatyKind},
    },
    land_battle::{LandBattle, LandBattleControls, LandTeam},
    military_grid::MilitaryCell,
};
use std::collections::BTreeMap;

#[test]
#[ignore = "requires WWO_DATA_DIR with the released regional atlas"]
fn map_population_dispatch_uses_registered_district_polities() {
    let mut world = crate::formal_bootstrap::WorldBootstrap::load().unwrap()
        .create("united_states_1900").unwrap();
    for registered in [false, true] {
        let (district, id) = world.administrative_opening.market_regions.iter().find_map(|(&d, area)| {
            let id = area.polity()?.trim_start_matches("state:");
            (world.sources.polities().contains_key(id) == registered).then(|| (d, id.to_owned()))
        }).unwrap();
        let attribution = Attribution {
            districts: vec![district], place_label: Some("本埠".into()), ..Default::default()
        };
        world.publish(Section::Society, Importance::Brief, attribution,
            "地方来电".into(), "本埠来电已收。".into());
        let row = world.telegraph.rows.back().unwrap();
        assert_eq!(row.districts, [district]);
        assert!(row.locations.iter().any(|p| Some(p.as_str()) == world.administrative_opening.region_id(district)));
        assert_eq!(row.polity.as_deref(), registered.then_some(id.as_str()));
        assert_eq!(row.polities.contains(&id), registered);
    }
    assert!(world.telegraph.diagnostics(&world).is_empty());
}

#[test]
fn bounded_archive_filters_and_native_roundtrip() {
    let b = three_continent_bootstrap();
    let mut w = b.create("german_empire").unwrap();
    let mut legacy = w.snapshot();
    legacy.as_object_mut().unwrap().remove("world_telegraph");
    let old = b
        .restore_native(serde_json::from_value(legacy).unwrap())
        .unwrap();
    assert_eq!(old.world_telegraph().query(Default::default()).count(), 0);
    w.telegraph = WorldTelegraph::default();
    let d = AdminId::from_pixel(573).unwrap();
    for i in 0..405 {
        let a = Attribution {
            districts: vec![d],
            polity: Some("german_empire".into()),
            place_label: Some("柏林".into()),
            ..Default::default()
        };
        w.publish(
            Section::Society,
            if i == 0 || i == 400 {
                Importance::Headline
            } else {
                Importance::Brief
            },
            a,
            "地方来电".into(),
            "本埠来电已收。".into(),
        );
    }
    let saved = w.snapshot();
    let reloaded = b
        .restore_native(serde_json::from_value(saved.clone()).unwrap())
        .unwrap();
    assert_eq!(
        saved["world_telegraph"],
        reloaded.snapshot()["world_telegraph"]
    );
    assert_eq!(w.telegraph.rows.len(), 60);
    assert_eq!(w.telegraph.rows[0].dispatch_id, 346);
    assert_eq!(
        w.telegraph
            .query(DispatchQuery {
                section: Some(Section::Society),
                polity: Some("german_empire"),
                district: Some(d),
                from_day: Some(0),
                through_day: Some(0),
                headlines_only: true
            })
            .next()
            .unwrap()
            .dispatch_id,
        401
    );
    assert!(w
        .telegraph
        .query(DispatchQuery {
            from_day: Some(1),
            ..Default::default()
        })
        .next()
        .is_none());
    assert_eq!(chinese("上海_org:test", "本埠"), "本埠");
    assert_eq!(w.org_label("organization:civic_us_morgan"), "约翰·皮尔庞特·摩根金融集团");
    assert_eq!(format_date(365), "1901-01-01");
}

const US: &str = "organization:gov_united_states_1900";
const JP: &str = "organization:gov_empire_of_japan";

fn diplomatic(w: &mut InitialWorld, id: &str, decision: DiplomaticAction) {
    let o = DiplomaticOrder {
        id: w.next_diplomatic_order_id(),
        issuer: JP.into(),
        counterparty: US.into(),
        decision,
    };
    w.apply_diplomatic_order(o.clone())
        .unwrap_or_else(|e| panic!("{id} on day {}: {e}", w.clock.current_day()));
    let n = (w.telegraph.rows.len(), w.telegraph.wire.len());
    w.apply_diplomatic_order(o).unwrap();
    assert_eq!((w.telegraph.rows.len(), w.telegraph.wire.len()), n);
}

#[test]
fn armistice_expiry_is_reported_once_across_native_restore_and_archive_eviction() {
    let b = three_continent_bootstrap();
    let mut w = b.create("empire_of_japan").unwrap();
    diplomatic(&mut w, "expiry_war", DiplomaticAction::DeclareWar);
    diplomatic(&mut w, "expiry_truce", DiplomaticAction::Armistice { until_day: Some(2) });
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(w.armistice_expiration_events().is_empty());
    let mut resumed = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    for world in [&mut w, &mut resumed] {
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.bilateral_relation(JP, US).unwrap().conflict, Conflict::War);
        assert_eq!(world.armistice_expiration_events().len(), 1);
        assert_eq!(world.armistice_expiration_events()[0].day, 2);
    }
    let id = w.armistice_expiration_events()[0].event_id.clone();
    assert_eq!(resumed.armistice_expiration_events()[0].event_id, id);
    assert!(!w.telegraph.rows.iter().any(|row| row.source_id == id));
    let due = w.telegraph.wire.iter().find(|item| item.row.source_id == id).expect("expiry transmission").arrives_minute;
    let advance = due - w.clock.snapshot().total_minutes;
    assert!(advance > 0);
    w.advance_migrated_domains(advance, &BTreeMap::new()).unwrap();
    let dispatch = w.telegraph.rows.iter().find(|r| r.source_id == id).expect("expiry dispatch");
    assert_eq!(dispatch.day, due / MINUTES_PER_DAY);
    assert_eq!(dispatch.section, Section::Diplomacy);
    assert!(dispatch.title.contains("休战期满复战"));
    for _ in 0..2 {
        w = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        w.expire_diplomacy_day();
        assert_eq!(w.telegraph.rows.iter().filter(|r| r.source_id == id).count(), 1);
    }

    // A native snapshot between the domain transition and its consumer must catch up.
    let mut pending = w.snapshot();
    pending["world_telegraph"]["rows"].as_array_mut().unwrap()
        .retain(|r| r["source_id"].as_str() != Some(&id));
    pending["world_telegraph"].as_object_mut().unwrap().remove("armistice_cursor");
    pending["world_telegraph"]["reported_armistice_expirations"] = serde_json::json!([]);
    let caught_up = b.restore_native(serde_json::from_value(pending).unwrap()).unwrap();
    assert_eq!(caught_up.telegraph.rows.iter().filter(|r| r.source_id == id).count(), 1);

    let mut forged = w.snapshot();
    forged["world_telegraph"]["reported_armistice_expirations"] = serde_json::json!(["unknown_expiration"]);
    assert!(b.restore_native(serde_json::from_value(forged).unwrap()).is_err());

    for _ in 0..WorldTelegraph::CAPACITY {
        w.publish(Section::Society, Importance::Headline,
            Attribution { place_label: Some("东京".into()), ..Default::default() },
            "地方来电".into(), "本埠来电已收。".into());
    }
    assert!(!w.telegraph.rows.iter().any(|r| r.source_id == id));
    let saved_archive = w.snapshot()["world_telegraph"].clone();
    w = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    w.expire_diplomacy_day();
    assert_eq!(w.snapshot()["world_telegraph"], saved_archive);
    assert_eq!(w.armistice_expiration_events().len(), 1);
}

#[test]
fn peace_before_armistice_deadline_does_not_report_resumed_war() {
    let b = three_continent_bootstrap();
    let mut w = b.create("empire_of_japan").unwrap();
    diplomatic(&mut w, "expiry_peace_war", DiplomaticAction::DeclareWar);
    diplomatic(&mut w, "expiry_peace_truce", DiplomaticAction::Armistice { until_day: Some(1) });
    diplomatic(&mut w, "expiry_peace", DiplomaticAction::MakePeace { cede: Default::default() });
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(w.bilateral_relation(JP, US).unwrap().conflict, Conflict::Peace);
    assert!(w.armistice_expiration_events().is_empty());
    assert!(!w.telegraph.rows.iter().any(|r| r.title.contains("休战期满复战")));
}

#[test]
fn retired_government_expiry_uses_deadline_authority_during_live_play_and_restore() {
    use crate::{administrative::Occupation, formal_bootstrap::organization_registration::{TerritorialChange, TerritorialOrder}};
    let b = three_continent_bootstrap();
    for merger_minute in [MINUTES_PER_DAY - 1, MINUTES_PER_DAY, MINUTES_PER_DAY + 1] {
        let mut w = b.create("german_empire").unwrap();
        diplomatic(&mut w, "merger_expiry_war", DiplomaticAction::DeclareWar);
        diplomatic(&mut w, "merger_expiry_truce", DiplomaticAction::Armistice { until_day: Some(1) });
        w.schedule_territorial_order(merger_minute, TerritorialOrder {
            id: "expiry_merger".into(),
            change: TerritorialChange::Merge { from: JP.into(), into: "organization:gov_german_empire".into() },
            occupation: Occupation::Unoccupied,
        }).unwrap();
        w.advance_migrated_domains(MINUTES_PER_DAY + 1, &BTreeMap::new()).unwrap();
        assert!(w.political_successor(JP).is_some());
        let expected = usize::from(merger_minute >= MINUTES_PER_DAY);
        assert_eq!(w.armistice_expiration_events().len(), expected, "merger minute {merger_minute}");
        let seen = w.telegraph.rows.iter().filter(|r| r.title.contains("休战期满复战")).count()
            + w.telegraph.wire.iter().filter(|item| item.row.title.contains("休战期满复战")).count();
        assert_eq!(seen, expected);
        let saved = w.snapshot();
        let mut resumed = b.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
        resumed.expire_diplomacy_day();
        assert_eq!(resumed.armistice_expiration_events(), w.armistice_expiration_events());
        assert_eq!(resumed.snapshot()["world_telegraph"], saved["world_telegraph"]);
    }
}

// A small deterministic roster at a formal objective. Only the combat resolver can transfer it.
fn battle_at_new_york(w: &mut InitialWorld) {
    let d = w.administrative_opening.places["place:new_york"];
    let cell = MilitaryCell::at([-74.006, 40.713], 1).unwrap();
    let region = cell.region();
    let target = cell.center_lon_lat();
    let terrain = BattlefieldTerrain::from_game_parcels(50_000, vec![Default::default(); 4])
        .unwrap()
        .with_world_sites(move |point| BattleWorldSite {
            admin_id: (MilitaryCell::at(point, 1) == Some(cell)).then_some(d),
            building_parcel: None,
        });
    let [x, z] = region.local_at(target).unwrap();
    let mut battle = LandBattle::new([x, z]);
    for u in &mut battle.units {
        u.health = 0;
    }
    let loser = battle
        .units
        .iter()
        .position(|u| u.team == LandTeam::Opposing)
        .unwrap();
    battle.units[0].position = [x, z];
    battle.units[0].health = 100;
    battle.units[loser].position = [x, z + 8.];
    battle.units[loser].health = 30;
    battle.units[loser].ammo = 0;
    w.start_land_engagement(cell, target, LandTeam::Friendly, JP, &terrain, battle)
        .unwrap();
    let controls = LandBattleControls {
        manual: true,
        fire_once: true,
        ..Default::default()
    };
    w.advance_active_land_battle(1, Some((region, &terrain)), controls)
        .unwrap();
    assert!(w.land_battle_record().unwrap().control_change().is_some());
}

#[test]
fn world_telegraph_120_native_days() {
    let b = three_continent_bootstrap();
    let mut w = b.create("united_states_1900").unwrap();
    let de = "organization:gov_german_empire";
    w.fund_research_fixture(de, 1_000);
    w.start_research(de, "mendelian_breeding").unwrap();
    let d = w.administrative_opening.places["place:berlin"];
    // The only globally unknown 1900 project takes 180 days. Observe its last 120.
    for elapsed in 0..60 {
        // Subscribe existing industrial earnings on the same day as the native credit stress case.
        // The later cabinet review can then operate these banks without registering duplicates.
        if elapsed == 7 {
            credit_stress::fund_portfolio(&mut w);
        }
        if elapsed >= 7 {
            credit_stress::depress_exposed_quotes(&mut w);
        }
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
    }
    let mut rows = Vec::new();
    let mut cursor = w.telegraph.rows.back().map_or(0, |r| r.dispatch_id);
    for day in 1..=120 {
        if day + 60 <= 97 {
            credit_stress::depress_exposed_quotes(&mut w);
        }
        if day == 21 {
            AdminStateTable::set_contested(&mut w.administrative_state, d, true);
        }
        if day == 46 {
            AdminStateTable::set_contested(&mut w.administrative_state, d, false);
        }
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
        assert_eq!(w.clock.current_day(), day + 60);
        match day {
            12 => {
                let opened = w
                    .pending_historical_events()
                    .find(|(r, _)| r.event == "us_census_preparation")
                    .map(|(r, _)| r.opened);
                if let Some(opened) = opened {
                    w.choose_historical_event("us_census_preparation", opened, "review")
                        .unwrap();
                }
            }
            75 => {
                let saved = w.snapshot();
                w = b
                    .restore_native(serde_json::from_value(saved.clone()).unwrap())
                    .unwrap();
                assert_eq!(saved["world_telegraph"], w.snapshot()["world_telegraph"]);
            }
            98 => {
                // The autonomous cabinets may already have signed an alliance or a non-aggression pact.
                // End those instruments through diplomacy before requesting the scripted declaration.
                if w.bilateral_relation(JP, US).unwrap().conflict != Conflict::Peace {
                    diplomatic(
                        &mut w,
                        "telegraph_prior_peace",
                        DiplomaticAction::MakePeace {
                            cede: Default::default(),
                        },
                    );
                }
                for (treaty, id) in [
                    (TreatyKind::Alliance, "end_previous_alliance"),
                    (TreatyKind::NonAggression, "end_previous_pact"),
                ] {
                    if w.bilateral_relation(JP, US)
                        .unwrap()
                        .treaties
                        .iter()
                        .any(|t| t.kind == treaty)
                    {
                        diplomatic(&mut w, id, DiplomaticAction::Terminate { treaty });
                    }
                }
                diplomatic(
                    &mut w,
                    "telegraph_declaration",
                    DiplomaticAction::DeclareWar,
                );
                battle_at_new_york(&mut w);
                let district = w.administrative_opening.places["place:new_york"];
                diplomatic(
                    &mut w,
                    "telegraph_peace",
                    DiplomaticAction::MakePeaceWithReparations {
                        cede: std::collections::BTreeSet::from([district]),
                        terms: crate::formal_bootstrap::finance::Reparations {
                            periods: 2,
                            installment: 100,
                            period_days: 14,
                        },
                    },
                );
            }
            110 if !w
                .bilateral_relation(JP, US)
                .unwrap()
                .treaties
                .iter()
                .any(|t| t.kind == TreatyKind::Alliance) =>
            {
                if w.bilateral_relation(JP, US).unwrap().conflict != Conflict::Peace {
                    diplomatic(
                        &mut w,
                        "telegraph_renew_peace",
                        DiplomaticAction::MakePeace {
                            cede: Default::default(),
                        },
                    );
                }
                diplomatic(
                    &mut w,
                    "telegraph_alliance",
                    DiplomaticAction::Conclude {
                        treaty: TreatyKind::Alliance,
                        until_day: None,
                    },
                );
            }
            _ => (),
        }
        for r in w.telegraph.rows.iter().filter(|r| r.dispatch_id > cursor) {
            rows.push(r.clone());
        }
        if let Some(last) = rows.last() {
            cursor = last.dispatch_id;
        }
    }
    assert!(rows
        .windows(2)
        .all(|w| w[0].dispatch_id + 1 == w[1].dispatch_id));
    eprintln!(
        "120 native days: {} dispatches, {} insolvencies, {} crises",
        rows.len(),
        w.private_credit().bankruptcies().count(),
        w.dynamic_crisis_log().len()
    );
    assert!(
        rows.iter().any(|r| r.source_id.starts_with("bankruptcy:")),
        "no native insolvency"
    );
    for section in [
        Section::Diplomacy,
        Section::Economy,
        Section::Military,
        Section::Science,
        Section::Society,
    ] {
        assert!(
            rows.iter().any(|r| r.section == section),
            "missing {section:?}"
        );
    }
    for row in &rows {
        assert!(is_copy(&row.title) && is_copy(&row.summary) && is_copy(&row.place));
        assert_eq!(row.date, format_date(row.day));
        assert!(!["事件接口", "分支设定", "不写入外交"]
            .iter()
            .any(|word| row.summary.contains(word)));
    }
    assert!(rows
        .iter()
        .any(|r| r.source_id.starts_with("dynamic_crisis:") && r.section != Section::Science));
    if let Some(out) = std::env::var_os("WWO_TELEGRAPH_AUDIT_DIR") {
        let out = std::path::PathBuf::from(out);
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(
            out.join("wave6_b_telegraph_dispatches.json"),
            serde_json::to_vec_pretty(
                &serde_json::json!({"first_day":61,"last_day":180,"dispatches":rows}),
            )
            .unwrap(),
        )
        .unwrap();
    }
}

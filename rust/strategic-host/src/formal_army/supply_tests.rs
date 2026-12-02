use super::*;
use crate::{
    administrative::AdministrativeOpening,
    formal_bootstrap::{
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder},
        WorldBootstrap,
    },
    formal_clock::MINUTES_PER_DAY,
    transport::{InterruptionCause, SegmentAvailability},
};
use serde_json::json;

const ARMY: &str = "army:expedition";
const ITALY: &str = "kingdom_of_italy";
const SWISS: &str = "swiss_confederation";
const JAPAN: &str = "empire_of_japan";
const QING: &str = "qing_empire";
const US: &str = "united_states_1900";
const MEXICO: &str = "mexican_republic";
const RAIL: &str = "rail:chiasso_como_san_giovanni";

fn scenario() -> WorldBootstrap {
    let mut b = WorldBootstrap::load().unwrap();
    // Fixed-ID excerpt of regional-2026-11-14. CI source checkouts do not ship the
    // released WCM pages. Keep the disputed Chiasso pixel and both registrations.
    let rows = [
        (
            2353,
            "modern_admin1_fallback:CHE-168:kingdom_of_italy",
            ITALY,
        ),
        (
            2354,
            "modern_admin1_fallback:CHE-168:swiss_confederation",
            SWISS,
        ),
        (
            4813,
            "modern_admin1_fallback:ITA-5452:kingdom_of_italy",
            ITALY,
        ),
        (
            4815,
            "modern_admin1_fallback:ITA-5453:kingdom_of_italy",
            ITALY,
        ),
        (
            4816,
            "modern_admin1_fallback:ITA-5454:kingdom_of_italy",
            ITALY,
        ),
        (
            4812,
            "modern_admin1_fallback:ITA-5451:kingdom_of_italy",
            ITALY,
        ),
        (
            4811,
            "modern_admin1_fallback:ITA-5450:kingdom_of_italy",
            ITALY,
        ),
        (9544, "administrative_region:codh_jp_13", JAPAN),
        (9545, "administrative_region:codh_jp_14", JAPAN),
        (9710, "administrative_region:qing_reference_jiangsu", QING),
        (9671, "administrative_region:newberry_us_ny_state", US),
        (9633, "administrative_region:jhu_mx_veracruz", MEXICO),
    ];
    let mut places = BTreeMap::from([
        ("place:milan".to_owned(), 4811),
        ("place:tokyo".into(), 9544),
        ("place:new_york".into(), 9671),
        ("place:shanghai".into(), 9710),
        ("place:yokohama".into(), 9545),
    ]);
    let w = b.create(JAPAN).unwrap();
    let net = w.transport.network();
    for (segment, source, target) in [("sea:015", 9545, 9710), ("sea:022", 9671, 9633)] {
        let edge = net.segment(segment).unwrap();
        for (port, district) in [(&edge.from, source), (&edge.to, target)] {
            places.insert(port.clone(), district);
            let transfer = net
                .segments()
                .find(|s| s.mode == TransportMode::PortTransfer && &s.to == port)
                .unwrap();
            places.insert(transfer.from.clone(), district);
        }
    }
    let mut adm = AdministrativeOpening::decode(&serde_json::to_vec(&json!({
        "admin": rows.map(|(id, key, owner)| json!({"admin_id":id, "id":key, "level":2,
            "registration":{"polity_id":format!("state:{owner}")},
            "bounds": (id == 2354).then_some([8.3859,45.8294,9.15260173484025,46.6306])
        })),
        "admin_state": rows.map(|(id, key, owner)| json!({"admin_id":id, "region_id":key,
            "state":{"legal_polity_id":format!("state:{owner}"), "controlling_government_org_id":format!("organization:gov_{owner}"), "occupation":"unoccupied"}
        })),
        "administrative_places": places,
    })).unwrap()).unwrap();
    let sample = [
        "ABBBACCCCDCCCCCC",
        "ABBAACCCDDCCCCCC",
        "AABACCCDCCCCCCCC",
        "CAACCCDCCCCCCCCC",
        "CCCCCCCCCCCCCCCD",
        "CCCCCCCCCCCCDCEE",
        "CCCCCCCCCCCCCCEE",
        "CCCCCCCCCCCCCFFE",
        "CCCCCCCCCCCCFFFF",
        "CCCCCCCFCCCCFFFF",
        "CGCCCCFFFFCFFFFF",
        "GGGGGFFFFFFFFFFF",
        "GGGGGFFFFFFFFFFF",
        "HHGGGHHFFFFFFFFF",
        "HHHGHHHHHHHHFFFF",
        "HHHHHHHHHHHHHHFF",
        "HHHHHHHHHHHHHHHH",
        "HHHHHHHHHHHHHHHH",
        "HHHHHHHHHHHHHHHH",
        "HHHHHHHHHHHHHHHH",
        "HHHHHHHHHHHHHHHH",
        "HHHHHHHHHHHHHHHH",
        "HHHHHHHHHHHHHHHH",
        "HHHHHHHHHHHHHHHH",
    ];
    let ids = [2353, 2354, 4813, 0, 4815, 4816, 4812, 4811];
    let cells = sample
        .iter()
        .flat_map(|row| row.bytes().map(|letter| ids[(letter - b'A') as usize]))
        .collect::<Vec<_>>();
    adm.set_district_sample(
        [8.94287109375, 45.37353515625, 9.29443359375, 45.90087890625],
        16,
        &cells,
    );
    b.set_test_administration(adm);
    b
}

fn diplomatic(w: &mut InitialWorld, a: &str, b: &str, decision: DiplomaticAction) {
    w.apply_diplomatic_order(DiplomaticOrder {
        id: format!("supply_{}", w.diplomatic_events().len()),
        issuer: a.into(),
        counterparty: b.into(),
        decision,
    })
    .unwrap();
}

fn day(w: &mut InitialWorld) {
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
}

fn position(w: &mut InitialWorld, id: &str, cell: MilitaryCell) {
    w.stage_army_on_land(id, cell);
}

#[test]
fn three_continents_allied_rail_and_sea_cut_daily_supply_then_resume() {
    let b = scenario();
    for (segment, origin, foreign, home, rail) in [
        (RAIL, ITALY, SWISS, "place:milan", true),
        ("sea:015", JAPAN, QING, "place:tokyo", false),
        ("sea:022", US, MEXICO, "place:new_york", false),
    ] {
        let mut w = b.create(JAPAN).unwrap();
        let owner = format!("organization:gov_{origin}");
        let ally = format!("organization:gov_{foreign}");
        let (foreign_stop, source_stop, capacity) = {
            let network = w.transport.network();
            let edge = network.segment(segment).unwrap();
            let station = |port: &str| {
                network
                    .segments()
                    .find(|s| s.mode == TransportMode::PortTransfer && s.to == port)
                    .unwrap()
                    .from
                    .clone()
            };
            if rail {
                assert_eq!(
                    w.administrative_opening
                        .district_at(network.node_coordinates(&edge.from).unwrap()),
                    AdminId::from_pixel(4813)
                );
                assert_eq!(
                    w.administrative_opening
                        .station_district(network, &edge.from),
                    AdminId::from_pixel(2354)
                );
                (
                    edge.from.clone(),
                    edge.to.clone(),
                    edge.profile.capacity_units,
                )
            } else {
                (
                    station(&edge.to),
                    station(&edge.from),
                    edge.profile.capacity_units,
                )
            }
        };
        w.recruit_army(ARMY, &owner, home, 2000, 5).unwrap();
        let foreign_cell =
            MilitaryCell::at(w.place_coordinates(&foreign_stop).unwrap(), 5).unwrap();
        let source_cell = MilitaryCell::at(w.place_coordinates(&source_stop).unwrap(), 5).unwrap();
        if origin == JAPAN {
            // Yokohama is distinct from the recruiting place and Tokyo's capital.
            // Its working approach from a neutral port supplies the local army.
            position(&mut w, ARMY, source_cell);
            let sites = w.army_sites().unwrap();
            assert!(sites.army_supplied(&w, &w.armies()[ARMY]));
        }
        let rail_approach = if rail {
            let target = w.land_march_point(foreign_cell).unwrap().unwrap();
            let next = foreign_cell.same_band_neighbors().into_iter().flatten().find(|&cell| {
                w.land_march_point(cell).unwrap().is_some_and(|start| w.land_march_connected(start, target).unwrap())
            }).expect("rail scenario needs a dry approach to Chiasso");
            position(&mut w, ARMY, next);
            w.order_army_march(&owner, ARMY, foreign_cell).unwrap();
            Some(next)
        } else {
            // The coastal expedition is already ashore. This branch tests
            // the maritime supply route and its allied port controls.
            position(&mut w, ARMY, foreign_cell);
            None
        };
        day(&mut w);
        assert_eq!(w.armies()[ARMY].cell, foreign_cell);
        assert_eq!(
            w.armies()[ARMY].supply,
            ArmySupply::CutOff,
            "{segment}: neutral territory"
        );

        diplomatic(
            &mut w,
            &owner,
            &ally,
            DiplomaticAction::Conclude {
                treaty: TreatyKind::Alliance,
                until_day: None,
            },
        );
        if let Some(approach) = rail_approach {
            // Apply the alliance to the same dry approach. A straight line
            // from the other railway terminal crosses the lakeshore.
            position(&mut w, ARMY, approach);
            w.order_army_march(&owner, ARMY, foreign_cell).unwrap();
            for _ in 0..2 {
                day(&mut w);
                assert_eq!(
                    w.armies()[ARMY].supply,
                    ArmySupply::Connected,
                    "{segment}: march to the allied station"
                );
                if w.armies()[ARMY].destination.is_none() {
                    break;
                }
            }
            assert_eq!(w.armies()[ARMY].cell, foreign_cell);
        } else {
            day(&mut w);
        }
        let ready = w.armies()[ARMY].combat_readiness_bp();
        let strength = w.armies()[ARMY].strength;
        assert_eq!(
            w.armies()[ARMY].supply,
            ArmySupply::Connected,
            "{segment}: ally"
        );

        let cause = if rail {
            InterruptionCause::BrokenBridge
        } else {
            InterruptionCause::Blockade
        };
        w.apply_segment_availability(
            segment,
            SegmentAvailability {
                open: false,
                capacity_units: 0,
                cause: Some(cause),
            },
        )
        .unwrap();
        day(&mut w);
        day(&mut w);
        assert_eq!(
            w.armies()[ARMY].supply,
            ArmySupply::CutOff,
            "{segment}: interrupted"
        );
        assert_eq!(w.armies()[ARMY].condition.shortage_days, 2);
        assert!(w.armies()[ARMY].strength < strength);
        let impaired = w.armies()[ARMY].combat_readiness_bp();
        assert!(impaired < ready);
        let mut restored = b
            .restore_native(serde_json::from_value(w.snapshot()).unwrap())
            .unwrap();
        assert_eq!(restored.snapshot()["armies"], w.snapshot()["armies"]);
        for game in [&mut w, &mut restored] {
            game.apply_segment_availability(
                segment,
                SegmentAvailability {
                    open: true,
                    capacity_units: capacity,
                    cause: None,
                },
            )
            .unwrap();
            day(game);
            assert_eq!(game.armies()[ARMY].supply, ArmySupply::Connected);
            assert_eq!(game.armies()[ARMY].condition.shortage_days, 1);
            assert!(game.armies()[ARMY].combat_readiness_bp() > impaired);
        }
        assert_eq!(restored.snapshot()["armies"], w.snapshot()["armies"]);

        if !rail {
            let before = w.snapshot();
            assert!(w.apply_diplomatic_order(DiplomaticOrder {
                id: "rejected_supply_paper_blockade".into(),
                issuer: ally.clone(), counterparty: owner.clone(),
                decision: DiplomaticAction::Conclude { treaty: TreatyKind::Blockade, until_day: None },
            }).is_err());
            assert_eq!(w.snapshot(), before);
            let sites = w.army_sites().unwrap();
            assert!(sites.army_supplied(&w, &w.armies()[ARMY]),
                "{segment}: a treaty without naval control cannot cut an allied supply route");
        }

        let enemy = if origin == US { JAPAN } else { US };
        let enemy_org = format!("organization:gov_{enemy}");
        let enemy_home = if enemy == JAPAN {
            "place:tokyo"
        } else {
            "place:new_york"
        };
        w.recruit_army("army:intercept", &enemy_org, enemy_home, 100, 5)
            .unwrap();
        position(&mut w, "army:intercept", source_cell);
        diplomatic(&mut w, &owner, &enemy_org, DiplomaticAction::DeclareWar);
        let sites = w.army_sites().unwrap();
        assert!(
            !sites.army_supplied(&w, &w.armies()[ARMY]),
            "{segment}: enemy holding station"
        );
    }
}

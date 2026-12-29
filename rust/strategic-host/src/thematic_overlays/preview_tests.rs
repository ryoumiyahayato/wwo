//! Reproducible, explicitly run full-world preview. All pressures are scenario
//! inputs to native domains; no thematic value or crisis occurrence is injected.
use super::{ThematicLayer, ThematicOverlayCache, ThematicSnapshot, FULL_MAP_BUDGET_MS};
use crate::{
    administrative::{AdminStateTable, REGIONAL_MAP_RELEASE},
    formal_bootstrap::{
        dynamic_crises::CrisisKind,
        organization_diplomacy::{Conflict, DiplomaticAction, DiplomaticOrder},
        WorldBootstrap,
    },
    formal_clock::MINUTES_PER_DAY,
};
use serde_json::json;
use std::{collections::{BTreeMap, BTreeSet}, path::PathBuf, time::Instant};

const DE: &str = "organization:gov_german_empire";
const US: &str = "organization:gov_united_states_1900";

fn export(snapshot: &ThematicSnapshot) -> serde_json::Value {
    let mut value = serde_json::to_value(snapshot).unwrap();
    value["legends"] = json!({
        "unrest":snapshot.legend(ThematicLayer::Unrest),
        "market":snapshot.legend(ThematicLayer::MarketCapacity),
        "no_data":snapshot.no_data_legend(),
    });
    value
}

// Preserve live facts relevant to aggregation without cloning the 180-day
// ledger/event history twice. The API itself only accepts &InitialWorld.
fn read_only_state(world: &crate::formal_bootstrap::InitialWorld) -> serde_json::Value {
    let markets: Vec<_> = world.macro_economy.local.iter().map(|(id, market)| {
        json!({"id":id,"unit":market.unit,"sales":market.sales,"goods":market.goods,
            "producer_cash":market.producer_cash,"household_cash":market.household_cash,
            "receipts_due":market.receipts_due})
    }).collect();
    let districts: Vec<_> = world.administrative_opening.market_regions.keys().map(|id| {
        let state = world.administration().get(*id);
        json!({"id":id,"region":world.administrative_opening.region_id(*id),
            "legal":state.and_then(|s|s.legal_polity_id.as_deref()),
            "controller":state.and_then(|s|s.controlling_government_org_id.as_deref()),
            "unrest":state.map(|s|s.unrest_bp),"contested":state.map(|s|s.contested)})
    }).collect();
    let crises: Vec<_> = world.dynamic_crisis_log().iter()
        .map(|r|(r.id,r.opened_day,r.resolved_day)).collect();
    json!({"clock":world.clock().snapshot(),"ledger":world.ledger.cash_conservation(),
        "markets":markets,"districts":districts,"crises":crises})
}

#[test]
#[ignore = "180-day global native export; run explicitly with the prepared source catalogue"]
fn wave9_b_native_180_day_preview() {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = std::env::var_os("WWO_WAVE9_EXPORT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../local-artifacts/world-data-audit/wave9"));
    let output = if output.is_absolute() { output } else { repository.join(output) };
    let catalogue = std::env::var_os("WWO_WAVE9_CATALOGUE")
        .map(PathBuf::from).unwrap_or_else(|| output.join("inputs/world.json"));
    let catalogue = if catalogue.is_absolute() { catalogue } else { repository.join(catalogue) };
    let data = catalogue.parent().expect("catalogue parent").join("data");
    let installed_catalogue = data.join("maps").join(REGIONAL_MAP_RELEASE).join("world.json");
    assert!(catalogue.is_file() && installed_catalogue.is_file(),
        "prepare the real global source catalogue with tools/world_data/plot_wave9_b.py --prepare");
    // Normal initialization binds government identities, validates enterprises
    // and builds the AI border/calendar caches against this same full catalogue.
    // Never replace the administrative opening after those caches are created.
    let bootstrap = WorldBootstrap::load_from(&data).expect("formal staged opening assets");
    assert!(bootstrap.administrative_opening.market_regions.len() >= 8700);
    let mut world = bootstrap.create("german_empire").unwrap();
    let mut cache = ThematicOverlayCache::default();
    let build_start = Instant::now();
    assert!(cache.update(&world));
    let initial_build_us = build_start.elapsed().as_micros();
    assert!(initial_build_us <= u128::from(FULL_MAP_BUDGET_MS) * 1000,
        "full opening colour table took {initial_build_us} us");
    let initial = cache.snapshot().unwrap();
    assert_eq!(initial.day, 0);
    assert!(initial.districts.len() >= 8700);
    let exported: BTreeSet<_> = initial.districts.iter().map(|row| row.admin_id).collect();
    let resource_ids: BTreeSet<_> = world.district_resources.districts.keys().copied().collect();
    assert!(resource_ids.len() >= 8700 && resource_ids.is_subset(&exported),
        "every registered resource district must have an exported colour row");
    let opening_json = export(initial);
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join("wave9_b_1900.json"),
        serde_json::to_vec(&opening_json).unwrap()).unwrap();

    // Establish both standing formations through ordinary peacetime recruitment
    // (as in the Wave 7 fixture), before the counterfactual declaration. Wartime
    // mustering requires stock held locally; Hamburg need not start with an arsenal.
    assert_eq!(world.bilateral_relation(DE, US).unwrap().conflict, Conflict::Peace);
    for (id, owner, place) in [
        ("army:wave9_hamburg", DE, "place:hamburg"),
        ("army:wave9_new_york", US, "place:new_york"),
    ] {
        world.recruit_army(id, owner, place, 120, 50).unwrap();
        let army = &world.armies()[id];
        assert_eq!((army.government.as_str(), army.recruiting_place.as_str(), army.strength),
            (owner, place, 120));
    }

    // A declared counterfactual war exercises the real fatigue/military budgets
    // without placing opposing armies in a synthetic battle or adding money.
    let war_order = world.next_diplomatic_order_id();
    world.apply_diplomatic_order(DiplomaticOrder {
        id: war_order.clone(), issuer: DE.into(), counterparty: US.into(),
        decision: DiplomaticAction::DeclareWar,
    }).unwrap();
    assert_eq!(world.bilateral_relation(DE, US).unwrap().conflict, Conflict::War);
    assert!(world.diplomatic_events().iter().any(|event| {
        event.order.id == war_order
            && event.order.decision == DiplomaticAction::DeclareWar
    }), "the scenario must record an actual accepted declaration of war");
    world.refresh_administrative_markets();
    let affected_centers: Vec<_> = ["place:berlin", "place:tokyo", "place:new_york"]
        .into_iter().map(|place| {
            world.stock_center(world.market_unit_at(place).unwrap(), place)
        }).collect();
    let affected: Vec<_> = world.administrative_market_book.as_ref().unwrap().districts.iter()
        .filter(|(_, (center, _))| affected_centers.contains(center))
        .map(|(&district, _)| district).collect();
    assert!(affected.len() >= 3);
    let simulation_start = Instant::now();
    let mut observations = Vec::new();
    let mut war_history = Vec::new();
    let mut peak_exhaustion = [0u16; 2];
    for day in 1..=180 {
        if day == 125 {
            // The documented supply interruption is a scenario boundary input,
            // identical to the formal crisis engine's native pressure test.
            // Production, wages, stocks, deaths and crisis thresholds stay native.
            for &district in &affected {
                AdminStateTable::set_contested(&mut world.administrative_state, district, true);
            }
        }
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.clock().current_day(), day, "native clock must reach the exact day");
        let (cash, budget) = world.ledger.cash_conservation();
        assert_eq!(cash, budget, "scenario must not mint resources or funds");
        // Native AI may negotiate an armistice or peace. Keep that trajectory:
        // a 180-day observation is not an instruction to sustain a 180-day war.
        let relation_zh = match world.bilateral_relation(DE, US).unwrap().conflict {
            Conflict::War => "交战",
            Conflict::Armistice { .. } => "停战",
            Conflict::Peace => "和平",
        };
        for (index, owner) in [DE, US].into_iter().enumerate() {
            if let Some(war) = world.war_exhaustion(owner) {
                peak_exhaustion[index] = peak_exhaustion[index].max(war.war_exhaustion);
            }
        }
        war_history.push(json!({"day":day,"relation_zh":relation_zh,
            "german_war_exhaustion":world.war_exhaustion(DE),
            "us_war_exhaustion":world.war_exhaustion(US)}));
        if day % 30 == 0 {
            let active = world.active_dynamic_crises().count();
            eprintln!("wave9 day {day}/180: {active} active native crises");
            observations.push(json!({"day":day,"active_crises":active,
                "german_war_exhaustion":world.war_exhaustion(DE),
                "us_war_exhaustion":world.war_exhaustion(US)}));
        }
    }
    let simulation_ms = simulation_start.elapsed().as_millis();
    let state_before_read = read_only_state(&world);
    let build_start = Instant::now();
    assert!(cache.update(&world));
    let final_build_us = build_start.elapsed().as_micros();
    assert!(final_build_us <= u128::from(FULL_MAP_BUDGET_MS) * 1000,
        "full day-180 colour table took {final_build_us} us");
    let hit_start = Instant::now();
    for _ in 0..600 { assert!(!cache.update(&world)); }
    let cache_600_hits_us = hit_start.elapsed().as_micros();
    assert_eq!(read_only_state(&world), state_before_read, "aggregation is strictly read-only");
    let final_snapshot = cache.snapshot().unwrap();
    assert_eq!(final_snapshot.day, 180);
    assert_eq!(final_snapshot.districts.len(), opening_json["districts"].as_array().unwrap().len());
    let exported: BTreeSet<_> = final_snapshot.districts.iter().map(|row| row.admin_id).collect();
    assert!(resource_ids.is_subset(&exported));
    assert!(peak_exhaustion.into_iter().all(|peak| peak > 0),
        "both parties must experience real native fatigue during the observation");
    assert!([DE, US].into_iter().all(|owner|
        world.war_exhaustion(owner).is_some_and(|war| war.days_at_war > 0)),
        "both parties must record native war days; legal AI peace is allowed");
    let crisis_counts: Vec<_> = [
        (CrisisKind::Famine, "饥荒"), (CrisisKind::GeneralStrike, "大罢工"),
        (CrisisKind::RevolutionaryUpheaval, "革命动荡"),
    ].into_iter().map(|(kind, name)| json!({"name_zh":name,
        "total":world.dynamic_crisis_log().iter().filter(|record|record.signal.kind==kind).count(),
        "active":world.active_dynamic_crises().filter(|record|record.signal.kind==kind).count()})).collect();
    assert!(world.dynamic_crisis_log().iter().any(|record| record.signal.kind == CrisisKind::Famine),
        "native supply scenario must exercise a detected famine, not a fabricated overlay marker");
    assert!(world.dynamic_crisis_log().iter().any(|record| record.signal.kind == CrisisKind::GeneralStrike),
        "native supply scenario must exercise a detected general strike");
    std::fs::write(output.join("wave9_b_day180.json"),
        serde_json::to_vec(&export(final_snapshot)).unwrap()).unwrap();
    std::fs::write(output.join("wave9_b_scenario.json"), serde_json::to_vec_pretty(&json!({
        "description_zh":"1900开局后德国汉堡、美国纽约各在和平时期从真实人口池征募120名步兵；随后德国向美国宣战，允许自治决策自然停战与和谈。第125天起柏林、东京、纽约供应政区进入争夺。原生每日结算推进至第180天，无直接写入专题数值或危机记录。",
        "dates_zh":["1900年1月1日","1900年6月30日"],
        "geometry_basis_zh":"正式打包器按已登记源矢量建立的全球政区目录；预览边界保留源资料精度，不替代正式水陆几何。",
        "affected_districts":affected, "crisis_counts":crisis_counts,
        "observations":observations, "war_history":war_history,
        "war_peak_exhaustion":[{"name_zh":"德国","bps":peak_exhaustion[0]},
            {"name_zh":"美国","bps":peak_exhaustion[1]}],
        "diplomatic_events":world.diplomatic_events(),
        "initial_build_us":initial_build_us,
        "final_build_us":final_build_us,"cache_600_hits_us":cache_600_hits_us,
        "simulation_ms":simulation_ms,
        "occurrences":world.dynamic_crisis_log(),
    })).unwrap()).unwrap();
    eprintln!("wave9 exported {} districts; build {initial_build_us}/{final_build_us} us; 600 cache hits {cache_600_hits_us} us; simulation {simulation_ms} ms",
        final_snapshot.districts.len());
}
